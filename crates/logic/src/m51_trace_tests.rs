//! Tests for Step s1: observe-only trigger tracing in `coursecraft-logic`.

use coursecraft_course::Course;

use crate::{
    BlockReason, Input, MAX_TRACE_ENTRIES_PER_INPUT, Player, SkipReason, Trace, TraceOutcome,
    TriggerStatus,
};

fn parse_course(val: serde_json::Value) -> Course {
    Course::from_json(&val.to_string()).expect("valid test course")
}

#[test]
fn m51_s1_false_condition_records_reason_and_values() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-cond",
        "title": "Cond",
        "variables": [
            { "name": "Score", "value": 3 }
        ],
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "btn",
                        "kind": { "type": "button", "label": "Go" },
                        "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "btn" },
                        "condition": {
                            "compare": { "variable": "Score", "op": "ge", "value": 5 }
                        },
                        "action": { "action": "jump_to_slide", "target": { "id": "s2" } }
                    }]
                },
                {
                    "id": "s2",
                    "title": "Slide 2",
                    "duration_ms": 5000,
                    "objects": []
                }
            ]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    trace.clear();

    let effects = player.handle_traced(
        &Input::Click {
            object: "btn".to_owned(),
        },
        &mut trace,
    );
    assert!(effects.is_empty());
    assert_eq!(trace.entries.len(), 1);
    let TraceOutcome::EventProcessed { triggers, .. } = &trace.entries[0].outcome else {
        panic!(
            "expected EventProcessed, got {:?}",
            trace.entries[0].outcome
        );
    };
    assert_eq!(triggers.len(), 1);
    let TriggerStatus::Skipped(SkipReason::ConditionFalse { detail }) = &triggers[0].status else {
        panic!("expected ConditionFalse, got {:?}", triggers[0].status);
    };
    assert!(detail.contains("Score"), "detail: {detail}");
    assert!(detail.contains('5'), "detail: {detail}");
    assert!(detail.contains('3'), "detail: {detail}");
}

#[test]
fn m51_s1_trigger_after_jump_records_never_reached() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-jump",
        "title": "Jump",
        "variables": [
            { "name": "Flag", "value": false }
        ],
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "btn",
                        "kind": { "type": "button", "label": "Go" },
                        "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0 }
                    }],
                    "triggers": [
                        {
                            "when": { "event": "click", "object": "btn" },
                            "action": { "action": "jump_to_slide", "target": { "id": "s2" } }
                        },
                        {
                            "when": { "event": "click", "object": "btn" },
                            "action": { "action": "set_variable", "variable": "Flag", "op": "assign", "value": true }
                        }
                    ]
                },
                {
                    "id": "s2",
                    "title": "Slide 2",
                    "duration_ms": 5000,
                    "objects": []
                }
            ]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    trace.clear();

    let _ = player.handle_traced(
        &Input::Click {
            object: "btn".to_owned(),
        },
        &mut trace,
    );
    let event_entry = trace
        .entries
        .iter()
        .find(|e| matches!(e.outcome, TraceOutcome::EventProcessed { .. }))
        .expect("EventProcessed entry");
    if let TraceOutcome::EventProcessed { triggers, .. } = &event_entry.outcome {
        assert_eq!(triggers.len(), 2);
        assert!(matches!(triggers[0].status, TriggerStatus::Ran { .. }));
        assert_eq!(
            triggers[1].status,
            TriggerStatus::Skipped(SkipReason::NeverReached {
                stopped_by_trigger_index: 0,
                stopped_by_layer: None,
            })
        );
    }
}

#[test]
fn m51_s1_disabled_trigger_recorded() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-disabled-trig",
        "title": "Disabled",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Slide 1",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "btn",
                        "kind": { "type": "button", "label": "Go" },
                        "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0 }
                    }],
                    "triggers": [{
                        "disabled": true,
                        "when": { "event": "click", "object": "btn" },
                        "action": { "action": "jump_to_slide", "target": { "id": "s2" } }
                    }]
                },
                {
                    "id": "s2",
                    "title": "Slide 2",
                    "duration_ms": 5000,
                    "objects": []
                }
            ]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    trace.clear();

    let _ = player.handle_traced(
        &Input::Click {
            object: "btn".to_owned(),
        },
        &mut trace,
    );
    assert_eq!(trace.entries.len(), 1);
    let TraceOutcome::EventProcessed { triggers, .. } = &trace.entries[0].outcome else {
        panic!(
            "expected EventProcessed, got {:?}",
            trace.entries[0].outcome
        );
    };
    assert_eq!(triggers.len(), 1);
    assert_eq!(
        triggers[0].status,
        TriggerStatus::Skipped(SkipReason::Disabled)
    );
}

#[test]
fn m51_s1_click_blocked_by_modal_layer_recorded() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-modal",
        "title": "Modal",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 5000,
                "objects": [{
                    "id": "btn",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                    "timing": { "start_ms": 0 }
                }],
                "layers": [{
                    "id": "modal_layer",
                    "name": "Modal",
                    "duration_ms": 5000,
                    "prevent_base_clicks": true,
                    "objects": []
                }],
                "triggers": [{
                    "when": { "event": "timeline_starts" },
                    "action": { "action": "show_layer", "layer": "modal_layer" }
                }]
            }]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    trace.clear();

    let _ = player.handle_traced(
        &Input::Click {
            object: "btn".to_owned(),
        },
        &mut trace,
    );
    assert_eq!(trace.entries.len(), 1);
    assert_eq!(
        trace.entries[0].outcome,
        TraceOutcome::InputBlocked {
            target: Some("btn".to_owned()),
            reason: BlockReason::ModalLayerBlocked {
                object: "btn".to_owned(),
                blocking_layer: "modal_layer".to_owned(),
            },
        }
    );
}

#[test]
fn m51_s1_hidden_disabled_and_timing_window_recorded() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-blocks",
        "title": "Blocks",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 5000,
                "objects": [
                    {
                        "id": "hidden_btn",
                        "kind": { "type": "button", "label": "Hidden" },
                        "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0 },
                        "initial_state": "hidden"
                    },
                    {
                        "id": "disabled_btn",
                        "kind": { "type": "button", "label": "Disabled" },
                        "frame": { "x": 10.0, "y": 60.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0 },
                        "states": [{ "name": "disabled" }],
                        "initial_state": "disabled"
                    },
                    {
                        "id": "timed_btn",
                        "kind": { "type": "button", "label": "Timed" },
                        "frame": { "x": 10.0, "y": 110.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0, "end_ms": 1000 }
                    }
                ]
            }]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    let _ = player.handle_traced(&Input::Tick { ms: 2000 }, &mut trace);
    trace.clear();

    let _ = player.handle_traced(
        &Input::Click {
            object: "hidden_btn".to_owned(),
        },
        &mut trace,
    );
    let _ = player.handle_traced(
        &Input::Click {
            object: "disabled_btn".to_owned(),
        },
        &mut trace,
    );
    let _ = player.handle_traced(
        &Input::Click {
            object: "timed_btn".to_owned(),
        },
        &mut trace,
    );

    assert_eq!(trace.entries.len(), 3);
    assert_eq!(
        trace.entries[0].outcome,
        TraceOutcome::InputBlocked {
            target: Some("hidden_btn".to_owned()),
            reason: BlockReason::ObjectHidden {
                object: "hidden_btn".to_owned(),
            },
        }
    );
    assert_eq!(
        trace.entries[1].outcome,
        TraceOutcome::InputBlocked {
            target: Some("disabled_btn".to_owned()),
            reason: BlockReason::ObjectDisabled {
                object: "disabled_btn".to_owned(),
            },
        }
    );
    assert_eq!(
        trace.entries[2].outcome,
        TraceOutcome::InputBlocked {
            target: Some("timed_btn".to_owned()),
            reason: BlockReason::TimingWindowPassed {
                object: "timed_btn".to_owned(),
                clock_ms: 2000,
                end_ms: 1000,
            },
        }
    );
}

#[test]
fn m51_s1_trace_cap_bounds_entries_per_input() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-cap",
        "title": "Cap",
        "variables": [
            { "name": "A", "value": 0 },
            { "name": "B", "value": 0 }
        ],
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 5000,
                "objects": [{
                    "id": "btn",
                    "kind": { "type": "button", "label": "Loop" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                    "timing": { "start_ms": 0 }
                }],
                "triggers": [
                    {
                        "when": { "event": "click", "object": "btn" },
                        "action": { "action": "set_variable", "variable": "A", "op": "add", "value": 1 }
                    },
                    {
                        "when": { "event": "variable_changes", "variable": "A" },
                        "action": { "action": "set_variable", "variable": "B", "op": "add", "value": 1 }
                    },
                    {
                        "when": { "event": "variable_changes", "variable": "B" },
                        "action": { "action": "set_variable", "variable": "A", "op": "add", "value": 1 }
                    }
                ]
            }]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    trace.clear();

    let _ = player.handle_traced(
        &Input::Click {
            object: "btn".to_owned(),
        },
        &mut trace,
    );
    assert_eq!(trace.entries.len(), MAX_TRACE_ENTRIES_PER_INPUT);
    assert!(trace.truncated);
}

#[test]
fn m51_s1_tracing_off_and_on_produce_identical_effects() {
    let course = Course::from_json(include_str!("../../../examples/hello-course/course.json"))
        .expect("hello-course is valid");
    let inputs: Vec<Input> = serde_json::from_str(include_str!(
        "../../../examples/hello-course/pass.inputs.json"
    ))
    .expect("pass.inputs.json is valid");

    let mut untraced = Player::new(&course).expect("valid player");
    let mut traced = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();

    for input in &inputs {
        let e1 = untraced.handle(input);
        let e2 = traced.handle_traced(input, &mut trace);
        let j1 = serde_json::to_string(&e1).expect("serialize effects");
        let j2 = serde_json::to_string(&e2).expect("serialize traced effects");
        assert_eq!(j1, j2, "effects differed for input {input:?}");
    }
    assert_eq!(untraced.state(), traced.state());
    assert!(!trace.is_empty());
}

#[test]
fn m51_s1_group_click_with_only_hidden_layer_member_trigger_records_no_triggers() {
    let course = parse_course(serde_json::json!({
        "schema_version": 1,
        "id": "m51-group-notrig",
        "title": "Group NoTriggers",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 5000,
                "objects": [
                    {
                        "id": "card_bg",
                        "group": "card",
                        "kind": { "type": "button", "label": "Card" },
                        "frame": { "x": 10.0, "y": 10.0, "w": 120.0, "h": 60.0 },
                        "timing": { "start_ms": 0 }
                    },
                    {
                        "id": "plain_btn",
                        "kind": { "type": "button", "label": "NoOp" },
                        "frame": { "x": 150.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                        "timing": { "start_ms": 0 }
                    }
                ],
                "groups": [{
                    "id": "card",
                    "name": "Card",
                    "interactive": true
                }],
                "layers": [{
                    "id": "hidden_layer",
                    "name": "Hidden",
                    "duration_ms": 5000,
                    "objects": [],
                    "triggers": [{
                        "when": { "event": "click", "object": "card_bg" },
                        "action": { "action": "hide_layer" }
                    }]
                }]
            }]
        }]
    }));

    let mut player = Player::new(&course).expect("valid player");
    let mut trace = Trace::new();
    let _ = player.handle_traced(&Input::Start, &mut trace);
    trace.clear();

    let _ = player.handle_traced(
        &Input::Click {
            object: "card".to_owned(),
        },
        &mut trace,
    );
    let _ = player.handle_traced(
        &Input::Click {
            object: "plain_btn".to_owned(),
        },
        &mut trace,
    );
    assert_eq!(trace.entries.len(), 2);
    assert_eq!(
        trace.entries[0].outcome,
        TraceOutcome::InputBlocked {
            target: Some("card".to_owned()),
            reason: BlockReason::NoTriggers {
                object: "card".to_owned(),
            },
        }
    );
    assert_eq!(
        trace.entries[1].outcome,
        TraceOutcome::InputBlocked {
            target: Some("plain_btn".to_owned()),
            reason: BlockReason::NoTriggers {
                object: "plain_btn".to_owned(),
            },
        }
    );
}
