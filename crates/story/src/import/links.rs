//! Text hyperlinks (catalog page `text.md`). A span names its link by `Style@LinkId`; the
//! object's `hLinkLst › item` with that id holds a `txtHlink`, whose `@trigG` names the
//! `hlinkTrig` of the same object, and that trigger's `data` says where the link goes.

use std::collections::HashMap;

use coursecraft_course::is_valid_link_url;
use serde_json::{Value, json};

use super::context::Ctx;
use super::text::RichText;
use super::values::{f, flag, g, guid};
use crate::NoteKind;
use crate::model::{Data, DataAction, Element, Item, Other, Scene, Slide, raw};

/// Elements visited on one slide, and links kept from it, at most (hostile input).
const MAX_VISITED: usize = 100_000;
const MAX_LINKS: usize = 1_000;

/// Every text link of a slide the model has a word for, by the ids a span can name it
/// by. State copies repeat their object's links under the same ids; the first one counts.
/// A link that does something else (shows a layer, say) is reported.
pub(super) fn of_slide(cx: &mut Ctx<'_>, slide_no: usize, root: &Item) -> HashMap<String, Value> {
    let mut items: Vec<&Item> = Vec::new();
    let mut triggers: HashMap<&str, &Item> = HashMap::new();
    let mut stack = vec![root];
    let mut visited = 0usize;
    while let Some(el) = stack.pop() {
        visited = visited.saturating_add(1);
        if visited > MAX_VISITED {
            break;
        }
        match el.local() {
            "hLinkLst" => items.extend(el.children("item")),
            "hlinkTrig" => {
                if let Some(id) = guid(el, "g") {
                    triggers.entry(id).or_insert(el);
                }
            }
            _ => {}
        }
        stack.extend(el.elements());
    }
    let mut out: HashMap<String, Value> = HashMap::new();
    let mut reported: Vec<&str> = Vec::new();
    if items.len() > MAX_LINKS {
        cx.report.note(
            Some(slide_no),
            NoteKind::Trigger,
            format!("text links after the first {MAX_LINKS}"),
        );
    }
    for item in items.into_iter().take(MAX_LINKS) {
        let Some(link) = item.child("txtHlink") else {
            continue;
        };
        let Some(trigger) = guid(link, "trigG") else {
            continue;
        };
        // A link that is turned off has not been seen in a project: it is reported too.
        let target = triggers
            .get(trigger)
            .filter(|_| flag(link, "enabled") != Some(false))
            .and_then(|t| t.first::<Data>())
            .and_then(|d| target(cx, d));
        let Some(target) = target else {
            if !reported.contains(&trigger) {
                reported.push(trigger);
                cx.report.note(
                    Some(slide_no),
                    NoteKind::Trigger,
                    "text link that does not open a slide or a web address",
                );
            }
            continue;
        };
        for id in [guid(item, "id"), guid(link, "g")].into_iter().flatten() {
            out.entry(id.to_string()).or_insert_with(|| target.clone());
        }
    }
    out
}

/// Where a link's trigger goes, as a text run's `link`.
fn target(cx: &Ctx<'_>, data: &Data) -> Option<Value> {
    if f(&data.enabled) == Some(false) {
        return None;
    }
    match data.action.as_ref()? {
        DataAction::JumpToSlide => {
            let to = data.first::<Slide>().and_then(|s| g(&s.jump_g))?;
            Some(json!({ "type": "slide", "slide": cx.slide_id(to)? }))
        }
        DataAction::JumpToScene => {
            let to = data.first::<Scene>().and_then(|s| g(&s.jump_g))?;
            Some(json!({ "type": "slide", "slide": cx.scene_first.get(to)? }))
        }
        DataAction::JumpToFileUrl => {
            let url = data.first::<Other>().and_then(|o| raw(&o.open))?.trim();
            is_valid_link_url(url).then(|| json!({ "type": "url", "url": url }))
        }
        _ => None,
    }
}

/// Put the links `text` names on its runs.
pub(super) fn apply(links: &HashMap<String, Value>, text: &mut RichText) {
    for (run, id) in &text.links {
        if let Some(link) = links.get(id)
            && let Some(Value::Object(run)) = text.runs.get_mut(*run)
        {
            run.insert("link".into(), link.clone());
        }
    }
}
