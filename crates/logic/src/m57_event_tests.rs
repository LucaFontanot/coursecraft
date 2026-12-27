//! M57: focus, leaving a slide, layers shown and hidden, media that starts, pauses
//! or reaches a time, right click and a slider let go.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Course, Value};
use serde_json::{Value as Json, json};

use crate::{Effect, Input, MediaOp, Player};

/// Two slides. The first has a button, a slider, a sound, a video and two layers. Each
/// `(when, amount)` adds a trigger that adds `amount` to `n`; `extra` triggers follow.
pub(crate) fn course(counted: &[(Json, i32)], extra: &[Json]) -> Course {
    let mut triggers: Vec<Json> = counted
        .iter()
        .map(|(when, amount)| json!({ "when": when, "action": add(*amount) }))
        .collect();
    triggers.extend_from_slice(extra);
    let frame = json!({ "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 });
    let raw = json!({
        "schema_version": 1,
        "id": "m57",
        "title": "Events",
        "variables": [{ "name": "n", "value": 0 }, { "name": "level", "value": 0 }],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "s1",
                    "title": "One",
                    "duration_ms": 5000,
                    "objects": [
                        { "id": "go", "kind": { "type": "button", "label": "Go" }, "frame": frame },
                        { "id": "dial", "kind": { "type": "slider", "variable": "level", "min": 0, "max": 10 }, "frame": frame },
                        { "id": "sound", "kind": { "type": "audio", "src": "a.mp3" }, "frame": frame },
                        { "id": "film", "kind": { "type": "video", "src": "a.mp4" }, "frame": frame }
                    ],
                    "layers": [
                        { "id": "l1", "name": "L1", "duration_ms": 5000 },
                        { "id": "l2", "name": "L2", "duration_ms": 5000 }
                    ],
                    "triggers": triggers
                },
                { "id": "s2", "title": "Two", "duration_ms": 5000 }
            ]
        }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn add(amount: i32) -> Json {
    json!({ "action": "set_variable", "variable": "n", "op": "add", "value": amount })
}

fn on_click(action: Json) -> Json {
    json!({ "when": { "event": "click", "object": "go" }, "action": action })
}

pub(crate) fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

pub(crate) fn n(player: &Player<'_>) -> f64 {
    match player.variable("n") {
        Some(Value::Number(n)) => *n,
        other => panic!("n is {other:?}"),
    }
}

fn click(player: &mut Player<'_>) -> Vec<Effect> {
    player.handle(&Input::Click {
        object: "go".into(),
    })
}

fn focus(player: &mut Player<'_>, object: Option<&str>) {
    player.handle(&Input::FocusChanged {
        object: object.map(str::to_owned),
    });
}

#[test]
fn focus_moves_fire_lost_then_gained_once() {
    let c = course(
        &[
            (json!({ "event": "focus_gained", "object": "go" }), 1),
            (json!({ "event": "focus_lost", "object": "go" }), 10),
        ],
        &[],
    );
    let mut p = started(&c);
    focus(&mut p, Some("go"));
    assert_eq!(n(&p), 1.0);
    focus(&mut p, Some("go"));
    assert_eq!(n(&p), 1.0, "the focus did not move");
    focus(&mut p, Some("dial"));
    assert_eq!(n(&p), 11.0);
    focus(&mut p, None);
    assert_eq!(n(&p), 11.0, "no trigger listens to the slider");
}

#[test]
fn leaving_a_slide_fires_before_the_next_slide_starts() {
    let c = course(&[(json!({ "event": "slide_left" }), 1)], &[]);
    let mut p = started(&c);
    let effects = p.handle(&Input::Jump { slide: "s2".into() });
    assert_eq!(n(&p), 1.0);
    let changed = effects
        .iter()
        .position(|e| matches!(e, Effect::VariableChanged { variable, .. } if variable == "n"))
        .expect("the variable changed");
    let entered = effects
        .iter()
        .position(|e| matches!(e, Effect::SlideEntered { .. }))
        .expect("the next slide");
    assert!(changed < entered);
    p.handle(&Input::Jump { slide: "s1".into() });
    assert_eq!(n(&p), 1.0, "the second slide has no such trigger");
}

#[test]
fn a_slide_left_trigger_cannot_send_the_learner_elsewhere() {
    let c = course(
        &[],
        &[
            json!({ "when": { "event": "slide_left" }, "action": { "action": "jump_to_slide", "target": { "id": "s1" } } }),
            json!({ "when": { "event": "slide_left" }, "action": { "action": "exit_course" } }),
        ],
    );
    let mut p = started(&c);
    let effects = p.handle(&Input::Jump { slide: "s2".into() });
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("s2"));
    assert!(!effects.contains(&Effect::Exit));
}

#[test]
fn layers_fire_when_they_open_and_close() {
    let c = course(
        &[
            (json!({ "event": "layer_shown", "layer": "l1" }), 1),
            (json!({ "event": "layer_hidden", "layer": "l1" }), 10),
        ],
        &[
            on_click(json!({ "action": "show_layer", "layer": "l1" })),
            json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "hide_layer", "layer": "l1" } }),
        ],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(n(&p), 1.0);
    click(&mut p);
    assert_eq!(n(&p), 1.0, "it was already open");
    p.handle(&Input::RightClick {
        object: "go".into(),
    });
    assert_eq!(n(&p), 11.0);
}

#[test]
fn a_layer_hears_that_it_was_hidden() {
    let mut c = course(
        &[],
        &[
            on_click(json!({ "action": "show_layer", "layer": "l1" })),
            json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "hide_layer", "layer": "l1" } }),
        ],
    );
    c.scenes[0].slides[0].layers[0].triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "layer_hidden", "layer": "l1" }, "action": add(1)
        }))
        .unwrap(),
    );
    let mut p = started(&c);
    click(&mut p);
    p.handle(&Input::RightClick {
        object: "go".into(),
    });
    assert_eq!(n(&p), 1.0);
}

#[test]
fn layers_that_keep_opening_each_other_are_cut_off() {
    let c = course(
        &[],
        &[
            on_click(json!({ "action": "show_layer", "layer": "l1" })),
            json!({ "when": { "event": "layer_shown", "layer": "l1" }, "action": { "action": "hide_layer", "layer": "l1" } }),
            json!({ "when": { "event": "layer_hidden", "layer": "l1" }, "action": { "action": "show_layer", "layer": "l1" } }),
        ],
    );
    let mut p = started(&c);
    let effects = click(&mut p);
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, Effect::Warning { message } if message.contains("trigger loop?"))),
        "{:?}",
        effects.last()
    );
}

#[test]
fn media_starts_and_pauses() {
    let c = course(
        &[
            (json!({ "event": "media_starts", "object": "sound" }), 1),
            (json!({ "event": "media_pauses", "object": "sound" }), 10),
        ],
        &[on_click(
            json!({ "action": "toggle_media", "object": "sound" }),
        )],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(n(&p), 1.0);
    click(&mut p);
    assert_eq!(n(&p), 11.0);
    click(&mut p);
    assert_eq!(n(&p), 12.0, "going on after a pause is a start");
}

#[test]
fn media_reaches_a_time_once_per_play_for_sound_and_video() {
    for object in ["sound", "film"] {
        let c = course(
            &[(
                json!({ "event": "media_reaches", "object": object, "ms": 1500 }),
                1,
            )],
            &[on_click(
                json!({ "action": "play_media", "object": object }),
            )],
        );
        let mut p = started(&c);
        click(&mut p);
        let mut at = |ms: f64| {
            let effects = p.handle(&Input::MediaTime {
                object: object.into(),
                at_ms: ms,
                since_ms: None,
                duration_ms: None,
            });
            assert!(
                !effects
                    .iter()
                    .any(|e| matches!(e, Effect::CueReached { .. })),
                "a time is not a cue"
            );
            n(&p)
        };
        assert_eq!(at(1000.0), 0.0, "{object}");
        assert_eq!(at(1600.0), 1.0, "{object}");
        assert_eq!(at(1700.0), 1.0, "{object}");
        assert_eq!(at(200.0), 1.0, "{object}: a seek back arms it again");
        assert_eq!(at(1500.0), 2.0, "{object}");
    }
}

#[test]
fn a_right_click_needs_a_clickable_object() {
    let c = course(
        &[(json!({ "event": "right_click", "object": "go" }), 1)],
        &[on_click(
            json!({ "action": "change_state", "object": "go", "state": "hidden" }),
        )],
    );
    let mut p = started(&c);
    let right = Input::RightClick {
        object: "go".into(),
    };
    p.handle(&right);
    assert_eq!(n(&p), 1.0);
    assert!(p.listens_for_right_click("go"));
    assert!(!p.listens_for_right_click("dial"));
    click(&mut p);
    p.handle(&right);
    assert_eq!(n(&p), 1.0, "a hidden object takes no right click");
}

#[test]
fn a_slider_let_go_fires_after_its_value() {
    let c = course(
        &[(json!({ "event": "slider_released", "object": "dial" }), 1)],
        &[],
    );
    let mut p = started(&c);
    p.handle(&Input::SetInputValue {
        object: "dial".into(),
        value: Value::Number(4.0),
    });
    assert_eq!(n(&p), 0.0);
    p.handle(&Input::InputReleased {
        object: "dial".into(),
    });
    assert_eq!(n(&p), 1.0);
    p.handle(&Input::InputReleased {
        object: "go".into(),
    });
    assert_eq!(n(&p), 1.0, "a button is not a slider");
}

#[test]
fn a_looping_sound_starts_once_but_reaches_its_time_every_round() {
    let mut c = course(
        &[
            (json!({ "event": "media_starts", "object": "sound" }), 1),
            (
                json!({ "event": "media_reaches", "object": "sound", "ms": 100 }),
                10,
            ),
        ],
        &[on_click(
            json!({ "action": "play_media", "object": "sound" }),
        )],
    );
    for object in &mut c.scenes[0].slides[0].objects {
        if let coursecraft_course::ObjectKind::Audio { loop_playback, .. } = &mut object.kind {
            *loop_playback = true;
        }
    }
    let mut p = started(&c);
    click(&mut p);
    let time = |ms: f64| Input::MediaTime {
        object: "sound".into(),
        at_ms: ms,
        since_ms: None,
        duration_ms: None,
    };
    p.handle(&time(150.0));
    let again = p.handle(&Input::MediaEnded {
        object: "sound".into(),
        since_ms: None,
        duration_ms: None,
    });
    assert!(again.contains(&Effect::Media {
        object: "sound".into(),
        op: MediaOp::Play
    }));
    p.handle(&time(150.0));
    assert_eq!(n(&p), 21.0);
}
