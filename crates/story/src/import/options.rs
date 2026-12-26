//! What a slide and a layer keep beside their objects and triggers: what happens when
//! the learner comes back, whether a layer can be seeked, the cue points of the timeline
//! and a layer shown as a dialog (catalog pages `slides.md` and `timeline.md`).

use coursecraft_course::{MAX_CUES, MAX_TIMELINE_DURATION_MS};
use serde_json::{Map, Value, json};

use super::context::Ctx;
use super::objects::{SlideCx, clip};
use super::values::{guid, ms};
use crate::NoteKind;
use crate::model::Item;

/// `@resetMode` → `revisit`: `y` resets, `n` keeps the state and the clock. `auto` is
/// the model's default.
pub(super) fn revisit(el: &Item, out: &mut Map<String, Value>) {
    let mode = match el.attr("resetMode") {
        Some("y") => "reset",
        Some("n") => "resume",
        _ => return,
    };
    out.insert("revisit".into(), json!(mode));
}

/// A layer's `@seek` → `allow_seek`. `auto` is the model's default.
pub(super) fn seek(layer: &Item, out: &mut Map<String, Value>) {
    let mode = match layer.attr("seek") {
        Some("y") => "yes",
        Some("n") => "no",
        _ => return,
    };
    out.insert("allow_seek".into(), json!(mode));
}

/// `tmProps › markers › marker` → `cue_points`: name and time, in time order. A cue
/// without a name takes its number. Cues past the most a timeline holds are reported.
pub(super) fn cue_points(
    cx: &mut Ctx<'_>,
    slide_no: usize,
    el: &Item,
    out: &mut Map<String, Value>,
) {
    let Some(markers) = el.child("tmProps").and_then(|t| t.child("markers")) else {
        return;
    };
    if markers.children("marker").nth(MAX_CUES).is_some() {
        cx.report.note(
            Some(slide_no),
            NoteKind::Object,
            format!("cue points after the first {MAX_CUES}"),
        );
    }
    let mut cues: Vec<(u32, String)> = markers
        .children("marker")
        .take(MAX_CUES)
        .enumerate()
        .filter_map(|(i, m)| {
            let at = ms(m, "t")?.min(MAX_TIMELINE_DURATION_MS);
            let name = m.attr("name").unwrap_or_default().trim();
            let name = if name.is_empty() {
                format!("Cue {}", i.saturating_add(1))
            } else {
                clip(name, 200)
            };
            Some((at, name))
        })
        .collect();
    if cues.is_empty() {
        return;
    }
    cues.sort_by_key(|(at, _)| *at);
    let list: Vec<Value> = cues
        .into_iter()
        .enumerate()
        .map(|(i, (at, name))| {
            json!({ "id": format!("cue{}", i.saturating_add(1)), "name": name, "at_ms": at })
        })
        .collect();
    out.insert("cue_points".into(), Value::Array(list));
}

/// `@presentAs="Dialog"` → `presentation: dialog`, with the objects that name and
/// describe it (`@labeledBy`, `@describedBy`) when they are on this layer.
pub(super) fn dialog(
    scx: &SlideCx<'_>,
    layer: &Item,
    index: usize,
    objects: &[Value],
    out: &mut Map<String, Value>,
) {
    if layer.attr("presentAs") != Some("Dialog") {
        return;
    }
    out.insert("presentation".into(), json!("dialog"));
    for (attr, field) in [
        ("labeledBy", "dialog_label"),
        ("describedBy", "dialog_description"),
    ] {
        let id = guid(layer, attr).and_then(|g| scx.scoped_id(Some(index), g));
        if let Some(id) = id
            && objects
                .iter()
                .any(|o| o.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            out.insert(field.into(), json!(id));
        }
    }
}
