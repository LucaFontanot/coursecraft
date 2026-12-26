//! M58: the author's own player buttons in play.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Course, Value};
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player, SkipReason, Trace, TraceOutcome, TriggerStatus};

fn course(steps: Json) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Buttons",
        "player": { "navigation": "locked", "buttons": [
            { "id": "b", "label": "Help", "steps": steps }
        ] },
        "variables": [{ "name": "n", "value": 0 }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            { "id": "s2", "title": "Two", "duration_ms": 5000 },
            { "id": "s3", "title": "Three", "duration_ms": 5000, "player": { "show_bar": false } }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn press(player: &mut Player<'_>) -> Vec<Effect> {
    player.handle(&Input::CustomButton { button: "b".into() })
}

fn add(amount: f64) -> Json {
    json!({ "action": { "action": "set_variable", "variable": "n", "op": "add", "value": amount } })
}

fn slide<'p>(player: &'p Player<'_>) -> &'p str {
    player.current_slide().map_or("", |s| s.id.as_str())
}

#[test]
fn steps_run_in_order_and_read_what_the_ones_before_set() {
    let c = course(json!([
        add(1.0),
        { "action": { "action": "set_variable", "variable": "n", "op": "add", "value": 10.0 },
          "condition": { "compare": { "variable": "n", "op": "eq", "value": 1.0 } } },
        { "action": { "action": "set_variable", "variable": "n", "op": "add", "value": 100.0 },
          "condition": { "compare": { "variable": "n", "op": "eq", "value": 1.0 } } }
    ]));
    let mut p = started(&c);
    press(&mut p);
    assert_eq!(p.variable("n"), Some(&Value::Number(11.0)));
}

#[test]
fn a_jump_is_not_held_by_a_locked_menu_and_ends_the_steps() {
    let c = course(json!([
        { "action": { "action": "jump_to_slide", "target": { "id": "s2" } } },
        add(1.0)
    ]));
    let mut p = started(&c);
    press(&mut p);
    assert_eq!(slide(&p), "s2");
    assert_eq!(p.variable("n"), Some(&Value::Number(0.0)));
}

#[test]
fn under_a_lightbox_the_buttons_do_nothing() {
    let c = course(json!([
        add(1.0),
        { "action": { "action": "lightbox_slide", "slide": "s2" } },
        add(1.0)
    ]));
    let mut p = started(&c);
    press(&mut p);
    assert!(p.lightbox_open());
    assert_eq!(p.variable("n"), Some(&Value::Number(1.0)));
    assert!(!p.custom_buttons_enabled());
    let effects = press(&mut p);
    assert!(effects.iter().any(|e| matches!(e, Effect::Warning { .. })));
    assert_eq!(p.variable("n"), Some(&Value::Number(1.0)));
}

#[test]
fn a_slide_without_the_bar_has_no_buttons() {
    let c = course(json!([
        { "action": { "action": "jump_to_slide", "target": { "id": "s3" } } }
    ]));
    let mut p = started(&c);
    press(&mut p);
    assert_eq!(slide(&p), "s3");
    assert!(p.custom_buttons().is_empty());
    let effects = press(&mut p);
    assert!(effects.iter().any(|e| matches!(e, Effect::Warning { .. })));
}

#[test]
fn the_trace_says_what_became_of_each_step() {
    let c = course(json!([
        { "action": { "action": "set_variable", "variable": "n", "op": "add", "value": 1.0 },
          "condition": { "compare": { "variable": "n", "op": "eq", "value": 7.0 } } },
        { "action": { "action": "jump_to_slide", "target": { "id": "s2" } } },
        add(1.0)
    ]));
    let mut p = started(&c);
    let mut trace = Trace::new();
    let input = Input::CustomButton { button: "b".into() };
    let traced = p.handle_traced(&input, &mut trace);
    let steps = trace
        .entries
        .iter()
        .find_map(|entry| match &entry.outcome {
            TraceOutcome::PlayerButtonSteps { label, steps } => {
                assert_eq!((label.as_str(), entry.slide_id.as_str()), ("Help", "s1"));
                Some(steps)
            }
            _ => None,
        })
        .expect("the press");
    let status: Vec<(usize, &TriggerStatus)> =
        steps.iter().map(|s| (s.trigger_index, &s.status)).collect();
    assert!(
        matches!(
            status.as_slice(),
            [
                (0, TriggerStatus::Skipped(SkipReason::ConditionFalse { .. })),
                (1, TriggerStatus::Ran { .. }),
                (
                    2,
                    TriggerStatus::Skipped(SkipReason::NeverReached {
                        stopped_by_trigger_index: 1,
                        ..
                    })
                )
            ]
        ),
        "{status:?}"
    );
    // Watching changes nothing.
    assert_eq!(traced, press(&mut started(&c)));
}
