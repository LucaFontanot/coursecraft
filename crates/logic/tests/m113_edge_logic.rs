//! Final, retried and resumed answers, and how typed answers compare.

#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::useless_format
)]

use coursecraft_course::{Course, Severity, Value};
use coursecraft_logic::{Effect, Input, Player, decode_suspend_report, encode_suspend};
use serde_json::json;

fn load(val: serde_json::Value) -> Course {
    let c: Course = serde_json::from_value(val).expect("parse course");
    let errs: Vec<_> = c
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "course invalid: {errs:?}");
    c
}

#[test]
fn logic_01_freeform_locked_blocks_layer_selected_states() {
    // A Freeform question with a Correct layer that contains a toggle button/shape
    // having a "selected" state. Once the Freeform question is locked, clicking the
    // object on the Correct LAYER should still toggle its "selected" state (it is a
    // layer control, not a base-slide freeform option!).
    let c = load(json!({
        "schema_version": 1,
        "id": "ff-layer",
        "title": "FF Layer",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [
                    {
                        "id": "opt_a",
                        "name": "Option A",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 120, "h": 50 },
                        "states": [{ "name": "selected", "fill": "#2266cc" }]
                    },
                    {
                        "id": "submit_btn",
                        "name": "Submit",
                        "kind": { "type": "button", "label": "Submit", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }
                ],
                "layers": [{
                    "id": "l_correct",
                    "name": "Correct",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "layer_toggle",
                        "name": "Layer Toggle",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                        "frame": { "x": 400, "y": 200, "w": 160, "h": 50 },
                        "states": [{ "name": "selected", "fill": "#00aa00" }]
                    }],
                    "triggers": []
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "submit_btn" },
                    "action": { "action": "submit_question" }
                }],
                "question": {
                    "kind": "freeform",
                    "prompt": "Pick A",
                    "choices": [],
                    "points": 10,
                    "attempts": 1,
                    "correct_when": { "object_state": { "object": "opt_a", "state": "selected", "is": true } },
                    "correct_layer": "l_correct"
                }
            }]
        }]
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Click {
        object: "opt_a".into(),
    });
    assert_eq!(p.object_state("opt_a"), Some("selected"));
    p.handle(&Input::Click {
        object: "submit_btn".into(),
    });
    assert!(p.question_locked());
    assert!(p.state().visible_layers.contains(&"l_correct".to_owned()));

    // Now click the layer's own toggle object on l_correct!
    p.handle(&Input::Click {
        object: "layer_toggle".into(),
    });
    let layer_state = p.object_state("layer_toggle");
    println!("FREEFORM_LAYER_TOGGLE_STATE_AFTER_CLICK: {layer_state:?}");
    assert_eq!(
        layer_state,
        Some("selected"),
        "freeform_locked() blocked a 'selected' toggle on a visible layer!"
    );
}

#[test]
fn logic_02_keyboard_objects_on_locked_freeform_and_visited_triggers() {
    let c = load(json!({
        "schema_version": 1,
        "id": "kb-ff",
        "title": "KB FF",
        "variables": [{ "name": "clicks", "value": 0 }],
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "objects": [
                        {
                            "id": "opt_a",
                            "name": "Option A",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 80, "y": 160, "w": 120, "h": 50 },
                            "states": [{ "name": "selected", "fill": "#2266cc" }]
                        },
                        {
                            "id": "opt_b",
                            "name": "Option B",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 220, "y": 160, "w": 120, "h": 50 },
                            "states": [{ "name": "selected", "fill": "#2266cc" }]
                        },
                        {
                            "id": "vis_with_trigger",
                            "name": "Visited Triggered",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 360, "y": 160, "w": 120, "h": 50 },
                            "states": [{ "name": "visited", "fill": "#888888" }]
                        },
                        {
                            "id": "submit_btn",
                            "name": "Submit",
                            "kind": { "type": "button", "label": "Submit", "fill": "#2f6feb" },
                            "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                        }
                    ],
                    "triggers": [
                        {
                            "when": { "event": "click", "object": "submit_btn" },
                            "action": { "action": "submit_question" }
                        },
                        {
                            "when": { "event": "click", "object": "vis_with_trigger" },
                            "action": { "action": "set_variable", "variable": "clicks", "op": "add", "value": 1 }
                        }
                    ],
                    "question": {
                        "kind": "freeform",
                        "prompt": "Pick A",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "correct_when": { "object_state": { "object": "opt_a", "state": "selected", "is": true } }
                    }
                },
                {
                    "id": "s2",
                    "title": "Results",
                    "objects": [{
                        "id": "rev_btn",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "rev_btn" },
                        "action": { "action": "review_quiz" }
                    }]
                }
            ]
        }]
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);

    // Clicking visited object twice: both clicks must still run its click trigger.
    p.handle(&Input::Click {
        object: "vis_with_trigger".into(),
    });
    assert_eq!(p.object_state("vis_with_trigger"), Some("visited"));
    assert_eq!(p.variable("clicks"), Some(&Value::Number(1.0)));
    p.handle(&Input::Click {
        object: "vis_with_trigger".into(),
    });
    assert_eq!(p.variable("clicks"), Some(&Value::Number(2.0)));

    // Select opt_a and submit to lock.
    p.handle(&Input::Click {
        object: "opt_a".into(),
    });
    p.handle(&Input::Click {
        object: "submit_btn".into(),
    });
    assert!(p.question_locked());
    let kb_locked = p.keyboard_objects();
    println!("KB_OBJECTS_LOCKED_FREEFORM: {kb_locked:?}");

    // Go to s2 and enter review.
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "rev_btn".into(),
    });
    assert!(p.is_reviewing());
    let kb_review = p.keyboard_objects();
    println!("KB_OBJECTS_REVIEW_FREEFORM: {kb_review:?}");
    assert!(
        !kb_locked.contains(&"opt_a".to_owned()) && !kb_locked.contains(&"opt_b".to_owned()),
        "locked Freeform options with no click trigger remain keyboard stops: {kb_locked:?}"
    );
}

#[test]
fn logic_03_retry_and_try_again_edge_cases() {
    // Part A: DragDrop item with custom initial_state dropped outside / bumped / return_if_wrong
    let c_drag = load(json!({
        "schema_version": 1,
        "id": "drag-start",
        "title": "Drag Start",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [
                    {
                        "id": "d1",
                        "name": "Item 1",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                        "initial_state": "idle_custom",
                        "states": [
                            { "name": "idle_custom", "fill": "#abcdef" },
                            { "name": "drop_correct", "fill": "#00aa00" },
                            { "name": "drop_incorrect", "fill": "#aa0000" }
                        ]
                    },
                    {
                        "id": "t1",
                        "name": "Target 1",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                        "frame": { "x": 500, "y": 160, "w": 120, "h": 60 }
                    },
                    {
                        "id": "t2",
                        "name": "Target 2",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                        "frame": { "x": 500, "y": 260, "w": 120, "h": 60 }
                    }
                ],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "drag_drop",
                    "prompt": "Drag",
                    "choices": [],
                    "points": 10,
                    "attempts": 2,
                    "drag_items": [{ "item": "d1", "target": "t1" }],
                    "drop_targets": ["t1", "t2"]
                }
            }]
        }]
    }));
    let mut p = Player::new(&c_drag).expect("player");
    p.handle(&Input::Start);
    assert_eq!(p.object_state("d1"), Some("idle_custom"));
    // Drop on t1 -> drop_correct
    p.handle(&Input::DragDropped {
        item: "d1".into(),
        target: Some("t1".into()),
        x: 500.0,
        y: 160.0,
    });
    assert_eq!(p.object_state("d1"), Some("drop_correct"));
    // Drop outside every target -> should return to initial_state ("idle_custom"), NOT "normal"!
    p.handle(&Input::DragDropped {
        item: "d1".into(),
        target: None,
        x: 10.0,
        y: 10.0,
    });
    let after_return = p.object_state("d1");
    println!("DRAG_DROP_OUTSIDE_STATE: {after_return:?} (expected Some(\"idle_custom\"))");

    // Part B: Freeform option starting in initial_state "selected" (not in correct_when) deselected before Try Again
    let c_ff = load(json!({
        "schema_version": 1,
        "id": "ff-init-sel",
        "title": "FF Init Sel",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [
                    {
                        "id": "opt_right",
                        "name": "Right",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                        "states": [{ "name": "selected", "fill": "#00aa00" }]
                    },
                    {
                        "id": "opt_preselected",
                        "name": "Preselected",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 220, "y": 160, "w": 100, "h": 50 },
                        "initial_state": "selected",
                        "states": [{ "name": "selected", "fill": "#0000aa" }]
                    }
                ],
                "layers": [{
                    "id": "l_try",
                    "name": "Try Again",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "close_try",
                        "name": "Close",
                        "kind": { "type": "button", "label": "Try Again", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "close_try" },
                        "action": { "action": "hide_layer" }
                    }]
                }],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "freeform",
                    "prompt": "Pick Right",
                    "choices": [],
                    "points": 10,
                    "attempts": 2,
                    "try_again_layer": "l_try",
                    "correct_when": { "object_state": { "object": "opt_right", "state": "selected", "is": true } }
                }
            }]
        }]
    }));
    let mut p2 = Player::new(&c_ff).expect("player");
    p2.handle(&Input::Start);
    assert_eq!(p2.object_state("opt_preselected"), Some("selected"));
    // Deselect opt_preselected (now "normal")
    p2.handle(&Input::Click {
        object: "opt_preselected".into(),
    });
    assert_eq!(p2.object_state("opt_preselected"), Some("normal"));
    // Submit wrong -> shows Try Again -> click Try Again
    p2.handle(&Input::Submit);
    p2.handle(&Input::Click {
        object: "close_try".into(),
    });
    let after_try = p2.object_state("opt_preselected");
    println!("FF_PRESELECTED_AFTER_TRY_AGAIN: {after_try:?} (expected Some(\"selected\"))");

    // Part C: Freeform correct_when naming a MEMBER of an interactive group
    let c_grp = load(json!({
        "schema_version": 1,
        "id": "ff-grp-member",
        "title": "FF Grp Member",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [{
                    "id": "m1",
                    "name": "Member 1",
                    "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                    "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                    "group": "g1",
                    "states": [
                        { "name": "selected", "fill": "#00aa00" },
                        { "name": "custom_picked", "fill": "#aaaa00" }
                    ]
                }],
                "groups": [{
                    "id": "g1",
                    "name": "Group 1",
                    "interactive": true,
                    "initial_state": "normal"
                }],
                "layers": [{
                    "id": "l_try",
                    "name": "Try Again",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "close_try",
                        "name": "Close",
                        "kind": { "type": "button", "label": "Try Again", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "close_try" },
                        "action": { "action": "hide_layer" }
                    }]
                }],
                "triggers": [
                    { "when": { "event": "submit" }, "action": { "action": "submit_question" } },
                    { "when": { "event": "click", "object": "m1" }, "action": { "action": "change_state", "object": "g1", "state": "custom_picked" } }
                ],
                "question": {
                    "kind": "freeform",
                    "prompt": "Pick G1",
                    "choices": [],
                    "points": 10,
                    "attempts": 2,
                    "try_again_layer": "l_try",
                    "correct_when": { "object_state": { "object": "m1", "state": "selected", "is": true } }
                }
            }]
        }]
    }));
    let mut p3 = Player::new(&c_grp).expect("player");
    p3.handle(&Input::Start);
    p3.handle(&Input::Click {
        object: "m1".into(),
    });
    assert_eq!(p3.object_state("g1"), Some("custom_picked"));
    p3.handle(&Input::Submit);
    let fx = p3.handle(&Input::Click {
        object: "close_try".into(),
    });
    println!(
        "FF_GRP_MEMBER_AFTER_TRY_AGAIN: g1={:?}, raw_states={:?}, fx={fx:?}",
        p3.object_state("g1"),
        p3.state().object_states.get("s1")
    );

    // Part D: revisit: reset drag_drop visited normally before Review wipes drop_correct!
    let c_rev = load(json!({
        "schema_version": 1,
        "id": "drag-revisit",
        "title": "Drag Revisit",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "revisit": "reset",
                    "objects": [
                        {
                            "id": "d1",
                            "name": "Item 1",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                            "states": [
                                { "name": "drop_correct", "fill": "#00aa00" },
                                { "name": "drop_incorrect", "fill": "#aa0000" }
                            ]
                        },
                        {
                            "id": "t1",
                            "name": "Target 1",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                            "frame": { "x": 500, "y": 160, "w": 120, "h": 60 }
                        }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop",
                        "prompt": "Drag",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "drop_states_on_submit": true,
                        "drag_items": [{ "item": "d1", "target": "t1" }],
                        "drop_targets": ["t1"]
                    }
                },
                {
                    "id": "s2",
                    "title": "Results",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "rev" },
                        "action": { "action": "review_quiz" }
                    }]
                }
            ]
        }]
    }));
    let mut p4 = Player::new(&c_rev).expect("player");
    p4.handle(&Input::Start);
    p4.handle(&Input::DragDropped {
        item: "d1".into(),
        target: Some("t1".into()),
        x: 500.0,
        y: 160.0,
    });
    p4.handle(&Input::Submit);
    assert_eq!(p4.object_state("d1"), Some("drop_correct"));
    // Go to Results, go back to Q1 normally (revisit: reset!), go to Results again, then Review!
    p4.handle(&Input::Next);
    p4.handle(&Input::Previous);
    p4.handle(&Input::Next);
    p4.handle(&Input::Click {
        object: "rev".into(),
    });
    let state_in_review = p4.object_state("d1");
    println!(
        "DRAG_DROP_REVISIT_BEFORE_REVIEW_STATE: {state_in_review:?} (expected Some(\"drop_correct\"))"
    );

    assert!(
        after_return == Some("idle_custom")
            && after_try == Some("selected")
            && p3.object_state("g1") == Some("normal")
            && state_in_review == Some("drop_correct"),
        "One or more start-state / revisit-reset bugs hit (see stdout above)"
    );
}

#[test]
fn logic_04_accents_and_answers_equal_edge_cases() {
    let make = |accepted: &str, case_sensitive: bool| {
        load(json!({
            "schema_version": 1,
            "id": "acc",
            "title": "Acc",
            "scenes": [{
                "id": "sc1",
                "title": "S1",
                "slides": [{
                    "id": "s1",
                    "title": "Q1",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "Type",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "accepted": [accepted],
                        "case_sensitive": case_sensitive
                    }
                }]
            }]
        }))
    };
    let grade = |accepted: &str, entry: &str, cs: bool| -> bool {
        let c = make(accepted, cs);
        let mut p = Player::new(&c).expect("player");
        p.handle(&Input::Start);
        p.handle(&Input::TextEntered {
            text: entry.to_owned(),
        });
        let fx = p.handle(&Input::Submit);
        fx.iter()
            .any(|e| matches!(e, Effect::QuestionAnswered { correct: true, .. }))
    };

    // 1. Canonical combining order (Vietnamese ệ = e + dot-below(220) + circumflex(230)):
    //    Typing circumflex(230) before dot-below(220) is canonically equivalent in Unicode (NFD)!
    let viet_nfc_vs_swapped_nfd = grade("Vi\u{1ec7}t", "Vie\u{0302}\u{0323}t", true);
    println!("VIET_NFC_VS_SWAPPED_NFD: {viet_nfc_vs_swapped_nfd}");

    // 2. Latin with two non-interacting marks (acute=230, dot-below=220):
    //    ạ́ (U+00E1 + U+0323) vs ạ́ (U+1EA1 + U+0301) — both are canonically identical!
    let two_marks = grade("\u{00e1}\u{0323}", "\u{1ea1}\u{0301}", true);
    println!("TWO_MARKS_CANONICAL_EQUIV: {two_marks}");

    // 3. Capital Sharp S (U+1E9E 'ẞ') vs "SS" in case-insensitive mode:
    let strasse_cap_sharp_s = grade("STRA\u{1e9e}E", "STRASSE", false);
    println!("STRASSE_VS_CAPITAL_SHARP_S: {strasse_cap_sharp_s}");

    // 4. Mixed case: "Große Straße" vs "GROSSE straße"
    let mixed_sharp_s = grade("Gro\u{00df}e Stra\u{00df}e", "GROSSE stra\u{00df}e", false);
    println!("MIXED_SHARP_S: {mixed_sharp_s}");

    // 5. Greek final sigma vs sharp s in same answer? No, Greek "ΟΔΟΣ" vs "οδός" (different accent),
    //    "ΟΔΟΣ" vs "οδος" (final sigma):
    let greek_sigma = grade(
        "\u{039f}\u{0394}\u{039f}\u{03a3}",
        "\u{03bf}\u{03b4}\u{03bf}\u{03c2}",
        false,
    );
    println!("GREEK_FINAL_SIGMA: {greek_sigma}");

    // 6. Hebrew two nikud marks in different order (patah=17, dagesh=21):
    let hebrew_marks = grade("\u{05d1}\u{05b7}\u{05bc}", "\u{05d1}\u{05bc}\u{05b7}", true);
    println!("HEBREW_CANONICAL_ORDER: {hebrew_marks}");

    // 7. Arabic shadda(33) + fatha(30) vs fatha(30) + shadda(33):
    let arabic_marks = grade("\u{0628}\u{064e}\u{0651}", "\u{0628}\u{0651}\u{064e}", true);
    println!("ARABIC_CANONICAL_ORDER: {arabic_marks}");

    assert!(
        viet_nfc_vs_swapped_nfd && two_marks && strasse_cap_sharp_s && hebrew_marks && arabic_marks,
        "accents/case canonical equivalence failures (see stdout above)"
    );
}

#[test]
fn logic_05_suspend_word_bank_reuse_and_v0220_compat() {
    // 1. Changing word_bank_reuse (false -> true) should invalidate saved answer,
    //    because a word bank that forbids reuse vs allows reuse has different grading/answering rules!
    let make_wb = |reuse: bool, text: &str| {
        load(json!({
            "schema_version": 1,
            "id": "wb-sus",
            "title": "WB",
            "scenes": [{
                "id": "sc1",
                "title": "S1",
                "slides": [{
                    "id": "s1",
                    "title": "Q1",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "word_bank",
                        "prompt": "Fill",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "word_bank_text": text,
                        "word_bank_distractors": ["ran"],
                        "word_bank_reuse": reuse
                    }
                }]
            }]
        }))
    };
    let c1 = make_wb(false, "The {cat} met the {dog}.");
    let mut p1 = Player::new(&c1).expect("p1");
    p1.handle(&Input::Start);
    p1.handle(&Input::WordBankPlaced {
        blank: 0,
        word: Some(0),
    });
    p1.handle(&Input::WordBankPlaced {
        blank: 1,
        word: Some(1),
    });
    p1.handle(&Input::Submit);
    assert!(p1.question_locked());
    let data = encode_suspend(&c1, p1.state());

    // Build 2 toggles word_bank_reuse: false -> true
    let c2 = make_wb(true, "The {cat} met the {dog}.");
    let (st2, report) = decode_suspend_report(&c2, &data).expect("decode");
    let dropped2 = report.as_ref().map_or(0, |r| r.answers_dropped);
    println!(
        "WB_REUSE_TOGGLED: answers_dropped={dropped2}, kept_answer={:?}",
        st2.answers.get("s1")
    );

    // Build 3 changes sentence meaning without changing blank words
    let c3 = make_wb(false, "The {cat} did NOT meet the {dog}.");
    let (st3, report3) = decode_suspend_report(&c3, &data).expect("decode3");
    let dropped3 = report3.as_ref().map_or(0, |r| r.answers_dropped);
    println!(
        "WB_SENTENCE_CHANGED_SAME_BLANKS: answers_dropped={dropped3}, kept_answer={:?}",
        st3.answers.get("s1")
    );

    // 2. Also check Freeform revisit:reset after suspend/resume + review_quiz
    let c_ff = load(json!({
        "schema_version": 1,
        "id": "ff-sus-rev",
        "title": "FF Sus Rev",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "revisit": "reset",
                    "objects": [{
                        "id": "opt_a",
                        "name": "A",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                        "states": [{ "name": "selected", "fill": "#00aa00" }]
                    }],
                    "layers": [{
                        "id": "l_a",
                        "name": "Picked A",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    }],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "freeform",
                        "prompt": "Pick A",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "correct_when": { "object_state": { "object": "opt_a", "state": "selected", "is": true } },
                        "object_feedback": [{ "object": "opt_a", "layer": "l_a" }]
                    }
                },
                {
                    "id": "s2",
                    "title": "Results",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "rev" },
                        "action": { "action": "review_quiz" }
                    }]
                }
            ]
        }]
    }));
    let mut pf = Player::new(&c_ff).expect("pf");
    pf.handle(&Input::Start);
    pf.handle(&Input::Click {
        object: "opt_a".into(),
    });
    pf.handle(&Input::Submit);
    pf.handle(&Input::Next);
    let ff_data = encode_suspend(&c_ff, pf.state());
    let (st_resumed, _) = decode_suspend_report(&c_ff, &ff_data).expect("decode ff");
    let mut pf2 = Player::resume(&c_ff, st_resumed).expect("resume ff");
    pf2.handle(&Input::Start);
    pf2.handle(&Input::Click {
        object: "rev".into(),
    });
    let opt_a_after_resume_review = pf2.object_state("opt_a");
    println!("FF_RESET_AFTER_RESUME_REVIEW: opt_a={opt_a_after_resume_review:?}");

    assert!(
        dropped2 == 0
            && !st2.answers.contains_key("s1")
            && opt_a_after_resume_review == Some("selected"),
        "suspend word_bank_reuse or resumed freeform review failed (see stdout above)"
    );
}

#[test]
fn logic_06_retry_quiz_with_question_bank_and_v0220_suspend_key() {
    // Bank with 2 slides (both Freeform), draw count = 1.
    // Attempt 1 draws slide A, learner selects opt_a, submits wrong.
    // retry_quiz redraws slide B (or slide A). If retry #1 draws slide B, does slide A get reset?
    // When retry #2 redraws slide A, is opt_a still "selected" or reset to "normal"?
    let c = load(json!({
        "schema_version": 1,
        "id": "bank-retry",
        "title": "Bank Retry",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "draw1",
                    "title": "Draw",
                    "draw": { "bank": "b1", "count": 1 }
                },
                {
                    "id": "res",
                    "title": "Results",
                    "objects": [{
                        "id": "retry_btn",
                        "name": "Retry",
                        "kind": { "type": "button", "label": "Retry", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "retry_btn" }, "action": { "action": "retry_quiz" } }
                    ]
                }
            ]
        }],
        "banks": [{
            "id": "b1",
            "title": "B1",
            "slides": [
                {
                    "id": "bq1",
                    "title": "BQ1",
                    "objects": [{
                        "id": "opt1",
                        "name": "Opt1",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                        "states": [{ "name": "selected", "fill": "#00aa00" }]
                    }],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "freeform",
                        "prompt": "Pick",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "correct_when": { "object_state": { "object": "opt1", "state": "selected", "is": true } }
                    }
                },
                {
                    "id": "bq2",
                    "title": "BQ2",
                    "objects": [{
                        "id": "opt2",
                        "name": "Opt2",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 100, "h": 50 },
                        "states": [{ "name": "selected", "fill": "#00aa00" }]
                    }],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "freeform",
                        "prompt": "Pick",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "correct_when": { "object_state": { "object": "opt2", "state": "selected", "is": true } }
                    }
                }
            ]
        }]
    }));
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    let first_id = p.current_slide().unwrap().id.clone();
    let opt = if first_id == "bq1" { "opt1" } else { "opt2" };
    p.handle(&Input::Click { object: opt.into() });
    p.handle(&Input::Submit);
    p.handle(&Input::Next); // Results -> submit_results
    p.handle(&Input::Click {
        object: "retry_btn".into(),
    }); // retry_quiz
    let first_state_after_retry = p
        .state()
        .object_states
        .get(&first_id)
        .and_then(|m| m.get(opt))
        .cloned();
    println!(
        "BANK_RETRY_FIRST_SLIDE_OPT_STATE: slide={first_id} opt={opt} state={first_state_after_retry:?}"
    );
    assert_eq!(first_state_after_retry.as_deref(), Some("normal"));
}
