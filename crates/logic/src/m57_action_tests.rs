//! M57: seek a timeline, stop all media, set the focus, reset object states.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::json;

use crate::m57_event_tests::{course, n, started};
use crate::{Effect, Input, MediaOp, Player};

fn click(player: &mut Player<'_>) -> Vec<Effect> {
    player.handle(&Input::Click {
        object: "go".into(),
    })
}

fn on_click(action: serde_json::Value) -> serde_json::Value {
    json!({ "when": { "event": "click", "object": "go" }, "action": action })
}

#[test]
fn a_seek_fires_what_it_crosses_and_arms_it_again_going_back() {
    let c = course(
        &[(json!({ "event": "timeline_reaches", "ms": 2000 }), 1)],
        &[
            on_click(json!({ "action": "seek_timeline", "ms": 3000 })),
            json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "seek_timeline", "ms": 500 } }),
        ],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(p.state().base.ms, 3000);
    assert_eq!(n(&p), 1.0);
    p.handle(&Input::RightClick {
        object: "go".into(),
    });
    assert_eq!(p.state().base.ms, 500);
    assert_eq!(n(&p), 1.0);
    p.handle(&Input::Tick { ms: 1500 });
    assert_eq!(n(&p), 2.0);
}

#[test]
fn a_seek_past_the_end_stops_at_the_end() {
    let c = course(
        &[(json!({ "event": "timeline_ends" }), 1)],
        &[on_click(json!({ "action": "seek_timeline", "ms": 90_000 }))],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(p.state().base.ms, 5000);
    assert_eq!(n(&p), 1.0);
}

#[test]
fn a_seek_moves_the_layer_it_names() {
    let c = course(
        &[],
        &[
            on_click(json!({ "action": "show_layer", "layer": "l1" })),
            on_click(
                json!({ "action": "seek_timeline", "ms": 700, "timeline": { "layer": "l1" } }),
            ),
        ],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(p.state().layer_clocks.get("l1").map(|c| c.ms), Some(700));
    assert_eq!(p.state().base.ms, 0);
}

#[test]
fn seeks_that_trigger_each_other_are_cut_off() {
    let c = course(
        &[],
        &[
            json!({ "when": { "event": "timeline_reaches", "ms": 1000 }, "action": { "action": "seek_timeline", "ms": 500 } }),
            json!({ "when": { "event": "timeline_reaches", "ms": 1000 }, "action": { "action": "seek_timeline", "ms": 1500 } }),
        ],
    );
    let mut p = started(&c);
    let effects = p.handle(&Input::Tick { ms: 1000 });
    assert!(
        effects.iter().any(
            |e| matches!(e, Effect::Warning { message } if message.contains("timeline seeks"))
        )
    );
    // The next input starts afresh.
    let effects = p.handle(&Input::Tick { ms: 10 });
    assert!(!effects.iter().any(|e| matches!(e, Effect::Warning { .. })));
}

#[test]
fn stop_all_media_stops_what_plays_and_what_is_paused() {
    let c = course(
        &[],
        &[
            on_click(json!({ "action": "play_media", "object": "sound" })),
            on_click(json!({ "action": "play_media", "object": "film" })),
            on_click(json!({ "action": "pause_media", "object": "film" })),
            json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "stop_all_media" } }),
        ],
    );
    let mut p = started(&c);
    click(&mut p);
    let effects = p.handle(&Input::RightClick {
        object: "go".into(),
    });
    for object in ["sound", "film"] {
        assert!(
            effects.contains(&Effect::Media {
                object: object.into(),
                op: MediaOp::Stop
            }),
            "{object}"
        );
    }
    assert!(p.state().media_playback.is_empty());
}

#[test]
fn every_focus_request_has_its_own_count() {
    let c = course(
        &[],
        &[on_click(json!({ "action": "set_focus", "object": "dial" }))],
    );
    let mut p = started(&c);
    assert_eq!(p.focus_request(), None);
    let effects = click(&mut p);
    assert!(effects.contains(&Effect::FocusRequested {
        object: "dial".into()
    }));
    assert_eq!(p.focus_request(), Some((1, "dial")));
    click(&mut p);
    assert_eq!(p.focus_request(), Some((2, "dial")));
}

#[test]
fn object_states_go_back_to_their_start() {
    let c = course(
        &[(
            json!({ "event": "state_changes", "object": "dial", "to": "normal" }),
            1,
        )],
        &[
            on_click(json!({ "action": "change_state", "object": "dial", "state": "hidden" })),
            json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "reset_object_states" } }),
        ],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(p.object_state("dial"), Some("hidden"));
    p.handle(&Input::RightClick {
        object: "go".into(),
    });
    assert_eq!(p.object_state("dial"), Some("normal"));
    assert_eq!(n(&p), 1.0);
}
