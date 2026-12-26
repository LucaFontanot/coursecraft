//! Find and replace in captions. A caption file is media next to the course, which the engine
//! does not hold, so the editor searches the cues and gives the clip a new file, as the
//! captions window does. The new file is the old one with other words: cue settings, notes,
//! styles and tags stay as they are.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::Arc;

use coursecraft_course::{
    Course, Hit, MAX_HITS, Object, Slide, find_matches, snippet, variable_reference_spans,
};
use coursecraft_media::webvtt::{MAX_CUE_CHARS, MAX_INPUT_BYTES};
use coursecraft_media::{Cue, locate_cues, parse_webvtt};
use serde_json::Value as Json;

use crate::Editor;

/// Start of the `field` of a cue, before its index in the file.
const CAPTION_PREFIX: &str = "captions/";

/// What is searched for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Query<'a> {
    pub text: &'a str,
    pub case_sensitive: bool,
    pub whole_word: bool,
}

/// The commands that put replaced captions in place, and what they do.
#[derive(Debug, Default)]
pub(crate) struct CaptionChanges {
    pub steps: Vec<(String, Json)>,
    /// Caption files added to the media for `steps`; take them out again when those fail.
    pub added: Vec<String>,
    pub replaced: u64,
    /// Matches inside a `%name%` reference, left alone.
    pub skipped: u64,
    /// Matches cut by a tag or inside a speaker's name, left alone.
    pub skipped_tags: u64,
    /// Cues that would have been left empty, left alone.
    pub skipped_empty: u64,
    /// Files that would have become too large, left alone.
    pub too_large: u64,
}

/// A clip with captions.
struct Clip<'a> {
    slide: &'a Slide,
    layer: Option<&'a str>,
    object: &'a Object,
    file: &'a str,
    /// The further language of these captions; `None` for the clip's first ones.
    language: Option<&'a str>,
    /// Where it is, for the result list.
    place: String,
}

/// The field of a hit in cue `index`, naming the language when the captions are not the
/// clip's first ones.
fn caption_field(index: usize, language: Option<&str>) -> String {
    match language {
        Some(language) => format!("{CAPTION_PREFIX}{index}@{language}"),
        None => format!("{CAPTION_PREFIX}{index}"),
    }
}

/// The cue and the language [`caption_field`] wrote.
fn caption_of_field(field: &str) -> Option<(usize, Option<&str>)> {
    let rest = field.strip_prefix(CAPTION_PREFIX)?;
    let (index, language) = match rest.split_once('@') {
        Some((index, language)) => (index, Some(language)),
        None => (rest, None),
    };
    Some((index.parse().ok()?, language))
}

/// Whether a hit is a caption, which `course.replace` does not know.
pub(crate) fn is_caption(hit: &Hit) -> bool {
    hit.field.starts_with(CAPTION_PREFIX)
}

/// Every caption that matches, at most [`MAX_HITS`], and whether there were more.
pub(crate) fn find(editor: &Editor, query: Query<'_>) -> (Vec<Hit>, bool) {
    let mut hits = Vec::new();
    if query.text.is_empty() {
        return (hits, false);
    }
    // Clips can share a file: its captions are listed once, with the first of them.
    let mut files: BTreeSet<&str> = BTreeSet::new();
    for clip in clips(&editor.session.course) {
        if !files.insert(clip.file) {
            continue;
        }
        let cues = cues_of(editor, clip.file);
        for (index, cue) in cues.iter().enumerate() {
            for range in find_matches(
                &cue.text,
                query.text,
                query.case_sensitive,
                query.whole_word,
            ) {
                if hits.len() >= MAX_HITS {
                    return (hits, true);
                }
                let (snippet, snippet_match) = snippet(&cue.text, range.clone());
                hits.push(Hit {
                    slide: Some(clip.slide.id.clone()),
                    object: Some(clip.object.id.clone()),
                    layer: clip.layer.map(str::to_owned),
                    field: caption_field(index, clip.language),
                    label: crate::i18n::translate_with(
                        "{place} › Captions at {time}",
                        &[
                            ("place", &clip.place),
                            (
                                "time",
                                &crate::i18n::ltr(&crate::captions_editor::format_cue_time(
                                    cue.start_ms,
                                )),
                            ),
                        ],
                    ),
                    snippet,
                    snippet_match,
                    start: range.start,
                    end: range.end,
                });
            }
        }
    }
    (hits, false)
}

/// Replace in the cue of `only`, or in every caption. The new files go into the media; the
/// course changes when the returned steps run. Clips that share a file still share the new one.
pub(crate) fn plan(
    editor: &mut Editor,
    query: Query<'_>,
    replacement: &str,
    only: Option<&Hit>,
) -> CaptionChanges {
    let mut changes = CaptionChanges::default();
    if query.text.is_empty() {
        return changes;
    }
    let only_cue = only.and_then(|hit| caption_of_field(&hit.field).map(|(index, _)| index));
    if only.is_some() && only_cue.is_none() {
        return changes;
    }
    let all = clips(&editor.session.course);
    let only_file = only.and_then(|hit| {
        let (_, language) = caption_of_field(&hit.field)?;
        all.iter()
            .find(|clip| {
                hit.slide.as_deref() == Some(clip.slide.id.as_str())
                    && hit.object.as_deref() == Some(clip.object.id.as_str())
                    && hit.layer.as_deref() == clip.layer
                    && language == clip.language
            })
            .map(|clip| clip.file)
    });
    if only.is_some() && only_file.is_none() {
        return changes;
    }
    let targets: Vec<(String, String, String, Option<String>)> = all
        .iter()
        .filter(|clip| only_file.is_none_or(|file| file == clip.file))
        .map(|clip| {
            (
                clip.slide.id.clone(),
                clip.object.id.clone(),
                clip.file.to_owned(),
                clip.language.map(str::to_owned),
            )
        })
        .collect();
    // The new file of each old one, or `None` when nothing in it changes.
    let mut renamed: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (slide, object, file, language) in targets {
        let new_file = match renamed.get(&file) {
            Some(known) => known.clone(),
            None => {
                let new_file =
                    replace_in_file(editor, &file, query, replacement, only_cue, &mut changes);
                renamed.insert(file, new_file.clone());
                new_file
            }
        };
        if let Some(new_file) = new_file {
            changes.steps.push((
                "object.set_captions".to_owned(),
                crate::captions_editor::set_captions_params(
                    &slide,
                    &object,
                    Some(&new_file),
                    language.as_deref(),
                ),
            ));
        }
    }
    changes
}

/// Write the captions of `file` with the replacements to a new media file and return its name.
/// Only the text lines of the cues that match change.
fn replace_in_file(
    editor: &mut Editor,
    file: &str,
    query: Query<'_>,
    replacement: &str,
    only_cue: Option<usize>,
    changes: &mut CaptionChanges,
) -> Option<String> {
    let source = String::from_utf8_lossy(editor.media.get(file)?).into_owned();
    let cues = locate_cues(&source).ok()?;
    let mut replaced = 0u64;
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for (index, located) in cues.iter().enumerate() {
        if only_cue.is_some_and(|only| only != index) {
            continue;
        }
        let text = &located.cue.text;
        let references = variable_reference_spans(text);
        let mut matches: Vec<Range<usize>> = Vec::new();
        let mut places: Vec<Range<usize>> = Vec::new();
        for found in find_matches(text, query.text, query.case_sensitive, query.whole_word) {
            if references
                .iter()
                .any(|span| found.start < span.end && span.start < found.end)
            {
                changes.skipped = changes.skipped.saturating_add(1);
            } else if let Some(place) = located.source_range(&found) {
                matches.push(found);
                places.push(place);
            } else {
                changes.skipped_tags = changes.skipped_tags.saturating_add(1);
            }
        }
        if matches.is_empty() {
            continue;
        }
        let new_text = splice(text, &matches, replacement);
        let length = new_text.chars().count();
        if length > MAX_CUE_CHARS && length > text.chars().count() {
            changes.too_large = changes.too_large.saturating_add(1);
            continue;
        }
        if new_text.trim().is_empty() {
            changes.skipped_empty = changes.skipped_empty.saturating_add(1);
            continue;
        }
        replaced = replaced.saturating_add(matches.len() as u64);
        edits.push((
            located.lines.clone(),
            located.replaced_lines(&source, &places, replacement),
        ));
    }
    if replaced == 0 {
        return None;
    }
    // The cues are in time order, the file need not be.
    edits.sort_by_key(|(lines, _)| lines.start);
    let mut vtt = String::with_capacity(source.len());
    let mut last = 0usize;
    for (lines, text) in &edits {
        vtt.push_str(source.get(last..lines.start).unwrap_or_default());
        vtt.push_str(text);
        last = lines.end;
    }
    vtt.push_str(source.get(last..).unwrap_or_default());
    if vtt.len() > MAX_INPUT_BYTES {
        changes.too_large = changes.too_large.saturating_add(1);
        return None;
    }
    let stem = std::path::Path::new(file)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("captions");
    let name = crate::sanitize_media_src(&format!("{stem}-edited.vtt"), &editor.media);
    editor.media.push(name.clone(), Arc::from(vtt.into_bytes()));
    changes.added.push(name.clone());
    changes.replaced = changes.replaced.saturating_add(replaced);
    Some(name)
}

/// `text` with each of `ranges`, in order, replaced.
fn splice(text: &str, ranges: &[Range<usize>], replacement: &str) -> String {
    let mut out = String::new();
    let mut last = 0usize;
    for range in ranges {
        out.push_str(text.get(last..range.start).unwrap_or_default());
        out.push_str(replacement);
        last = range.end;
    }
    out.push_str(text.get(last..).unwrap_or_default());
    out
}

/// The cues of a caption file; none when it is missing or cannot be read.
fn cues_of(editor: &Editor, file: &str) -> Vec<Cue> {
    editor
        .media
        .get(file)
        .and_then(|bytes| parse_webvtt(bytes).ok())
        .unwrap_or_default()
}

/// Every clip with captions: the slides in play order, then masters, bank slides, the feedback
/// layouts and templates.
fn clips(course: &Course) -> Vec<Clip<'_>> {
    let mut out = Vec::new();
    for (index, slide) in course.slides().enumerate() {
        let place = crate::i18n::translate_with(
            "Slide {n}",
            &[("n", &crate::i18n::ltr(&index.saturating_add(1).to_string()))],
        );
        clips_on(slide, &place, &mut out);
    }
    let rest = course
        .masters
        .iter()
        .chain(course.banks.iter().flat_map(|bank| bank.slides.iter()))
        .chain(course.feedback_layouts.as_ref())
        .chain(&course.templates);
    for slide in rest {
        let place = if slide.title.is_empty() {
            &slide.id
        } else {
            &slide.title
        };
        clips_on(slide, place, &mut out);
    }
    out
}

fn clips_on<'a>(slide: &'a Slide, place: &str, out: &mut Vec<Clip<'a>>) {
    let base = slide.objects.iter().map(|object| (None, object));
    let layers = slide.layers.iter().flat_map(|layer| {
        layer
            .objects
            .iter()
            .map(move |object| (Some(layer.id.as_str()), object))
    });
    for (layer, object) in base.chain(layers) {
        let name = if object.name.is_empty() {
            &object.id
        } else {
            &object.name
        };
        let first = object.kind.captions().map(|file| (file, None));
        let further = object
            .kind
            .caption_tracks()
            .iter()
            .map(|track| (track.src.as_str(), Some(track.language.as_str())));
        for (file, language) in first.into_iter().chain(further) {
            out.push(Clip {
                slide,
                layer,
                object,
                file,
                language,
                place: format!("{place} › {name}"),
            });
        }
    }
}
