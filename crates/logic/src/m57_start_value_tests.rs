//! M57: a random start value and empty text when zero.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::{Course, Value};
use serde_json::json;

use crate::{Input, Player};

fn course() -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "m57",
            "title": "Start values",
            "variables": [
                { "name": "dice", "value": 0, "random_start": { "min": 6, "max": 1 } },
                { "name": "far", "value": 0, "random_start": { "min": 1, "max": 1_000_000 } },
                { "name": "score", "value": 0, "empty_when_zero": true },
                { "name": "plain", "value": 0 }
            ],
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
                "id": "s1", "title": "One", "duration_ms": 5000,
                "objects": [{ "id": "go", "kind": { "type": "button", "label": "Go" },
                              "frame": { "x": 0.0, "y": 0.0, "w": 10.0, "h": 10.0 } }],
                "triggers": [
                    { "when": { "event": "click", "object": "go" },
                      "action": { "action": "set_variable", "variable": "far", "op": "assign", "value": -1 } },
                    { "when": { "event": "click", "object": "go" },
                      "action": { "action": "restart_course" } }
                ]
            }] }]
        })
        .to_string(),
    )
    .expect("course")
}

fn number(player: &Player<'_>, name: &str) -> f64 {
    match player.variable(name) {
        Some(Value::Number(n)) => *n,
        _ => f64::NAN,
    }
}

#[test]
fn a_random_start_stays_in_range_and_follows_the_seed() {
    let c = course();
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..60 {
        let p = Player::with_draw_seed(&c, seed).expect("player");
        let dice = number(&p, "dice");
        assert!((1.0..=6.0).contains(&dice) && dice.fract() == 0.0, "{dice}");
        #[allow(clippy::cast_possible_truncation)]
        seen.insert(dice as i64);
        let again = Player::with_draw_seed(&c, seed).expect("player");
        assert_eq!(dice, number(&again, "dice"));
    }
    assert!(seen.len() > 1, "{seen:?}");
}

#[test]
fn a_restart_starts_on_the_same_number() {
    let c = course();
    let mut p = Player::with_draw_seed(&c, 7).expect("player");
    let first = number(&p, "far");
    p.handle(&Input::Start);
    p.handle(&Input::Click {
        object: "go".into(),
    });
    assert_eq!(number(&p, "far"), first);
}

#[test]
fn zero_shows_as_empty_text_only_where_asked() {
    let c = course();
    let mut p = Player::new(&c).expect("player");
    assert_eq!(
        p.display_text("[%score%] [%score:000%] [%plain%]"),
        "[] [] [0]"
    );
    p.st.variables.insert("score".into(), Value::Number(2.0));
    assert_eq!(p.display_text("[%score%] [%score:000%]"), "[2] [002]");
}

#[test]
fn a_random_start_survives_a_resume() {
    let c = course();
    let p = Player::with_draw_seed(&c, 11).expect("player");
    let far = number(&p, "far");
    let saved = crate::encode_suspend(&c, p.state());
    let state = crate::decode_suspend(&c, &saved).expect("state");
    assert_eq!(state.variables.get("far"), Some(&Value::Number(far)));
}
