//! Course-wide settings kept outside the slides: the publish standard and the LMS status
//! (catalog page `project.md`), where the course starts, and the player's logo, resources
//! and language (`player.md`).
//!
//! The publish document also holds server names, accounts and an encoded password. Only
//! the two attributes named in [`last_publish`] are read from it.

use coursecraft_course::{is_image_src, is_language_tag_valid, is_valid_link_url};
use serde_json::{Map, Value, json};

use super::context::Ctx;
use super::objects::clip;
use super::player;
use super::values::{guid, inner_document};
use crate::NoteKind;
use crate::model::Item;

/// The project setting that holds the publish document (`propLst › prop@id=3`).
const PUBLISH_SETTING: &str = "3";
/// Entries read from the player's resources, at most (hostile input).
const MAX_RESOURCES: usize = 200;

/// `state › lms` of the publish document → the settings the Publish window starts from:
/// `@type` → `standard`, `@reporting` → `lms_status`. The edition of SCORM 2004 has no
/// choice of its own here (every package is written for the 4th). Both change what the LMS
/// is told, so the report says what they do.
pub(super) fn last_publish(cx: &mut Ctx<'_>, root: &Item) -> Option<Value> {
    let text = root
        .child("propLst")?
        .children("prop")
        .find(|p| p.attr("id") == Some(PUBLISH_SETTING))?
        .text();
    let state = inner_document(&text)?;
    let lms = state.child("lms")?;
    let (standard, name) = match lms.attr("type")? {
        "Scorm1_2" => ("scorm12", "SCORM 1.2"),
        "Scorm2004" => ("scorm2004", "SCORM 2004"),
        other => {
            left_out(cx, "publish standard", other);
            return None;
        }
    };
    let mut out = Map::new();
    out.insert("standard".into(), json!(standard));
    to_check(
        cx,
        format!("The Publish window starts with {name}, the project's own choice"),
    );
    let status = match lms.attr("reporting") {
        Some("PassedIncomplete") => Some(("passed_incomplete", "passed")),
        Some("CompletedIncomplete") => Some(("completed_incomplete", "completed")),
        Some(other) if !other.is_empty() => {
            left_out(cx, "LMS status", other);
            None
        }
        _ => None,
    };
    if let Some((status, done)) = status {
        out.insert("lms_status".into(), json!(status));
        // The words are SCORM 1.2's: SCORM 2004 reports completion and success apart.
        let only = if standard == "scorm12" {
            ""
        } else {
            "If you publish as SCORM 1.2: "
        };
        to_check(
            cx,
            format!(
                "{only}The LMS is told only {done} or incomplete, as in the project. A learner who fails the quiz is reported as incomplete, not as failed"
            ),
        );
    }
    Some(Value::Object(out))
}

fn to_check(cx: &mut Ctx<'_>, detail: String) {
    cx.report.note(None, NoteKind::Setting, detail);
}

fn left_out(cx: &mut Ctx<'_>, what: &str, value: &str) {
    cx.report.note(
        None,
        NoteKind::Object,
        format!("{what} {}", clip(value, 40)),
    );
}

/// `story@pG`: the scene shown first, as its first slide. `None` when that is where the
/// course starts anyway; otherwise the report says so.
pub(super) fn start_slide(cx: &mut Ctx<'_>, root: &Item) -> Option<Value> {
    let first = cx.scene_first.get(guid(root, "pG")?)?.clone();
    // Scene slides are numbered in play order, from `slide1`.
    if first == "slide1" {
        return None;
    }
    let number = first.trim_start_matches("slide");
    to_check(
        cx,
        format!(
            "The course starts on slide {number}, where the project's start scene begins, not on slide 1"
        ),
    );
    Some(json!(first))
}

/// `resources › items › item` → the player's `resources`: a title and a web address
/// (`@title`, `@url`). Files and anything else are reported. Nothing comes in when the
/// project hides its Resources tab, since CourseCraft shows the tab when it has entries.
pub(super) fn resources(cx: &mut Ctx<'_>, props: &Item) -> Vec<Value> {
    let Some(items) = props.child("resources").and_then(|r| r.child("items")) else {
        return Vec::new();
    };
    let count = items.children("item").count();
    if count == 0 {
        return Vec::new();
    }
    if player::tab(props, "resources") == Some(false) {
        to_check(
            cx,
            "Player resources left out: the project hides its Resources tab".to_string(),
        );
        return Vec::new();
    }
    let mut out = Vec::new();
    for item in items.children("item").take(MAX_RESOURCES) {
        let title = item.attr("title").unwrap_or_default().trim();
        let url = item.attr("url").unwrap_or_default().trim();
        if title.is_empty() || !is_valid_link_url(url) {
            cx.report.note(
                None,
                NoteKind::Object,
                "player resource without a title and a web address",
            );
            continue;
        }
        out.push(json!({
            "id": format!("resource{}", out.len().saturating_add(1)),
            "title": clip(title, 200),
            "target": { "kind": "url", "url": url },
        }));
    }
    if count > MAX_RESOURCES {
        cx.report.note(
            None,
            NoteKind::Object,
            format!("player resources after the first {MAX_RESOURCES}"),
        );
    }
    out
}

/// One line for the texts that shrink, or resize their box, to fit (`@autoFit`). What that
/// did to the saved sizes depends on project flags whose meaning is not known
/// (`UseNewAutofitDefaults`, `autofitUpgraded`), so text and boxes keep the size they were
/// saved with. A text that leaves the choice to its layout is not counted.
pub(super) fn text_fit<'e>(cx: &mut Ctx<'_>, slides: impl Iterator<Item = &'e Item>) {
    let mut count = 0usize;
    for slide in slides {
        let layers = slide.child("sldLayerLst").into_iter();
        let surfaces = std::iter::once(slide).chain(layers.flat_map(Item::elements));
        for object in surfaces
            .filter_map(|s| s.child("shapeLst"))
            .flat_map(Item::elements)
        {
            let fits = matches!(object.attr("autoFit"), Some("shrink" | "resize"));
            let has_text = ["plain", "text"]
                .into_iter()
                .find_map(|t| object.child_text(t))
                .is_some_and(|t| !t.trim().is_empty());
            if fits && has_text {
                count = count.saturating_add(1);
            }
        }
    }
    if count > 0 {
        let texts = if count == 1 { "text" } else { "texts" };
        to_check(
            cx,
            format!(
                "{count} {texts} set to shrink or to resize the box to fit: they keep the size saved in the project"
            ),
        );
    }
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
