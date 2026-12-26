//! Find and replace in captions. A caption file is media next to the course, which the engine
//! does not hold, so the editor searches the cues and gives the clip a new file, as the
//! captions window does.

use std::collections::BTreeMap;
use std::sync::Arc;

use coursecraft_course::{
    Course, Hit, MAX_HITS, Object, ObjectKind, Slide, StringTarget, find_matches,
    replace_in_target, snippet,
};
use coursecraft_media::webvtt::{MAX_CUE_CHARS, MAX_INPUT_BYTES};
use coursecraft_media::{Cue, parse_webvtt, to_webvtt};
use serde_json::{Value as Json, json};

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
    /// Where it is, for the result list.
    place: String,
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
    // Clips can share a file.
    let mut files: BTreeMap<&str, Vec<Cue>> = BTreeMap::new();
    for clip in clips(&editor.session.course) {
        let cues = files
            .entry(clip.file)
            .or_insert_with(|| cues_of(editor, clip.file));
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
                    field: format!("{CAPTION_PREFIX}{index}"),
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
/// course changes when the returned steps run.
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
    let only_cue = only.and_then(|hit| hit.field.strip_prefix(CAPTION_PREFIX)?.parse().ok());
    if only.is_some() && only_cue.is_none() {
        return changes;
    }
    let targets: Vec<(String, String, String)> = clips(&editor.session.course)
        .into_iter()
        .filter(|clip| {
            only.is_none_or(|hit| {
                hit.slide.as_deref() == Some(clip.slide.id.as_str())
                    && hit.object.as_deref() == Some(clip.object.id.as_str())
                    && hit.layer.as_deref() == clip.layer
            })
        })
        .map(|clip| {
            (
                clip.slide.id.clone(),
                clip.object.id.clone(),
                clip.file.to_owned(),
            )
        })
        .collect();
    // The new file of each old one, or `None` when nothing in it changes.
    let mut renamed: BTreeMap<String, Option<String>> = BTreeMap::new();
    for (slide, object, file) in targets {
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
                json!({ "slide": slide, "object": object, "captions": new_file }),
            ));
        }
    }
    changes
}

/// Write the captions of `file` with the replacements to a new media file and return its name.
fn replace_in_file(
    editor: &mut Editor,
    file: &str,
    query: Query<'_>,
    replacement: &str,
    only_cue: Option<usize>,
    changes: &mut CaptionChanges,
) -> Option<String> {
    let mut cues = cues_of(editor, file);
    let mut replaced = 0u64;
    for (index, cue) in cues.iter_mut().enumerate() {
        if only_cue.is_some_and(|only| only != index) {
            continue;
        }
        let mut text = cue.text.clone();
        let outcome = replace_in_target(
            StringTarget::Plain(&mut text),
            query.text,
            replacement,
            query.case_sensitive,
            query.whole_word,
            MAX_CUE_CHARS,
        );
        changes.skipped = changes.skipped.saturating_add(outcome.skipped as u64);
        if outcome.too_long {
            changes.too_large = changes.too_large.saturating_add(1);
            continue;
        }
        if outcome.replaced == 0 {
            continue;
        }
        if text.trim().is_empty() {
            changes.skipped_empty = changes.skipped_empty.saturating_add(1);
            continue;
        }
        replaced = replaced.saturating_add(outcome.replaced as u64);
        cue.text = text;
    }
    if replaced == 0 {
        return None;
    }
    let vtt = to_webvtt(&cues);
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

/// The cues of a caption file; none when it is missing or cannot be read.
fn cues_of(editor: &Editor, file: &str) -> Vec<Cue> {
    editor
        .media
        .get(file)
        .and_then(|bytes| parse_webvtt(bytes).ok())
        .unwrap_or_default()
}

/// Every clip with captions: the slides in play order, then masters and bank slides.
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
        .chain(course.banks.iter().flat_map(|bank| bank.slides.iter()));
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
        let (ObjectKind::Audio {
            captions: Some(file),
            ..
        }
        | ObjectKind::Video {
            captions: Some(file),
            ..
        }) = &object.kind
        else {
            continue;
        };
        let name = if object.name.is_empty() {
            &object.id
        } else {
            &object.name
        };
        out.push(Clip {
            slide,
            layer,
            object,
            file,
            place: format!("{place} › {name}"),
        });
    }
}
