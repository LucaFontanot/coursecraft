//! Last safety net: validate the built course and remove what the validator
//! refuses (a trigger, state, path, object, layer or question), reporting each
//! removal, so an unusual project still opens instead of failing whole.

use std::collections::BTreeSet;

use coursecraft_course::{Course, Severity};
use serde_json::Value;

use crate::{ImportReport, NoteKind};

/// Rounds of validate-and-remove before giving up.
const MAX_ROUNDS: usize = 32;

/// Array fields whose elements can be dropped on their own, innermost first wins.
const REMOVABLE_ARRAYS: &[&str] = &[
    "triggers",
    "motion_paths",
    "states",
    "objects",
    "layers",
    "groups",
    "variables",
];
/// Object fields that can be dropped whole.
const REMOVABLE_FIELDS: &[&str] = &[
    "question",
    "draw",
    "transition",
    "entrance",
    "exit",
    "condition",
    "link",
    "random_start",
    "empty_when_zero",
    "next_when",
    "previous_when",
];

/// Parse `course` and validate it, removing refused parts until it is valid.
pub(crate) fn validated(mut course: Value, report: &mut ImportReport) -> Result<Course, String> {
    for _ in 0..MAX_ROUNDS {
        let parsed: Course = serde_json::from_value(course.clone()).map_err(|e| e.to_string())?;
        let errors: Vec<(String, String)> = parsed
            .validate()
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| (i.path, i.message))
            .collect();
        if errors.is_empty() {
            return Ok(parsed);
        }
        let mut targets: BTreeSet<Target> = BTreeSet::new();
        for (path, message) in &errors {
            match removable(path) {
                Some(t) => {
                    if targets.insert(t.clone()) {
                        report.note(
                            slide_of(&course, path),
                            NoteKind::Repaired,
                            describe(&t, message),
                        );
                    }
                }
                None => return Err(format!("{path}: {message}")),
            }
        }
        // Remove from the back so earlier indices stay valid.
        for t in targets.iter().rev() {
            remove(&mut course, t);
        }
    }
    Err("the course did not validate after repairs".to_string())
}

/// One thing to remove: an array element (`parent`, Some(index)) or a field (`parent/field`, None).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Target {
    parent: Vec<String>,
    index: Option<usize>,
}

fn segments(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn removable(path: &str) -> Option<Target> {
    let segs = segments(path);
    // Innermost removable piece wins: a bad condition drops the condition, a bad
    // trigger drops the trigger, and so on outwards.
    for i in (0..segs.len()).rev() {
        let seg = segs.get(i)?;
        if REMOVABLE_FIELDS.contains(&seg.as_str()) {
            return Some(Target {
                parent: segs.get(..=i)?.to_vec(),
                index: None,
            });
        }
        if REMOVABLE_ARRAYS.contains(&seg.as_str())
            && let Some(index) = segs
                .get(i.saturating_add(1))
                .and_then(|s| s.parse::<usize>().ok())
        {
            return Some(Target {
                parent: segs.get(..=i)?.to_vec(),
                index: Some(index),
            });
        }
    }
    None
}

fn pointer(segs: &[String]) -> String {
    let mut p = String::new();
    for s in segs {
        p.push('/');
        p.push_str(&s.replace('~', "~0").replace('/', "~1"));
    }
    p
}

fn remove(course: &mut Value, t: &Target) {
    match t.index {
        Some(i) => {
            if let Some(Value::Array(list)) = course.pointer_mut(&pointer(&t.parent))
                && i < list.len()
            {
                list.remove(i);
            }
        }
        None => {
            let Some((field, parent)) = t.parent.split_last() else {
                return;
            };
            if let Some(Value::Object(map)) = course.pointer_mut(&pointer(parent)) {
                map.remove(field);
            }
        }
    }
}

fn describe(t: &Target, message: &str) -> String {
    let what = match t.parent.last().map(String::as_str) {
        Some("triggers") => "trigger",
        Some("motion_paths") => "motion path",
        Some("states") => "state",
        Some("objects") => "object",
        Some("layers") => "layer",
        Some("groups") => "group",
        Some("variables") => "variable",
        Some("random_start") => "random start",
        Some("empty_when_zero") => "empty when zero",
        Some("next_when") => "Next button condition",
        Some("previous_when") => "Previous button condition",
        Some(other) => other,
        None => "item",
    };
    let short: String = message.chars().take(160).collect();
    format!("{what} removed: {short}")
}

/// The 1-based play-order slide number of a validation path, when it names one.
fn slide_of(course: &Value, path: &str) -> Option<usize> {
    let segs = segments(path);
    let scene: usize = segs
        .get(1)
        .filter(|_| segs.first().map(String::as_str) == Some("scenes"))?
        .parse()
        .ok()?;
    let slide: usize = segs
        .get(3)
        .filter(|_| segs.get(2).map(String::as_str) == Some("slides"))?
        .parse()
        .ok()?;
    let scenes = course.get("scenes")?.as_array()?;
    let before: usize = scenes
        .iter()
        .take(scene)
        .map(|s| {
            s.get("slides")
                .and_then(Value::as_array)
                .map_or(0, Vec::len)
        })
        .fold(0, usize::saturating_add);
    Some(before.saturating_add(slide).saturating_add(1))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Target, removable, validated};
    use crate::{ImportReport, NoteKind};

    #[test]
    fn a_refused_text_link_is_removed_and_its_text_stays() {
        let run =
            |slide: &str| json!({ "text": "Here", "link": { "type": "slide", "slide": slide } });
        let object = |id: &str, slide: &str| {
            json!({
                "id": id,
                "name": id,
                "frame": { "x": 0.0, "y": 0.0, "w": 100.0, "h": 40.0 },
                "kind": { "type": "text", "text": "Here", "runs": [run(slide)] },
            })
        };
        let course = json!({
            "schema_version": coursecraft_course::SCHEMA_VERSION,
            "id": "made-up",
            "title": "Made up",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{ "id": "scene1", "title": "One", "slides": [{
                "id": "slide1",
                "title": "One",
                "objects": [object("a", "gone"), object("b", "slide1")],
            }] }],
        });
        let mut report = ImportReport::default();
        let course = validated(course, &mut report).unwrap();
        let links: Vec<bool> = course.scenes[0].slides[0]
            .objects
            .iter()
            .map(|o| match &o.kind {
                coursecraft_course::ObjectKind::Text { text, runs, .. } => {
                    assert_eq!(text, "Here");
                    runs.iter().any(|r| r.link.is_some())
                }
                other => panic!("not a text: {other:?}"),
            })
            .collect();
        assert_eq!(links, [false, true]);
        assert!(
            matches!(report.notes.as_slice(), [n] if n.kind == NoteKind::Repaired && n.detail.starts_with("link removed")),
            "{:?}",
            report.notes
        );
    }

    #[test]
    fn innermost_removable_piece_is_chosen() {
        let t = removable("/scenes/0/slides/2/triggers/3/condition/compare");
        assert_eq!(
            t,
            Some(Target {
                parent: vec!["scenes", "0", "slides", "2", "triggers", "3", "condition"]
                    .into_iter()
                    .map(String::from)
                    .collect(),
                index: None,
            })
        );
        let t = removable("scenes/0/slides/1/objects/4/kind/src");
        assert_eq!(t.and_then(|t| t.index), Some(4));
        assert_eq!(removable("/title"), None);
    }

    #[test]
    fn invalid_random_start_empty_when_zero_and_button_locks_are_removed_in_place() {
        let course = json!({
            "schema_version": coursecraft_course::SCHEMA_VERSION,
            "id": "made-up",
            "title": "Made up",
            "slide_size": { "w": 1280, "h": 720 },
            "variables": [
                {
                    "name": "Score",
                    "value": 0,
                    "random_start": { "min": 1e20, "max": 2e20 }
                },
                {
                    "name": "Label",
                    "value": "hi",
                    "empty_when_zero": true
                }
            ],
            "scenes": [{ "id": "scene1", "title": "One", "slides": [{
                "id": "slide1",
                "title": "One",
                "player": {
                    "next_when": { "compare": { "variable": "MissingVar", "op": "eq", "value": 1 } },
                    "previous_when": { "compare": { "variable": "MissingVar", "op": "eq", "value": 1 } }
                },
                "objects": []
            }] }],
        });
        let mut report = ImportReport::default();
        let repaired = validated(course, &mut report).expect("repaired course validates");
        assert_eq!(repaired.variables.len(), 2);
        assert_eq!(repaired.variables[0].name, "Score");
        assert!(repaired.variables[0].random_start.is_none());
        assert_eq!(repaired.variables[1].name, "Label");
        assert!(!repaired.variables[1].empty_when_zero);
        let slide = &repaired.scenes[0].slides[0];
        assert!(
            slide
                .player
                .as_ref()
                .is_none_or(|p| p.next_when.is_none() && p.previous_when.is_none())
        );
        assert_eq!(report.notes.len(), 4);
        assert!(report.notes.iter().all(|n| n.kind == NoteKind::Repaired));
    }
}
