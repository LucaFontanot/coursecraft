//! Reads what development builds before 0.22.0 saved: other names for the
//! completion rules, for the videos Next waits for and for the ids of translated
//! chart words.
//!
//! No such shape reads as a present one, so nothing here runs for a file that
//! reads as it is. See `docs/spec/course-model.md` › Files of earlier builds.

use std::borrow::Cow;

use serde_json::{Map, Value, json};

/// Turn the old shapes anywhere in `value` (a course, a player preset, copied
/// slides or objects) into the present ones. Returns whether anything changed.
/// A shape that is only half old is left alone, for reading to refuse.
pub fn update_old_json(value: &mut Value) -> bool {
    let tracking = value
        .get_mut("tracking")
        .and_then(Value::as_object_mut)
        .is_some_and(update_tracking);
    update_nested(value) || tracking
}

/// The present id of a translated text: chart words had other ids. Every other
/// id comes back as it is.
#[must_use]
pub fn present_text_id(id: &str) -> Cow<'_, str> {
    let present = || {
        let (rest, index) = id.rsplit_once('/')?;
        if index.is_empty() || !index.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let (object, field) = if let Some(object) = rest.strip_suffix("/chart/category") {
            (object, format!("categories/{index}"))
        } else {
            let object = rest.strip_suffix("/chart/series")?;
            (object, format!("series/{index}/name"))
        };
        object
            .contains("/object/")
            .then(|| format!("{object}/{field}"))
    };
    present().map_or(Cow::Borrowed(id), Cow::Owned)
}

/// The parts that stand at any depth: Next, and the ids of translated texts. JSON
/// text nests at most 128 deep, so this ends.
fn update_nested(value: &mut Value) -> bool {
    let mut changed = false;
    match value {
        Value::Array(items) => {
            for item in items {
                changed |= update_nested(item);
            }
        }
        Value::Object(map) => {
            if let Some(rule) = map.get_mut("next_requires")
                && *rule == json!({ "kind": "media_ends" })
            {
                *rule = json!({ "kind": "videos_watched" });
                changed = true;
            }
            if let Some(texts) = map.get_mut("texts").and_then(Value::as_object_mut) {
                changed |= update_text_ids(texts);
            }
            for item in map.values_mut() {
                changed |= update_nested(item);
            }
        }
        _ => {}
    }
    changed
}

/// `rule` is now `mode`, and `variable` a condition where it was the name of a
/// true/false variable.
fn update_tracking(tracking: &mut Map<String, Value>) -> bool {
    let mut changed = false;
    if !tracking.contains_key("mode")
        && let Some(rule) = tracking.remove("rule")
    {
        tracking.insert("mode".to_owned(), rule);
        changed = true;
    }
    if let Some(variable) = tracking.get_mut("variable")
        && let Value::String(name) = variable
    {
        *variable = json!({ "compare": { "variable": name, "op": "eq", "value": true } });
        changed = true;
    }
    changed
}

/// Move translations to the present ids. One that is there already stays.
fn update_text_ids(texts: &mut Map<String, Value>) -> bool {
    let moved: Vec<(String, String)> = texts
        .keys()
        .filter_map(|id| match present_text_id(id) {
            Cow::Owned(present) => Some((id.clone(), present)),
            Cow::Borrowed(_) => None,
        })
        .collect();
    for (old, present) in &moved {
        if let Some(text) = texts.remove(old) {
            texts.entry(present.clone()).or_insert(text);
        }
    }
    !moved.is_empty()
}
