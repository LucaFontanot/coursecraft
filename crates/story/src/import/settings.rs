//! Course-wide settings kept outside the slides: the publish standard and the LMS status
//! (catalog page `project.md`), where the course starts, the player's logo and the
//! language of the player's strings (`player.md`).
//!
//! The publish document also holds server names, accounts and an encoded password. Only
//! the three attributes named in [`last_publish`] are read from it.

use coursecraft_course::{is_image_src, is_language_tag_valid};
use serde_json::{Map, Value, json};

use super::context::Ctx;
use super::objects::clip;
use super::player;
use super::values::{guid, inner_document};
use crate::NoteKind;
use crate::model::Item;

/// The project setting that holds the publish document (`propLst › prop@id=3`).
const PUBLISH_SETTING: &str = "3";

/// `state › lms` of the publish document → the settings the Publish window starts from:
/// `@type` → `standard`, `@reporting` → `lms_status`. The edition of SCORM 2004 has no
/// choice of its own here (every package is written for the 4th).
pub(super) fn last_publish(cx: &mut Ctx<'_>, root: &Item) -> Option<Value> {
    let text = root
        .child("propLst")?
        .children("prop")
        .find(|p| p.attr("id") == Some(PUBLISH_SETTING))?
        .text();
    let state = inner_document(&text)?;
    let lms = state.child("lms")?;
    let standard = match lms.attr("type")? {
        "Scorm1_2" => "scorm12",
        "Scorm2004" => "scorm2004",
        other => {
            left_out(cx, "publish standard", other);
            return None;
        }
    };
    let mut out = Map::new();
    out.insert("standard".into(), json!(standard));
    match lms.attr("reporting") {
        Some("PassedIncomplete") => {
            out.insert("lms_status".into(), json!("passed_incomplete"));
        }
        Some("CompletedIncomplete") => {
            out.insert("lms_status".into(), json!("completed_incomplete"));
        }
        Some(other) if !other.is_empty() => left_out(cx, "LMS status", other),
        _ => {}
    }
    Some(Value::Object(out))
}

fn left_out(cx: &mut Ctx<'_>, what: &str, value: &str) {
    cx.report.note(
        None,
        NoteKind::Object,
        format!("{what} {}", clip(value, 40)),
    );
}

/// `story@pG`: the scene shown first, as its first slide. `None` when that is where the
/// course starts anyway.
pub(super) fn start_slide(cx: &Ctx<'_>, root: &Item) -> Option<Value> {
    let first = cx.scene_first.get(guid(root, "pG")?)?;
    // Scene slides are numbered in play order, from `slide1`.
    (first != "slide1").then(|| json!(first))
}

/// `logo@assetguid`, copied into the media, unless the player hides the logo.
pub(super) fn logo(cx: &mut Ctx<'_>, props: &Item) -> Option<String> {
    let asset = props.child("logo").and_then(|l| guid(l, "assetguid"))?;
    let options = props.child("control_options");
    if options.and_then(|o| player::option(o, "logo_enabled")) == Some(false) {
        return None;
    }
    cx.media_at(Some(asset), None, "player logo")
        .filter(|path| is_image_src(path))
}

/// `textlabels@code`: the language of the player's strings, taken as the course's.
/// `en-US` is what a project starts with whatever its text is, so it says nothing and
/// the language stays unset.
pub(super) fn language(props: &Item) -> Option<String> {
    let code = props.child("textlabels")?.attr("code")?.trim();
    (code != "en-US" && is_language_tag_valid(code)).then(|| code.to_string())
}
