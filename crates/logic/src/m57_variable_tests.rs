//! M57: variable operations, text comparisons, random ends from variables and number formats.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Course, Value};
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player};

/// One slide with a button `go`, the given variables, and one trigger per action on its click.
fn course(variables: Json, actions: &[Json]) -> Course {
    course_when(variables, actions, None)
}

fn course_when(variables: Json, actions: &[Json], condition: Option<Json>) -> Course {
    let triggers: Vec<Json> = actions
        .iter()
        .map(|action| {
            let mut trigger = json!({
                "when": { "event": "click", "object": "go" },
                "action": action,
            });
            if let Some(condition) = &condition {
                trigger["condition"] = condition.clone();
            }
            trigger
        })
        .collect();
    let raw = json!({
        "schema_version": 1,
        "id": "m57",
        "title": "Variables",
        "variables": variables,
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "objects": [{
                    "id": "go",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
                }],
                "triggers": triggers
            }]
        }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn click(p: &mut Player<'_>) -> Vec<Effect> {
    p.handle(&Input::Click {
        object: "go".into(),
    })
}

fn warnings(effects: &[Effect]) -> usize {
    effects
        .iter()
        .filter(|effect| matches!(effect, Effect::Warning { .. }))
        .count()
}

/// `v` after one click that runs `op` with `value` on it, and the warnings it gave.
fn after(start: Json, op: &str, value: Option<Json>) -> (Value, usize) {
    let mut action = json!({ "action": "set_variable", "variable": "v", "op": op });
    if let Some(value) = value {
        action["value"] = value;
    }
    let c = course(
        json!([
            { "name": "v", "value": start },
            { "name": "zero", "value": 0 },
            { "name": "three", "value": 3 }
        ]),
        &[action],
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    let effects = click(&mut p);
    (p.value("v").expect("v"), warnings(&effects))
}

#[test]
fn number_operations() {
    for (start, op, value, expected) in [
        (json!(7), "modulo", Some(json!(3)), 1.0),
        (json!(-7), "modulo", Some(json!(3)), 2.0),
        (
            json!(7),
            "modulo",
            Some(json!({ "variable": "three" })),
            1.0,
        ),
        (json!(7), "min", Some(json!(3)), 3.0),
        (json!(2), "min", Some(json!(3)), 2.0),
        (json!(7), "max", Some(json!(3)), 7.0),
        (json!(2), "max", Some(json!({ "variable": "three" })), 3.0),
        (json!(2.5), "round", None, 3.0),
        (json!(-2.5), "round", None, -3.0),
        (json!(2.345), "round", Some(json!(1)), 2.3),
        (json!(-4), "absolute", None, 4.0),
    ] {
        let (value, warned) = after(start.clone(), op, value);
        assert_eq!(value, Value::Number(expected), "{start} {op}");
        assert_eq!(warned, 0, "{start} {op}");
    }
}

#[test]
fn modulo_by_zero_warns_once_and_changes_nothing() {
    let (value, warned) = after(json!(7), "modulo", Some(json!({ "variable": "zero" })));
    assert_eq!(value, Value::Number(7.0));
    assert_eq!(warned, 1);
}

#[test]
fn append_adds_the_displayed_value() {
    for (value, expected) in [
        (json!("!"), "Hi!"),
        (json!(3), "Hi3"),
        (json!({ "variable": "three" }), "Hi3"),
        (json!({ "variable": "v" }), "HiHi"),
    ] {
        let (result, warned) = after(json!("Hi"), "append", Some(value));
        assert_eq!(result, Value::Text(expected.into()));
        assert_eq!(warned, 0);
    }
}

#[test]
fn append_stops_at_the_length_limit() {
    let c = course(
        json!([{ "name": "v", "value": "x" }]),
        &[json!({
            "action": "set_variable", "variable": "v", "op": "append",
            "value": { "variable": "v" }
        })],
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    let mut warned = 0;
    for _ in 0..40 {
        warned += warnings(&click(&mut p));
    }
    let Some(Value::Text(text)) = p.value("v") else {
        panic!("v is text");
    };
    assert_eq!(text.len(), coursecraft_course::MAX_APPENDED_TEXT_BYTES);
    assert_eq!(
        warned,
        40 - 16,
        "doubling reaches the limit after 16 clicks"
    );
}

#[test]
fn a_random_range_reads_its_ends_from_variables() {
    let c = course(
        json!([
            { "name": "v", "value": 0 },
            { "name": "low", "value": 4 },
            { "name": "high", "value": 6 }
        ]),
        &[json!({
            "action": "set_variable", "variable": "v", "op": "assign",
            "value": { "random": { "min": { "variable": "low" }, "max": { "variable": "high" } } }
        })],
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..100 {
        assert_eq!(warnings(&click(&mut p)), 0);
        if let Some(Value::Number(n)) = p.value("v") {
            seen.insert(n as i64);
        }
    }
    assert_eq!(seen.into_iter().collect::<Vec<_>>(), [4, 5, 6]);
}

#[test]
fn text_comparisons() {
    for (text, op, value, expected) in [
        ("Hello", "starts_with", Some("He"), true),
        ("Hello", "starts_with", Some("he"), false),
        ("Hello", "starts_with_ignore_case", Some("he"), true),
        ("Hello", "ends_with", Some("lo"), true),
        ("Hello", "ends_with", Some("LO"), false),
        ("Hello", "ends_with_ignore_case", Some("LO"), true),
        ("", "is_empty", None, true),
        ("Hello", "is_empty", None, false),
        (" ", "is_empty", None, false),
    ] {
        let mut compare = json!({ "variable": "v", "op": op });
        if let Some(value) = value {
            compare["value"] = json!(value);
        }
        for negated in [false, true] {
            let mut condition = json!({ "compare": compare });
            if negated {
                condition = json!({ "not": condition });
            }
            let c = course_when(
                json!([{ "name": "v", "value": text }, { "name": "hit", "value": false }]),
                &[json!({
                    "action": "set_variable", "variable": "hit", "op": "assign", "value": true
                })],
                Some(condition),
            );
            let mut p = Player::new(&c).expect("player");
            p.handle(&Input::Start);
            click(&mut p);
            assert_eq!(
                p.value("hit"),
                Some(Value::Bool(expected != negated)),
                "{text:?} {op} negated {negated}"
            );
        }
    }
}

#[test]
fn text_references_take_a_number_format() {
    let c = course(
        json!([
            { "name": "n", "value": 1234.5 },
            { "name": "ms", "value": 75000 },
            { "name": "t", "value": "word" }
        ]),
        &[],
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    for (text, expected) in [
        ("%n%", "1234.5"),
        ("%n:0.00%", "1234.50"),
        ("%n:,%", "1,234.5"),
        ("%ms:mm:ss%", "01:15"),
        ("%Course.SlideNumber:000%", "001"),
        // Unknown formats, and formats on text, show the plain value.
        ("%n:abc%", "1234.5"),
        ("%n:%", "1234.5"),
        ("%t:0.00%", "word"),
        // Not references at all.
        ("%nope:0.00%", "%nope:0.00%"),
        ("50% off: 10%", "50% off: 10%"),
    ] {
        assert_eq!(p.display_text(text), expected, "{text}");
    }
}
