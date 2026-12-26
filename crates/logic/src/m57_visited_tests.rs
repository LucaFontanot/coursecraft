//! M57: the "has been visited" condition.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::{Course, Value};
use serde_json::{Value as Json, json};

use crate::{Input, Player};

/// Two buttons, a slider and an interactive group; `n` counts what `when` fires while
/// `object` has been visited. "reset" (a right click on `a`) resets the object states.
fn course(object: &str, is: bool, when: Json, revisit: &str) -> Course {
    let frame = json!({ "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 });
    let button = |id: &str, group: Option<&str>| {
        let mut b = json!({ "id": id, "kind": { "type": "button", "label": id }, "frame": frame });
        if let Some(group) = group {
            b["group"] = json!(group);
        }
        b
    };
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "m57",
            "title": "Visited",
            "variables": [{ "name": "n", "value": 0 }, { "name": "level", "value": 0 }],
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [
                {
                    "id": "s1", "title": "One", "duration_ms": 5000, "revisit": revisit,
                    "objects": [
                        button("a", None),
                        button("b", None),
                        button("m1", Some("g")),
                        button("m2", Some("g")),
                        { "id": "dial", "kind": { "type": "slider", "variable": "level", "min": 0, "max": 10 }, "frame": frame }
                    ],
                    "groups": [{ "id": "g", "name": "Group", "interactive": true }],
                    "triggers": [
                        {
                            "when": when,
                            "condition": { "object_visited": { "object": object, "is": is } },
                            "action": { "action": "set_variable", "variable": "n", "op": "add", "value": 1 }
                        },
                        {
                            "when": { "event": "right_click", "object": "a" },
                            "action": { "action": "reset_object_states" }
                        }
                    ]
                },
                { "id": "s2", "title": "Two", "duration_ms": 5000 }
            ] }]
        })
        .to_string(),
    )
    .expect("course")
}

fn on_b() -> Json {
    json!({ "event": "click", "object": "b" })
}

fn click(p: &mut Player<'_>, object: &str) {
    p.handle(&Input::Click {
        object: object.into(),
    });
}

fn n(p: &Player<'_>) -> f64 {
    match p.variable("n") {
        Some(Value::Number(n)) => *n,
        _ => f64::NAN,
    }
}

fn started(c: &Course) -> Player<'_> {
    let mut p = Player::new(c).expect("player");
    p.handle(&Input::Start);
    p
}

#[test]
fn a_clicked_object_has_been_visited_without_a_visited_state() {
    let c = course("a", true, on_b(), "resume");
    let mut p = started(&c);
    click(&mut p, "b");
    assert_eq!(n(&p), 0.0);
    click(&mut p, "a");
    click(&mut p, "b");
    assert_eq!(n(&p), 1.0);
}

#[test]
fn a_first_click_still_finds_the_object_not_visited() {
    let c = course("b", false, on_b(), "resume");
    let mut p = started(&c);
    click(&mut p, "b");
    click(&mut p, "b");
    assert_eq!(n(&p), 1.0);
}

#[test]
fn a_group_and_an_input_count_as_visited_when_used() {
    let c = course("g", true, on_b(), "resume");
    let mut p = started(&c);
    click(&mut p, "m2");
    assert!(p.object_visited("g"));

    let c = course("dial", true, on_b(), "resume");
    let mut p = started(&c);
    p.handle(&Input::SetInputValue {
        object: "dial".into(),
        value: Value::Number(3.0),
    });
    assert!(p.object_visited("dial"));
}

#[test]
fn only_what_a_condition_asks_about_is_remembered() {
    let c = course("a", true, on_b(), "resume");
    let mut p = started(&c);
    click(&mut p, "b");
    assert!(p.state().visited_objects.is_empty());
}

#[test]
fn a_reset_and_a_revisit_that_resets_forget_it() {
    let c = course("a", true, on_b(), "resume");
    let mut p = started(&c);
    click(&mut p, "a");
    p.handle(&Input::RightClick { object: "a".into() });
    assert!(!p.object_visited("a"));

    for (revisit, kept) in [("resume", true), ("reset", false)] {
        let c = course("a", true, on_b(), revisit);
        let mut p = started(&c);
        click(&mut p, "a");
        p.handle(&Input::Jump { slide: "s2".into() });
        p.handle(&Input::Jump { slide: "s1".into() });
        assert_eq!(p.object_visited("a"), kept, "{revisit}");
    }
}

#[test]
fn suspend_data_keeps_it_and_does_not_grow_without_it() {
    let c = course("a", true, on_b(), "resume");
    let mut p = started(&c);
    let before = crate::encode_suspend(&c, p.state());
    click(&mut p, "b");
    // The unmet condition changes nothing, so nothing is added.
    assert_eq!(crate::encode_suspend(&c, p.state()), before);
    click(&mut p, "a");
    let saved = crate::encode_suspend(&c, p.state());
    assert_ne!(saved, before);
    let state = crate::decode_suspend(&c, &saved).expect("state");
    assert_eq!(state.visited_objects, p.state().visited_objects);
    let cut: String = saved.chars().take(saved.len() - 2).collect();
    assert!(crate::decode_suspend(&c, &cut).is_err());
}

#[test]
fn suspend_data_keeps_the_reports_and_the_visited_objects_apart() {
    let c = course("a", true, on_b(), "resume");
    let mut p = started(&c);
    click(&mut p, "a");
    let mut state = p.state().clone();
    for settled in [true, false] {
        state.tracking_reports.settled = settled;
        state.tracking_reports.variable = true;
        let saved = crate::encode_suspend(&c, &state);
        let read = crate::decode_suspend(&c, &saved).expect("state");
        assert_eq!(read.visited_objects, state.visited_objects);
        assert_eq!(read.tracking_reports, state.tracking_reports);
    }
}
