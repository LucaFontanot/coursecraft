//! The captions an export showed, collected frame by frame into SubRip cues.
//!
//! The times are the video's own, so trims, removed parts, pauses and a
//! slide's place in the video are already in them.

use coursecraft_media::Cue;

/// Most characters of one caption as shown: one cue at the reader's limit.
/// Cues that overlap are joined, so without it one frame's words could be as
/// long as the whole file.
pub(crate) const MAX_SHOWN_CHARS: usize = 4_000;

/// Most characters all cues of one export hold together.
pub(crate) const MAX_TRACK_CHARS: usize = 2_000_000;

/// `text` cut to [`MAX_SHOWN_CHARS`], and whether anything was cut.
pub(crate) fn cap_shown(mut text: String) -> (String, bool) {
    match text.char_indices().nth(MAX_SHOWN_CHARS) {
        Some((at, _)) => {
            text.truncate(at);
            text.shrink_to_fit();
            (text, true)
        }
        None => (text, false),
    }
}

/// Cues being collected. A cue stays open while the same clip shows the same
/// words.
#[derive(Debug, Default)]
pub(crate) struct CaptionTrack {
    cues: Vec<Cue>,
    open: Option<(String, String, u64)>,
    held: usize,
    full: bool,
}

impl CaptionTrack {
    /// Record what the frame starting at `at_ms` shows: the clip's object id
    /// and the words, or `None`.
    pub(crate) fn push(&mut self, at_ms: u64, shown: Option<(&str, &str)>) {
        let same = match (&self.open, shown) {
            (Some((object, text, _)), Some((next_object, next_text))) => {
                object == next_object && text == next_text
            }
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.close(at_ms);
        self.open = shown.map(|(object, text)| (object.to_owned(), text.to_owned(), at_ms));
    }

    fn close(&mut self, at_ms: u64) {
        if let Some((_, text, start_ms)) = self.open.take()
            && at_ms > start_ms
        {
            let held = self.held.saturating_add(text.chars().count());
            if self.full || held > MAX_TRACK_CHARS {
                self.full = true;
                return;
            }
            self.held = held;
            self.cues.push(Cue {
                start_ms,
                end_ms: at_ms,
                text,
            });
        }
    }

    /// The cues, the last one ending with the video at `end_ms`, and whether
    /// cues were left out because [`MAX_TRACK_CHARS`] was reached.
    pub(crate) fn finish(mut self, end_ms: u64) -> (Vec<Cue>, bool) {
        self.close(end_ms);
        (self.cues, self.full)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cue(start_ms: u64, end_ms: u64, text: &str) -> Cue {
        Cue {
            start_ms,
            end_ms,
            text: text.to_owned(),
        }
    }

    #[test]
    fn frames_with_the_same_words_make_one_cue() {
        let mut track = CaptionTrack::default();
        track.push(0, None);
        track.push(100, Some(("a", "One")));
        track.push(200, Some(("a", "One")));
        track.push(300, Some(("a", "Two")));
        track.push(400, None);
        track.push(500, Some(("b", "Two")));
        assert_eq!(
            track.finish(700),
            (
                vec![
                    cue(100, 300, "One"),
                    cue(300, 400, "Two"),
                    cue(500, 700, "Two")
                ],
                false
            )
        );
    }

    #[test]
    fn one_caption_and_all_captions_together_are_capped() {
        let (short, cut) = cap_shown("é".repeat(MAX_SHOWN_CHARS));
        assert_eq!((short.chars().count(), cut), (MAX_SHOWN_CHARS, false));
        let (long, cut) = cap_shown("é".repeat(MAX_SHOWN_CHARS + 1));
        assert_eq!((long.chars().count(), cut), (MAX_SHOWN_CHARS, true));

        let mut track = CaptionTrack::default();
        let fits = MAX_TRACK_CHARS / MAX_SHOWN_CHARS;
        for n in 0..fits as u64 + 10 {
            let id = n.to_string();
            track.push(n * 100, Some((&id, &long)));
        }
        let (cues, full) = track.finish((fits as u64 + 10) * 100);
        assert_eq!((cues.len(), full), (fits, true));
    }
}
