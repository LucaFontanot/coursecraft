//! M57: validation of the variable operations, text conditions, events and actions added there.

use serde_json::{Value as Json, json};

use crate::{Course, Severity, rename_variable, variable_use_counts};

/// A slide with a button, a text entry, a slider, a sound, a layer and one trigger.
fn course_with(when: Json, action: Json, condition: Option<Json>) -> Course {
    let mut trigger = json!({ "when": when, "action": action });
    if let Some(condition) = condition {
        trigger["condition"] = condition;
    }
    let frame = json!({ "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 });
    let raw = json!({
        "schema_version": 1,
        "id": "m57",
        "title": "M57",
        "variables": [
            { "name": "n", "value": 5 },
            { "name": "t", "value": "word" },
            { "name": "b", "value": false }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "objects": [
                    { "id": "go", "kind": { "type": "button", "label": "%n:0.00%" }, "frame": frame },
                    { "id": "entry", "kind": { "type": "text_entry", "variable": "t" }, "frame": frame },
                    { "id": "slide-n", "kind": { "type": "slider", "variable": "n", "min": 0, "max": 10 }, "frame": frame },
                    { "id": "sound", "kind": { "type": "audio", "src": "a.mp3" }, "frame": frame }
                ],
                "layers": [{ "id": "l1", "name": "Layer", "duration_ms": 5000 }],
                "triggers": [trigger]
            }]
        }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn click() -> Json {
    json!({ "event": "click", "object": "go" })
}

fn set(variable: &str, op: &str, value: Option<Json>) -> Json {
    let mut action = json!({ "action": "set_variable", "variable": variable, "op": op });
    if let Some(value) = value {
        action["value"] = value;
    }
    action
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| issue.message)
        .collect()
}

fn set_errors(variable: &str, op: &str, value: Option<Json>) -> Vec<String> {
    errors(&course_with(click(), set(variable, op, value), None))
}

#[test]
fn variable_operations_check_their_types_and_values() {
    for (variable, op, value) in [
        ("n", "modulo", Some(json!(3))),
        ("n", "min", Some(json!({ "variable": "n" }))),
        (
            "n",
            "max",
            Some(json!({ "random": { "min": 1, "max": { "variable": "n" } } })),
        ),
        ("n", "round", None),
        ("n", "round", Some(json!(2))),
        ("n", "absolute", None),
        ("t", "append", Some(json!("x"))),
        ("t", "append", Some(json!({ "variable": "b" }))),
    ] {
        let found = set_errors(variable, op, value);
        assert!(found.is_empty(), "{variable} {op}: {found:?}");
    }
    for (variable, op, value, expected) in [
        ("n", "modulo", Some(json!(0)), "divide by zero"),
        ("n", "round", Some(json!(1.5)), "number of decimals"),
        ("n", "round", Some(json!(11)), "number of decimals"),
        ("n", "min", None, "finite number"),
        ("t", "absolute", None, "number variable"),
        ("n", "append", Some(json!("x")), "text variable"),
        ("t", "append", None, "needs a value"),
        (
            "n",
            "assign",
            Some(json!({ "random": { "min": 1, "max": { "variable": "t" } } })),
            "number variables",
        ),
        (
            "n",
            "assign",
            Some(json!({ "random": { "min": { "variable": "gone" }, "max": 3 } })),
            "does not exist",
        ),
    ] {
        let found = set_errors(variable, op, value);
        assert!(
            found.iter().any(|message| message.contains(expected)),
            "{variable} {op}: {found:?}"
        );
    }
}

#[test]
fn text_conditions_only_take_text() {
    let compare = |variable: &str, op: &str| {
        let condition = json!({ "compare": { "variable": variable, "op": op, "value": "w" } });
        errors(&course_with(
            click(),
            set("b", "toggle", None),
            Some(condition),
        ))
    };
    for op in [
        "starts_with",
        "starts_with_ignore_case",
        "ends_with",
        "ends_with_ignore_case",
        "is_empty",
    ] {
        assert!(compare("t", op).is_empty(), "{op}");
        assert!(!compare("n", op).is_empty(), "{op}");
    }
    let no_value = json!({ "compare": { "variable": "t", "op": "is_empty" } });
    let course = course_with(click(), set("b", "toggle", None), Some(no_value));
    assert!(errors(&course).is_empty());
}

#[test]
fn formatted_references_and_random_ends_follow_a_rename() {
    let random = json!({ "random": { "min": 1, "max": { "variable": "n" } } });
    let mut course = course_with(click(), set("n", "assign", Some(random)), None);
    // The slider, the set variable, its random end and the button label.
    assert_eq!(variable_use_counts(&course).get("n"), Some(&4));
    assert_eq!(rename_variable(&mut course, "n", "count"), 4);
    course.variables[0].name = "count".into();
    assert!(errors(&course).is_empty());
    let json = serde_json::to_string(&course).expect("json");
    assert!(json.contains("%count:0.00%"), "{json}");
    assert!(!json.contains("\"variable\":\"n\""), "{json}");
}
