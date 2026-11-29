//! Object states (catalog page `states.md`): the states an object can change to, what
//! each one changes, and the Normal state's copy that replaces the base look.

use serde_json::{Map, Value, json};

use super::colors::to_hex;
use super::objects::{SlideCx, clip, fill, placeholder, rich, shape_text, styled};
use super::values::first_child;
use crate::model::Item;

/// Hidden with the timeline's eye toggle: bit `0x20` of the object's `state` flags.
/// The published player leaves such an object out until a trigger shows it.
pub(crate) fn hidden_on_timeline(el: &Item) -> bool {
    el.attr("state")
        .and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|f| f & 0x20 != 0)
}

/// A `Normal` state that carries its own copy of the object replaces the base
/// look: the published player draws the copy's fill and text, not the base's.
pub(crate) fn apply_normal_state(scx: &SlideCx<'_>, el: &Item, kind: &mut Value) {
    let Some(copy) = el.child("stateLst").and_then(|list| {
        list.elements()
            .take(32)
            .find(|s| state_name(s.attr("name").unwrap_or_default()) == "normal")
            .and_then(|s| s.child("shapeLst"))
            .and_then(first_child)
    }) else {
        return;
    };
    let Value::Object(k) = kind else { return };
    match k.get("type").and_then(Value::as_str) {
        Some("shape") => {
            if k.get("fill_style").is_none() {
                match fill(copy.child("bG"), scx.palette) {
                    Some(Some(c)) => {
                        k.insert("fill".into(), json!(to_hex(c)));
                    }
                    Some(None) => {
                        k.insert("fill".into(), json!("#00000000"));
                    }
                    None => {}
                }
            }
            if let Some(t) = rich(scx, copy) {
                k.insert("text".into(), shape_text(t, el, placeholder(scx, el)));
            }
        }
        Some("text") => {
            if let Some(t) = rich(scx, copy) {
                for key in ["text", "style", "runs", "paragraphs"] {
                    k.remove(key);
                }
                k.extend(styled(t, el, placeholder(scx, el)));
            }
        }
        _ => {}
    }
}

/// Built-in state names as CourseCraft spells them; custom names kept as written.
pub(crate) fn state_name(name: &str) -> String {
    match name {
        "Normal" => "normal".into(),
        "Hover" => "hover".into(),
        "Down" => "down".into(),
        "Visited" => "visited".into(),
        "Selected" => "selected".into(),
        "Disabled" => "disabled".into(),
        "Hidden" => "hidden".into(),
        other => clip(other.trim(), 64),
    }
}

/// States other than Normal, each as a `StateDef` carrying what differs from the
/// base object: text, fill or picture.
pub(crate) fn states(scx: &SlideCx<'_>, el: &Item, base: &Map<String, Value>) -> Vec<Value> {
    let Some(list) = el.child("stateLst") else {
        return Vec::new();
    };
    let base_kind = base.get("kind");
    let mut out: Vec<Value> = Vec::new();
    for state in list.elements().take(32) {
        let name = state_name(state.attr("name").unwrap_or_default());
        if name.is_empty() || name == "normal" || name == "hidden" {
            continue;
        }
        if out
            .iter()
            .any(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str()))
        {
            continue;
        }
        let mut def = Map::new();
        def.insert("name".into(), json!(name));
        if let Some(copy) = state.child("shapeLst").and_then(first_child) {
            state_overrides(scx, el, copy, base_kind, &mut def);
        }
        out.push(Value::Object(def));
    }
    out
}

fn state_overrides(
    scx: &SlideCx<'_>,
    el: &Item,
    copy: &Item,
    base_kind: Option<&Value>,
    def: &mut Map<String, Value>,
) {
    let base_type = base_kind
        .and_then(|k| k.get("type"))
        .and_then(Value::as_str);
    if base_type == Some("shape")
        && let Some(Some(c)) = fill(copy.child("bG"), scx.palette)
    {
        let hex = to_hex(c);
        if base_kind
            .and_then(|k| k.get("fill"))
            .and_then(Value::as_str)
            != Some(hex.as_str())
        {
            def.insert("fill".into(), json!(hex));
        }
    }
    if matches!(base_type, Some("shape" | "text"))
        && let Some(t) = rich(scx, copy)
    {
        let base_text = match base_type {
            Some("shape") => base_kind
                .and_then(|k| k.get("text"))
                .and_then(|t| t.get("text")),
            _ => base_kind.and_then(|k| k.get("text")),
        };
        if base_text.and_then(Value::as_str) != Some(t.text.as_str()) {
            def.insert("text".into(), json!(t.text));
        }
        // A copy that stores its text as plain text only keeps the base's look:
        // the published player draws it with the Normal formatting.
        if !formatted_text(copy) {
            return;
        }
        // The look of the text changes too (a hover turning the label white, say):
        // carry the state's own style and runs when they differ from the base's.
        let base_text_obj = match base_type {
            Some("shape") => base_kind.and_then(|k| k.get("text")),
            _ => base_kind,
        };
        let ph = placeholder(scx, el);
        let state_text = if base_type == Some("shape") {
            shape_text(t, el, ph)
        } else {
            Value::Object(styled(t, el, ph))
        };
        for (from, to) in [("style", "text_style"), ("runs", "runs")] {
            let theirs = state_text.get(from);
            let ours = base_text_obj.and_then(|b| b.get(from));
            if let Some(v) = theirs
                && Some(v) != ours
            {
                def.insert(to.into(), v.clone());
            }
        }
    }
}

/// Whether `copy` stores formatted text (paragraphs or a text document), not
/// only the plain text a state copy keeps when its look follows Normal.
fn formatted_text(copy: &Item) -> bool {
    copy.child("parLst")
        .is_some_and(|pl| pl.elements().next().is_some())
        || ["text", "fmtText"]
            .into_iter()
            .any(|f| copy.child(f).is_some_and(|t| !t.text().trim().is_empty()))
}
