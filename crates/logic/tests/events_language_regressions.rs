//! Regression tests for language-switch media state, looping trimmed media
//! cues/times, shared per-input event budgets, `object_visited` gating, and
//! `auto_advance` on slides that seek to end on entry.

use coursecraft_course::{Course, Value};
use coursecraft_logic::{Effect, Input, MediaOp, MediaPlaybackState, Player};
use serde_json::{Value as Json, json};

fn make_course(v: Json) -> Course {
    let course: Course = serde_json::from_value(v).expect("valid test course JSON");
    course.for_play().into_owned()
}

/// Switching language while a translated clip is paused by the learner
/// (`PausedByPlayer`) or by a paused timeline (`PausedByTimeline`) keeps it
/// stopped instead of re-entering a paused state or playing it.
#[test]
fn language_switch_keeps_player_and_timeline_paused_translated_media_stopped() {
    let make = |lang: &str, src: &str| {
        make_course(json!({
            "schema_version": 1,
            "id": "lang-media",
            "title": "Lang Media",
            "language": lang,
            "scenes": [{
                "id": "sc",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "S1",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "aud",
                        "kind": { "type": "audio", "src": src, "autoplay": true },
                        "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "aud" },
                        "action": { "action": "pause_timeline" }
                    }]
                }]
            }]
        }))
    };
    let en = make("en", "en.mp3");
    let fr = make("fr", "fr.mp3");

    // Learner paused (`PausedByPlayer`).
    let mut p = Player::new(&en).expect("player");
    p.handle(&Input::Start);
    assert_eq!(p.media_state("aud"), Some(MediaPlaybackState::Playing));
    p.handle(&Input::PlayerPause);
    assert_eq!(
        p.media_state("aud"),
        Some(MediaPlaybackState::PausedByPlayer)
    );
    let effects = p.change_language(&fr).expect("change language");
    assert_eq!(
        p.media_state("aud"),
        None,
        "learner-paused translated clip must stay stopped; effects: {effects:?}"
    );

    // Timeline paused (`PausedByTimeline`).
    let mut p2 = Player::new(&en).expect("player");
    p2.handle(&Input::Start);
    p2.handle(&Input::Click {
        object: "aud".into(),
    });
    assert_eq!(
        p2.media_state("aud"),
        Some(MediaPlaybackState::PausedByTimeline)
    );
    let effects2 = p2.change_language(&fr).expect("change language");
    assert!(!effects2.iter().any(|e| matches!(
        e,
        Effect::Media {
            object,
            op: MediaOp::Play
        } if object == "aud"
    )));
    assert_eq!(p2.media_state("aud"), None);
}

/// Trimmed looping audio and video clips re-arm `media_reaches` and video cues
/// on every round, including when a natural end raced a pause.
#[test]
fn looping_trimmed_media_fires_media_reaches_and_video_cues_every_round() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "loop-media-reaches",
        "title": "Loop Media Reaches",
        "variables": [
            { "name": "audio_hits", "value": 0 },
            { "name": "video_hits", "value": 0 }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "S1",
                "objects": [
                    {
                        "id": "aud",
                        "kind": {
                            "type": "audio",
                            "src": "a.mp3",
                            "autoplay": true,
                            "loop": true,
                            "trim": { "start_ms": 1000, "end_ms": 2000 }
                        },
                        "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
                    },
                    {
                        "id": "vid",
                        "kind": {
                            "type": "video",
                            "src": "v.mp4",
                            "autoplay": true,
                            "loop": true,
                            "trim": { "start_ms": 1000, "end_ms": 2000 },
                            "cues": [{ "id": "c1", "at_ms": 1100.0, "name": "C1" }]
                        },
                        "frame": { "x": 50, "y": 0, "w": 80, "h": 60 }
                    }
                ],
                "triggers": [
                    {
                        "when": { "event": "media_reaches", "object": "aud", "ms": 1100 },
                        "action": { "action": "set_variable", "variable": "audio_hits", "op": "add", "value": 1 }
                    },
                    {
                        "when": { "event": "cue_reached", "object": "vid", "cue": "c1" },
                        "action": { "action": "set_variable", "variable": "video_hits", "op": "add", "value": 1 }
                    }
                ]
            }]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);

    // Round 1 on trimmed looping audio and video.
    p.handle(&Input::MediaTime {
        object: "aud".into(),
        at_ms: 1200.0,
        duration_ms: Some(3000),
        since_ms: None,
    });
    p.handle(&Input::MediaTime {
        object: "vid".into(),
        at_ms: 1200.0,
        duration_ms: Some(3000),
        since_ms: None,
    });
    assert_eq!(p.variable("audio_hits"), Some(&Value::Number(1.0)));
    assert_eq!(p.variable("video_hits"), Some(&Value::Number(1.0)));

    // Reach trim end -> loops back to 1000 ms.
    let loop_eff = p.handle(&Input::MediaTime {
        object: "aud".into(),
        at_ms: 2000.0,
        duration_ms: Some(3000),
        since_ms: None,
    });
    assert!(loop_eff.iter().any(|e| matches!(
        e,
        Effect::MediaSeek { object, ms: 1000 } if object == "aud"
    )));
    p.handle(&Input::MediaTime {
        object: "vid".into(),
        at_ms: 2000.0,
        duration_ms: Some(3000),
        since_ms: None,
    });

    // Round 2 crosses 1100 ms again -> both fire a second time.
    p.handle(&Input::MediaTime {
        object: "aud".into(),
        at_ms: 1200.0,
        duration_ms: Some(3000),
        since_ms: None,
    });
    p.handle(&Input::MediaTime {
        object: "vid".into(),
        at_ms: 1200.0,
        duration_ms: Some(3000),
        since_ms: None,
    });
    assert_eq!(p.variable("audio_hits"), Some(&Value::Number(2.0)));
    assert_eq!(p.variable("video_hits"), Some(&Value::Number(2.0)));

    // Sibling: a looping clip whose MediaEnded raced a pause still re-arms cues on resume.
    p.handle(&Input::PlayerPause);
    p.handle(&Input::MediaEnded {
        object: "aud".into(),
        duration_ms: Some(3000),
        since_ms: None,
    });
    p.handle(&Input::PlayerResume);
    p.handle(&Input::MediaTime {
        object: "aud".into(),
        at_ms: 1200.0,
        duration_ms: Some(3000),
        since_ms: None,
    });
    assert_eq!(p.variable("audio_hits"), Some(&Value::Number(3.0)));
}

/// A single input shares one 1024-event budget across its main queue and
/// follow-up rounds, while chains under 1024 events run completely unchanged.
#[test]
fn single_input_shares_event_budget_across_main_and_follow_ups() {
    let make = |follow_limit: u32| {
        make_course(json!({
            "schema_version": 1,
            "id": "shared-budget",
            "title": "Shared Budget",
            "variables": [
                { "name": "n", "value": 0 },
                { "name": "m", "value": 0 }
            ],
            "scenes": [{
                "id": "sc",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "S1",
                    "objects": [{
                        "id": "go",
                        "kind": { "type": "button", "label": "Go" },
                        "frame": { "x": 10, "y": 10, "w": 80, "h": 40 }
                    }],
                    "layers": [
                        { "id": "l1", "name": "L1", "objects": [] },
                        { "id": "l2", "name": "L2", "objects": [] }
                    ],
                    "triggers": [
                        {
                            "when": { "event": "click", "object": "go" },
                            "action": { "action": "set_variable", "variable": "n", "op": "add", "value": 1 }
                        },
                        {
                            "when": { "event": "variable_changes", "variable": "n" },
                            "condition": { "compare": { "variable": "n", "op": "lt", "value": 700 } },
                            "action": { "action": "set_variable", "variable": "n", "op": "add", "value": 1 }
                        },
                        {
                            "when": { "event": "variable_changes", "variable": "n" },
                            "condition": { "compare": { "variable": "n", "op": "eq", "value": 700 } },
                            "action": { "action": "show_layer", "layer": "l1" }
                        },
                        {
                            "when": { "event": "layer_shown", "layer": "l1" },
                            "condition": { "compare": { "variable": "m", "op": "lt", "value": follow_limit } },
                            "action": { "action": "set_variable", "variable": "m", "op": "add", "value": 1 }
                        },
                        {
                            "when": { "event": "layer_shown", "layer": "l1" },
                            "condition": { "compare": { "variable": "m", "op": "lt", "value": follow_limit } },
                            "action": { "action": "show_layer", "layer": "l2" }
                        },
                        {
                            "when": { "event": "layer_shown", "layer": "l2" },
                            "condition": { "compare": { "variable": "m", "op": "lt", "value": follow_limit } },
                            "action": { "action": "set_variable", "variable": "m", "op": "add", "value": 1 }
                        },
                        {
                            "when": { "event": "layer_shown", "layer": "l2" },
                            "condition": { "compare": { "variable": "m", "op": "lt", "value": follow_limit } },
                            "action": { "action": "show_layer", "layer": "l1" }
                        }
                    ]
                }]
            }]
        }))
    };

    // Over 1024 combined events: stops at 1024 with a single warning.
    let over = make(450);
    let mut p = Player::new(&over).expect("player");
    p.handle(&Input::Start);
    let effects = p.handle(&Input::Click {
        object: "go".into(),
    });
    let total_steps = match (p.variable("n"), p.variable("m")) {
        (Some(Value::Number(n)), Some(Value::Number(m))) => *n + *m,
        _ => 0.0,
    };
    let warnings = effects
        .iter()
        .filter(|e| matches!(e, Effect::Warning { message } if message.contains("1024")))
        .count();
    assert_eq!(warnings, 1);
    assert!(total_steps <= 1024.0);

    // Under 1024 combined events: completes fully without warning.
    let under = make(50);
    let mut p2 = Player::new(&under).expect("player");
    p2.handle(&Input::Start);
    let effects2 = p2.handle(&Input::Click {
        object: "go".into(),
    });
    assert!(!effects2.iter().any(|e| matches!(e, Effect::Warning { .. })));
    assert_eq!(p2.variable("n"), Some(&Value::Number(700.0)));
    assert_eq!(p2.variable("m"), Some(&Value::Number(50.0)));
}

/// Rejected or unchanged `SetInputValue`, non-marker `MarkerToggled`, disabled
/// clicks, restart-modal-blocked clicks, and clicks on locked question objects
/// must not mark objects as `object_visited`.
#[test]
fn object_visited_ignores_rejected_inputs_non_markers_and_locked_or_disabled_clicks() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "visited-gating",
        "title": "Visited Gating",
        "variables": [
            { "name": "txt_v", "value": "same" },
            { "name": "rad_v", "value": "a" }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "s1",
                    "title": "S1",
                    "objects": [
                        {
                            "id": "box1",
                            "kind": { "type": "text_entry", "variable": "txt_v" },
                            "frame": { "x": 10, "y": 10, "w": 120, "h": 40 }
                        },
                        {
                            "id": "rad1",
                            "kind": {
                                "type": "radio_group",
                                "variable": "rad_v",
                                "options": [{ "value": "a", "label": "A" }, { "value": "b", "label": "B" }]
                            },
                            "frame": { "x": 10, "y": 60, "w": 120, "h": 60 }
                        },
                        {
                            "id": "rect1",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                            "frame": { "x": 150, "y": 10, "w": 80, "h": 40 }
                        },
                        {
                            "id": "dis1",
                            "kind": { "type": "button", "label": "Disabled" },
                            "frame": { "x": 150, "y": 60, "w": 80, "h": 40 },
                            "initial_state": "disabled",
                            "states": [{ "name": "disabled" }]
                        },
                        {
                            "id": "rst",
                            "kind": { "type": "button", "label": "Restart" },
                            "frame": { "x": 250, "y": 10, "w": 80, "h": 40 }
                        }
                    ],
                    "triggers": [
                        {
                            "when": { "event": "click", "object": "rst" },
                            "action": { "action": "restart_course", "confirm": true }
                        },
                        {
                            "when": { "event": "timeline_ends" },
                            "condition": {
                                "all": [
                                    { "object_visited": { "object": "box1", "is": true } },
                                    { "object_visited": { "object": "rad1", "is": true } },
                                    { "object_visited": { "object": "rect1", "is": true } },
                                    { "object_visited": { "object": "dis1", "is": true } }
                                ]
                            },
                            "action": { "action": "stop_all_media" }
                        }
                    ]
                },
                {
                    "id": "q1",
                    "title": "Q1",
                    "player": { "show_submit": true },
                    "objects": [
                        {
                            "id": "opt_a",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                            "frame": { "x": 10, "y": 10, "w": 60, "h": 40 },
                            "states": [{ "name": "selected" }]
                        },
                        {
                            "id": "opt_b",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                            "frame": { "x": 80, "y": 10, "w": 60, "h": 40 },
                            "states": [{ "name": "selected" }]
                        }
                    ],
                    "triggers": [{
                        "when": { "event": "timeline_ends" },
                        "condition": { "object_visited": { "object": "opt_b", "is": true } },
                        "action": { "action": "stop_all_media" }
                    }],
                    "question": {
                        "kind": "freeform",
                        "prompt": "Pick opt_a",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "correct_when": { "object_state": { "object": "opt_a", "state": "selected", "is": true } }
                    }
                }
            ]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);

    // Wrong value type for text_entry.
    let e1 = p.handle(&Input::SetInputValue {
        object: "box1".into(),
        value: Value::Number(42.0),
    });
    assert!(e1.iter().any(|e| matches!(e, Effect::Warning { .. })));

    // Unchanged value for text_entry.
    p.handle(&Input::SetInputValue {
        object: "box1".into(),
        value: Value::Text("same".into()),
    });

    // Invalid option for radio_group.
    let e_rad = p.handle(&Input::SetInputValue {
        object: "rad1".into(),
        value: Value::Text("missing".into()),
    });
    assert!(e_rad.iter().any(|e| matches!(e, Effect::Warning { .. })));

    // MarkerToggled on a non-marker rectangle.
    let e2 = p.handle(&Input::MarkerToggled {
        object: "rect1".into(),
    });
    assert!(e2.iter().any(|e| matches!(e, Effect::Warning { .. })));

    // Click on disabled object.
    p.handle(&Input::Click {
        object: "dis1".into(),
    });

    // Click blocked by restart confirmation modal.
    p.handle(&Input::Click {
        object: "rst".into(),
    });
    p.handle(&Input::Click {
        object: "rect1".into(),
    });
    p.handle(&Input::AnswerRestart { restart: false });

    assert!(!p.object_visited("box1"));
    assert!(!p.object_visited("rad1"));
    assert!(!p.object_visited("rect1"));
    assert!(!p.object_visited("dis1"));

    // Valid new value marks box1 visited.
    p.handle(&Input::SetInputValue {
        object: "box1".into(),
        value: Value::Text("changed".into()),
    });
    assert!(p.object_visited("box1"));

    // Click on locked freeform option does not mark it visited.
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "opt_a".into(),
    });
    p.handle(&Input::Submit);
    assert!(p.question_locked());
    p.handle(&Input::Click {
        object: "opt_b".into(),
    });
    assert!(!p.object_visited("opt_b"));
}

/// A fresh slide with `auto_advance` whose `timeline_starts` runs
/// `seek_timeline { end: true }` advances, while a revisited already-ended
/// slide (`revisit: resume`) still waits for Next.
#[test]
fn auto_advance_with_seek_timeline_end_on_entry_still_advances() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "auto-adv-seek",
        "title": "Auto Advance Seek",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "s1",
                    "title": "S1",
                    "duration_ms": 3000,
                    "revisit": "resume",
                    "player": { "auto_advance": true },
                    "objects": [],
                    "triggers": [{
                        "when": { "event": "timeline_starts" },
                        "action": { "action": "seek_timeline", "ms": 0, "end": true }
                    }]
                },
                {
                    "id": "s2",
                    "title": "S2",
                    "duration_ms": 3000,
                    "objects": []
                }
            ]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("s2"));

    // Going back to already-ended s1 waits for the learner instead of auto-advancing.
    p.handle(&Input::Previous);
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("s1"));
}
