//! A small, hostile-input-safe WebVTT parser (L2).
//!
//! CourseCraft only needs cues and timing, so styling, positioning and regions
//! are skipped. Every limit and error path is defined here; nothing indexes
//! bytes derived from the input without a checked conversion.

use std::ops::Range;

#[cfg(test)]
mod tests;

/// Largest caption file accepted (2 MiB).
pub const MAX_INPUT_BYTES: usize = 2 * 1024 * 1024;

/// Maximum number of cues kept. Parsing stops at the limit.
pub const MAX_CUES: usize = 20_000;

/// Maximum characters kept from one cue's text (cut on a character boundary).
pub const MAX_CUE_CHARS: usize = 4_000;

/// A parsed WebVTT cue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    /// Cue start in milliseconds.
    pub start_ms: u64,
    /// Cue end in milliseconds.
    pub end_ms: u64,
    /// Cleaned text, with speaker prefix and line breaks preserved.
    pub text: String,
}

/// Why a caption file as a whole could not be parsed.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CaptionError {
    /// The input exceeds [`MAX_INPUT_BYTES`].
    #[error("caption file is larger than 2 MiB ({size} bytes)")]
    TooLarge { size: usize },
    /// The required `WEBVTT` header is missing.
    #[error("missing WEBVTT header")]
    MissingHeader,
    /// An SRT file holds no readable cue.
    #[error("no caption cue found")]
    NoCues,
}

/// Parse WebVTT bytes into cues sorted by start time.
///
/// Invalid UTF-8 is decoded lossily. A malformed cue or one whose end is not
/// after its start is skipped; a too-large or header-less file is an error.
///
/// # Errors
/// Returns [`CaptionError::TooLarge`] for input above [`MAX_INPUT_BYTES`] and
/// [`CaptionError::MissingHeader`] when no `WEBVTT` header precedes the cues.
pub fn parse_webvtt(bytes: &[u8]) -> Result<Vec<Cue>, CaptionError> {
    if bytes.len() > MAX_INPUT_BYTES {
        return Err(CaptionError::TooLarge { size: bytes.len() });
    }
    let decoded = String::from_utf8_lossy(bytes);
    let text = decoded.strip_prefix('\u{feff}').unwrap_or(&decoded);
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = normalized.split('\n');
    let mut found_header = false;
    for line in lines.by_ref() {
        if line.trim().is_empty() {
            continue;
        }
        if is_header(line) {
            found_header = true;
            break;
        }
        return Err(CaptionError::MissingHeader);
    }
    if !found_header {
        return Err(CaptionError::MissingHeader);
    }

    let mut cues = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            parse_block(&block, &mut cues);
            block.clear();
            if cues.len() >= MAX_CUES {
                break;
            }
        } else {
            block.push(line);
        }
    }
    parse_block(&block, &mut cues);
    cues.sort_by_key(|cue| cue.start_ms);
    Ok(cues)
}

/// Text of every cue active at `position_ms`, joined with newlines.
///
/// A cue is active when `start <= position < end`.
#[must_use]
pub fn cue_text_at(cues: &[Cue], position_ms: u64) -> Option<String> {
    let active: Vec<&str> = cues
        .iter()
        .filter(|cue| cue.start_ms <= position_ms && position_ms < cue.end_ms)
        .map(|cue| cue.text.as_str())
        .collect();
    if active.is_empty() {
        None
    } else {
        Some(active.join("\n"))
    }
}

/// Smallest timestamp strictly after `position_ms` where a cue starts or ends.
#[must_use]
pub fn next_cue_change_ms(cues: &[Cue], position_ms: u64) -> Option<u64> {
    cues.iter()
        .flat_map(|cue| [cue.start_ms, cue.end_ms])
        .filter(|&t| t > position_ms)
        .min()
}

fn is_header(line: &str) -> bool {
    let line = line.trim_end();
    line == "WEBVTT" || line.starts_with("WEBVTT ") || line.starts_with("WEBVTT\t")
}

fn is_ignored_block(first: &str) -> bool {
    let first = first.trim_start();
    first == "NOTE"
        || first.starts_with("NOTE ")
        || first.starts_with("NOTE\t")
        || first == "STYLE"
        || first == "REGION"
}

/// The times of a block and the index of its first text line; `None` when it is no cue.
fn cue_head(block: &[&str]) -> Option<(u64, u64, usize)> {
    let first = block.first()?;
    if is_ignored_block(first) {
        return None;
    }
    let (timing_line, text_start) = if first.contains("-->") {
        (first, 1)
    } else {
        (block.get(1)?, 2)
    };
    let (start_ms, end_ms) = parse_timing(timing_line)?;
    (end_ms > start_ms).then_some((start_ms, end_ms, text_start))
}

fn parse_block(block: &[&str], cues: &mut Vec<Cue>) {
    if cues.len() >= MAX_CUES {
        return;
    }
    let Some((start_ms, end_ms, text_start)) = cue_head(block) else {
        return;
    };
    let Some(text) = block.get(text_start..).and_then(clean_cue_text) else {
        return;
    };
    cues.push(Cue {
        start_ms,
        end_ms,
        text,
    });
}

/// A cue together with the place of its text in the caption file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocatedCue {
    pub cue: Cue,
    /// The bytes of the text lines in the file, without the last line break.
    pub lines: Range<usize>,
    /// For each character of `cue.text`, its bytes in the file. `None` for a speaker's name,
    /// which is written inside a tag.
    places: Vec<Option<Range<usize>>>,
}

impl LocatedCue {
    /// The bytes in the file of a part of `cue.text`. `None` when a tag lies inside that part,
    /// or when it is in the speaker's name.
    #[must_use]
    pub fn source_range(&self, part: &Range<usize>) -> Option<Range<usize>> {
        let mut found: Option<Range<usize>> = None;
        for ((at, _), place) in self.cue.text.char_indices().zip(&self.places) {
            if at < part.start {
                continue;
            }
            if at >= part.end {
                break;
            }
            let place = place.clone()?;
            found = match found {
                None => Some(place),
                Some(range) if range.end == place.start => Some(range.start..place.end),
                Some(_) => return None,
            };
        }
        found
    }

    /// The text lines of the cue in `source` with each of `ranges` (from
    /// [`LocatedCue::source_range`], in order) replaced. A line left empty is dropped, because
    /// an empty line ends a cue.
    #[must_use]
    pub fn replaced_lines(
        &self,
        source: &str,
        ranges: &[Range<usize>],
        replacement: &str,
    ) -> String {
        let replacement = replacement
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace(['\r', '\n'], " ");
        let mut text = String::new();
        let mut last = self.lines.start;
        for range in ranges {
            text.push_str(source.get(last..range.start).unwrap_or_default());
            text.push_str(&replacement);
            last = range.end;
        }
        text.push_str(source.get(last..self.lines.end).unwrap_or_default());
        source_lines(&text)
            .filter(|(line, _)| {
                text.get(line.clone())
                    .is_some_and(|line| !line.trim().is_empty())
            })
            .filter_map(|(line, next)| text.get(line.start..next))
            .collect()
    }
}

/// The lines of a text: the bytes of each without its line break, and where the next starts.
fn source_lines(text: &str) -> impl Iterator<Item = (Range<usize>, usize)> + '_ {
    let mut next = Some(0usize);
    std::iter::from_fn(move || {
        let start = next?;
        let rest = text.get(start..)?;
        let Some(length) = rest.find(['\r', '\n']) else {
            next = None;
            return Some((start..text.len(), text.len()));
        };
        let end = start.saturating_add(length);
        let line_break = if rest.get(length..).is_some_and(|r| r.starts_with("\r\n")) {
            2
        } else {
            1
        };
        let after = end.saturating_add(line_break);
        next = Some(after);
        Some((start..end, after))
    })
}

/// The cues of [`parse_webvtt`], in the same order, with the place of their text in `source`.
/// `source` is the decoded file, byte order mark included.
///
/// # Errors
/// As [`parse_webvtt`].
pub fn locate_cues(source: &str) -> Result<Vec<LocatedCue>, CaptionError> {
    if source.len() > MAX_INPUT_BYTES {
        return Err(CaptionError::TooLarge { size: source.len() });
    }
    let mut found_header = false;
    let mut cues = Vec::new();
    let mut block: Vec<(usize, &str, usize)> = Vec::new();
    for (range, next) in source_lines(source) {
        let mut line = source.get(range.clone()).unwrap_or_default();
        if range.start == 0 {
            line = line.strip_prefix('\u{feff}').unwrap_or(line);
        }
        let blank = line.trim().is_empty();
        if !found_header {
            if blank {
                continue;
            }
            if !is_header(line) {
                return Err(CaptionError::MissingHeader);
            }
            found_header = true;
        } else if blank {
            cues.extend(locate_block(&block));
            block.clear();
            if cues.len() >= MAX_CUES {
                break;
            }
        } else {
            block.push((range.start, line, next));
        }
    }
    if !found_header {
        return Err(CaptionError::MissingHeader);
    }
    if cues.len() < MAX_CUES {
        cues.extend(locate_block(&block));
    }
    cues.sort_by_key(|located| located.cue.start_ms);
    Ok(cues)
}

/// `block` is the lines of a cue: where each starts, its text, and where the next one starts.
fn locate_block(block: &[(usize, &str, usize)]) -> Option<LocatedCue> {
    let lines: Vec<&str> = block.iter().map(|(_, line, _)| *line).collect();
    let (start_ms, end_ms, text_start) = cue_head(&lines)?;
    let text_lines = block.get(text_start..)?;
    let (first, last) = (text_lines.first()?, text_lines.last()?);

    // As `clean_cue_text`, with the place of every character.
    let mut letters: Vec<(char, Option<Range<usize>>)> = Vec::new();
    let mut speaker: Option<String> = None;
    let mut line_break: Option<Range<usize>> = None;
    for (start, line, next) in text_lines {
        if let Some(place) = line_break.take() {
            letters.push(('\n', Some(place)));
        }
        let (kept, tag_speaker) = text_ranges(line);
        speaker = speaker.or(tag_speaker);
        for range in kept {
            let part = line.get(range.clone()).unwrap_or_default();
            letters.extend(part.char_indices().map(|(at, ch)| {
                let from = start.saturating_add(range.start).saturating_add(at);
                (ch, Some(from..from.saturating_add(ch.len_utf8())))
            }));
        }
        line_break = Some(start.saturating_add(line.len())..*next);
    }
    if let Some(speaker) = speaker {
        let separator = if letters.is_empty() { "" } else { ": " };
        letters = speaker
            .chars()
            .chain(separator.chars())
            .map(|ch| (ch, None))
            .chain(letters)
            .collect();
    }

    let joined: String = letters.iter().map(|(ch, _)| ch).collect();
    let mut text = String::with_capacity(joined.len());
    let mut places = Vec::with_capacity(letters.len());
    let (mut index, mut offset) = (0usize, 0usize);
    while let Some((ch, place)) = letters.get(index) {
        if places.len() >= MAX_CUE_CHARS {
            break;
        }
        // Entities are ASCII: as many characters as bytes.
        let (shown, consumed) = if *ch == '&' {
            let rest = joined.get(offset..).unwrap_or_default();
            numeric_entity_at(rest).unwrap_or_else(|| {
                let (replacement, consumed) = entity_at(rest);
                (replacement.chars().next().unwrap_or('&'), consumed)
            })
        } else {
            (*ch, 1)
        };
        let end = index.saturating_add(consumed);
        let place = letters.get(index..end).unwrap_or_default().iter().fold(
            place.clone(),
            |whole, (_, next)| match (whole, next) {
                (Some(whole), Some(next)) if next.start <= whole.end => {
                    Some(whole.start..whole.end.max(next.end))
                }
                _ => None,
            },
        );
        text.push(shown);
        places.push(place);
        offset = offset.saturating_add(if *ch == '&' { consumed } else { ch.len_utf8() });
        index = end;
    }
    if text.trim().is_empty() {
        return None;
    }
    Some(LocatedCue {
        cue: Cue {
            start_ms,
            end_ms,
            text,
        },
        lines: first.0..last.0.saturating_add(last.1.len()),
        places,
    })
}

fn parse_timing(line: &str) -> Option<(u64, u64)> {
    let (start, rest) = line.split_once("-->")?;
    let end = rest.split_whitespace().next()?;
    Some((parse_timestamp(start.trim())?, parse_timestamp(end)?))
}

fn parse_timestamp(raw: &str) -> Option<u64> {
    let (clock, millis) = raw.split_once('.')?;
    if millis.len() != 3 || !millis.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let millis: u64 = millis.parse().ok()?;
    let fields: Vec<&str> = clock.split(':').collect();
    let (hours, minutes, seconds) = match fields.as_slice() {
        [minutes, seconds] => (0, parse_field(minutes)?, parse_field(seconds)?),
        [hours, minutes, seconds] => (
            parse_field(hours)?,
            parse_field(minutes)?,
            parse_field(seconds)?,
        ),
        _ => return None,
    };
    if minutes > 59 || seconds > 59 {
        return None;
    }
    hours
        .checked_mul(3_600_000)?
        .checked_add(minutes.checked_mul(60_000)?)?
        .checked_add(seconds.checked_mul(1_000)?)?
        .checked_add(millis)
}

fn parse_field(raw: &str) -> Option<u64> {
    if raw.is_empty() || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    raw.parse().ok()
}

pub(crate) fn clean_cue_text(lines: &[&str]) -> Option<String> {
    let mut cleaned = Vec::with_capacity(lines.len());
    let mut speaker: Option<String> = None;
    for line in lines {
        let (text, tag_speaker) = strip_tags(line);
        if speaker.is_none() {
            speaker = tag_speaker;
        }
        cleaned.push(text);
    }
    let mut text = cleaned.join("\n");
    if let Some(speaker) = speaker {
        text = if text.is_empty() {
            speaker
        } else {
            format!("{speaker}: {text}")
        };
    }
    let text = decode_entities(&text);
    if text.trim().is_empty() {
        return None;
    }
    Some(text.chars().take(MAX_CUE_CHARS).collect())
}

/// Remove markup tags and return the speaker of a `<v ...>` tag, if any.
fn strip_tags(line: &str) -> (String, Option<String>) {
    let (kept, speaker) = text_ranges(line);
    let text = kept
        .into_iter()
        .filter_map(|range| line.get(range))
        .collect();
    (text, speaker)
}

/// The parts of a line outside its markup tags, and the speaker of a `<v ...>` tag, if any.
fn text_ranges(line: &str) -> (Vec<Range<usize>>, Option<String>) {
    let find = |from: usize, ch: char| {
        line.get(from..)
            .and_then(|rest| rest.find(ch))
            .map(|at| from.saturating_add(at))
    };
    let mut kept = Vec::new();
    let mut speaker = None;
    let mut from = 0usize;
    while let Some(open) = find(from, '<') {
        // Without a `>` after this point none of the later `<` can open a tag either: the
        // rest is text (one scan, not one per `<`).
        let Some(close) = find(open, '>') else {
            break;
        };
        if open > from {
            kept.push(from..open);
        }
        if speaker.is_none() {
            speaker = line
                .get(open.saturating_add(1)..close)
                .and_then(speaker_from_tag);
        }
        from = close.saturating_add(1);
    }
    if from < line.len() {
        kept.push(from..line.len());
    }
    (kept, speaker)
}

fn speaker_from_tag(tag: &str) -> Option<String> {
    let after_v = tag.strip_prefix(['v', 'V'])?;
    let first = after_v.chars().next()?;
    if first != '.' && !first.is_ascii_whitespace() {
        return None;
    }
    let rest = if first == '.' {
        let ws = after_v.find(char::is_whitespace)?;
        after_v.get(ws..)?
    } else {
        after_v
    };
    let name = rest.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Whether `rest`, which starts with `&`, would be decoded as an entity.
pub(crate) fn starts_entity(rest: &str) -> bool {
    numeric_entity_at(rest).is_some() || entity_at(rest).1 > 1
}

fn decode_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        out.push_str(rest.get(..index).unwrap_or_default());
        let after = rest.get(index..).unwrap_or_default();
        if let Some((ch, consumed)) = numeric_entity_at(after) {
            out.push(ch);
            rest = after.get(consumed..).unwrap_or_default();
        } else {
            let (replacement, consumed) = entity_at(after);
            out.push_str(replacement);
            rest = after.get(consumed..).unwrap_or_default();
        }
    }
    out.push_str(rest);
    out
}

fn numeric_entity_at(input: &str) -> Option<(char, usize)> {
    const MAX_ENTITY_DIGITS: usize = 7;
    let rest = input.strip_prefix("&#")?;
    let (radix, digits, prefix_len) = if let Some(hex) = rest.strip_prefix(['x', 'X']) {
        (16, hex, 3)
    } else {
        (10, rest, 2)
    };
    let semi = digits
        .as_bytes()
        .iter()
        .take(MAX_ENTITY_DIGITS + 1)
        .position(|&b| b == b';')?;
    if semi == 0 {
        return None;
    }
    let code_str = digits.get(..semi)?;
    let valid_digits = if radix == 16 {
        code_str.bytes().all(|b| b.is_ascii_hexdigit())
    } else {
        code_str.bytes().all(|b| b.is_ascii_digit())
    };
    if !valid_digits {
        return None;
    }
    let code = u32::from_str_radix(code_str, radix).ok()?;
    let ch = char::from_u32(code).filter(|&c| c != '\0')?;
    Some((ch, prefix_len + semi + 1))
}

fn entity_at(input: &str) -> (&str, usize) {
    for (pattern, replacement) in [
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&apos;", "'"),
        ("&mdash;", "\u{2014}"),
        ("&ndash;", "\u{2013}"),
        ("&nbsp;", "\u{a0}"),
        ("&lrm;", "\u{200e}"),
        ("&rlm;", "\u{200f}"),
    ] {
        if input.starts_with(pattern) {
            return (replacement, pattern.len());
        }
    }
    ("&", 1)
}
