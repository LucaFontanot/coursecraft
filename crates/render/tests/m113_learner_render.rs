//! What the learner sees, reaches and hears: `compose`, `SlideView`, `FocusManager`, `AccessTree`, `PlayerFrame`
//! across all 14 question types.
#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::useless_format
)]

use coursecraft_course::{Course, QuestionKind, Value};
use coursecraft_logic::{Input, Player};
use coursecraft_render::{
    AccessRole, DrawItem, FocusManager, FocusTarget, Hit, PlayerFrame, ReviewMark, SlideTransform,
    SlideView, Visual, adjust_question_prompt_layout, build_access_tree, compose, hit_test,
};
use egui::{
    Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, TouchDeviceId, TouchId, TouchPhase,
    pos2, vec2,
};
use serde_json::{Value as Json, json};

const ALL_14_KINDS: [&str; 14] = [
    "multiple_choice",
    "multiple_response",
    "true_false",
    "likert",
    "fill_in",
    "numeric",
    "short_answer",
    "essay",
    "word_bank",
    "sequence",
    "matching",
    "hotspot",
    "drag_drop",
    "freeform",
];

fn make_question_slide(kind: &str, slide_id: &str, extra_q: Json) -> Json {
    let mut objects = vec![json!({
        "id": "btn_submit",
        "name": "Submit",
        "frame": { "x": 1050, "y": 620, "w": 160, "h": 48 },
        "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" }
    })];
    let mut q = match kind {
        "multiple_choice" => json!({
            "kind": "multiple_choice",
            "prompt": "MC Prompt",
            "points": 10,
            "choices": [
                { "id": "c1", "text": "Alpha", "correct": true },
                { "id": "c2", "text": "Beta", "correct": false },
                { "id": "c3", "text": "Gamma", "correct": false }
            ]
        }),
        "multiple_response" => json!({
            "kind": "multiple_response",
            "prompt": "MR Prompt",
            "points": 10,
            "choices": [
                { "id": "c1", "text": "One", "correct": true },
                { "id": "c2", "text": "Two", "correct": true },
                { "id": "c3", "text": "Three", "correct": false }
            ]
        }),
        "true_false" => json!({
            "kind": "true_false",
            "prompt": "TF Prompt",
            "points": 10,
            "choices": [
                { "id": "true", "text": "True", "correct": true },
                { "id": "false", "text": "False", "correct": false }
            ]
        }),
        "likert" => json!({
            "kind": "likert",
            "prompt": "Likert Prompt",
            "points": 0,
            "choices": [
                { "id": "l1", "text": "Low", "correct": false },
                { "id": "l2", "text": "Mid", "correct": false },
                { "id": "l3", "text": "High", "correct": false }
            ]
        }),
        "fill_in" => json!({
            "kind": "fill_in",
            "prompt": "FillIn Prompt",
            "points": 10,
            "choices": [],
            "accepted": ["Paris"]
        }),
        "numeric" => json!({
            "kind": "numeric",
            "prompt": "Numeric Prompt",
            "points": 10,
            "choices": [],
            "numeric_answers": [{ "condition": "equal_to", "value": 42.5 }]
        }),
        "short_answer" => json!({
            "kind": "short_answer",
            "prompt": "Short Prompt",
            "points": 0,
            "choices": []
        }),
        "essay" => json!({
            "kind": "essay",
            "prompt": "Essay Prompt",
            "points": 0,
            "choices": []
        }),
        "word_bank" => json!({
            "kind": "word_bank",
            "prompt": "WordBank Prompt",
            "points": 10,
            "choices": [],
            "word_bank_text": "The {cat} sat on the {mat}.",
            "word_bank_distractors": ["dog", "hat"]
        }),
        "sequence" => json!({
            "kind": "sequence",
            "prompt": "Sequence Prompt",
            "points": 10,
            "choices": [
                { "id": "s1", "text": "First", "correct": false },
                { "id": "s2", "text": "Second", "correct": false },
                { "id": "s3", "text": "Third", "correct": false }
            ]
        }),
        "matching" => json!({
            "kind": "matching",
            "prompt": "Matching Prompt",
            "points": 10,
            "choices": [],
            "pairs": [
                { "id": "p1", "left": "Red", "right": "Apple" },
                { "id": "p2", "left": "Yellow", "right": "Banana" }
            ]
        }),
        "hotspot" => {
            objects.push(json!({
                "id": "hs_img",
                "name": "Diagram",
                "frame": { "x": 100, "y": 180, "w": 400, "h": 300 },
                "kind": { "type": "image", "src": "diagram.png", "alt": "Diagram" }
            }));
            json!({
                "kind": "hotspot",
                "prompt": "Hotspot Prompt",
                "points": 10,
                "choices": [],
                "hotspot_image": "hs_img",
                "markers": 1,
                "regions": [
                    { "id": "r1", "shape": "rect", "x": 150, "y": 220, "w": 100, "h": 100, "correct": true },
                    { "id": "r2", "shape": "rect", "x": 320, "y": 220, "w": 100, "h": 100, "correct": false }
                ]
            })
        }
        "drag_drop" => {
            objects.push(json!({
                "id": "d1",
                "name": "Card A",
                "frame": { "x": 100, "y": 200, "w": 120, "h": 60 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB", "text": { "text": "Card A", "style": { "font": "Inter", "size": 18, "color": "#FFFFFF", "bold": false } } }
            }));
            objects.push(json!({
                "id": "t1",
                "name": "Zone 1",
                "frame": { "x": 500, "y": 200, "w": 160, "h": 80 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEEEEE" }
            }));
            objects.push(json!({
                "id": "t2",
                "name": "Zone 2",
                "frame": { "x": 500, "y": 320, "w": 160, "h": 80 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEEEEE" }
            }));
            json!({
                "kind": "drag_drop",
                "prompt": "DragDrop Prompt",
                "points": 10,
                "choices": [],
                "drag_items": [{ "item": "d1", "target": "t1" }],
                "drop_targets": ["t1", "t2"]
            })
        }
        "freeform" => {
            objects.push(json!({
                "id": "ff1",
                "name": "Correct Box",
                "frame": { "x": 100, "y": 200, "w": 160, "h": 60 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" },
                "states": [{ "name": "selected", "fill": "#22AA44" }]
            }));
            objects.push(json!({
                "id": "ff2",
                "name": "Wrong Box",
                "frame": { "x": 300, "y": 200, "w": 160, "h": 60 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" },
                "states": [{ "name": "selected", "fill": "#CC3333" }]
            }));
            json!({
                "kind": "freeform",
                "prompt": "Freeform Prompt",
                "points": 10,
                "choices": [],
                "correct_when": { "object_state": { "object": "ff1", "state": "selected", "is": true } }
            })
        }
        _ => unreachable!(),
    };
    if let (Some(q_obj), Some(extra)) = (q.as_object_mut(), extra_q.as_object()) {
        for (k, v) in extra {
            q_obj.insert(k.clone(), v.clone());
        }
    }
    json!({
        "id": slide_id,
        "title": format!("Title {kind}"),
        "duration_ms": 5000,
        "objects": objects,
        "triggers": [{
            "when": { "event": "click", "object": "btn_submit" },
            "action": { "action": "submit_question" }
        }],
        "question": q
    })
}

fn results_slide() -> Json {
    json!({
        "id": "res",
        "title": "Results",
        "duration_ms": 5000,
        "objects": [{
            "id": "btn_rev",
            "name": "Review",
            "frame": { "x": 100, "y": 400, "w": 160, "h": 48 },
            "kind": { "type": "button", "label": "Review", "fill": "#2F6FEB" }
        }],
        "triggers": [{
            "when": { "event": "click", "object": "btn_rev" },
            "action": { "action": "review_quiz" }
        }]
    })
}

fn run_frame_events(
    ctx: &egui::Context,
    frame: &mut PlayerFrame,
    view: &mut SlideView,
    player: &Player<'_>,
    events: Vec<Event>,
    time: f64,
) -> Vec<Input> {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 760.0))),
        events,
        time: Some(time),
        ..Default::default()
    };
    let mut out_inputs = Vec::new();
    let mut out = ctx.run_ui(raw, |ui| {
        let fo = frame.show(ui, player, view, None);
        out_inputs = fo.inputs;
    });
    out.textures_delta.clear();
    out_inputs
}

fn key_event(key: Key, shift: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: if shift {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        },
    }
}

#[test]
fn render_01_review_shows_correct_answer_and_access_tree_for_all_14_types() {
    let mut slides: Vec<Json> = ALL_14_KINDS
        .iter()
        .enumerate()
        .map(|(i, k)| make_question_slide(k, &format!("q_{i}_{k}"), json!({})))
        .collect();
    slides.push(results_slide());

    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "render-review-14",
        "title": "Render Review 14",
        "language": "de-DE",
        "scenes": [{ "id": "sc1", "title": "S", "slides": slides }]
    }))
    .unwrap();

    let mut player = Player::new(&course).unwrap();
    player.handle(&Input::Start);

    // Answer every question WRONG (surveys just answered) so review must show the correct answer!
    for (i, &kind) in ALL_14_KINDS.iter().enumerate() {
        let sid = format!("q_{i}_{kind}");
        player.handle(&Input::Jump { slide: sid });
        match kind {
            "multiple_choice" => {
                player.handle(&Input::SelectChoice {
                    choice: "c2".into(),
                });
            }
            "multiple_response" => {
                player.handle(&Input::SelectChoice {
                    choice: "c3".into(),
                });
            }
            "true_false" => {
                player.handle(&Input::SelectChoice {
                    choice: "false".into(),
                });
            }
            "likert" => {
                player.handle(&Input::SelectChoice {
                    choice: "l1".into(),
                });
            }
            "fill_in" => {
                player.handle(&Input::TextEntered {
                    text: "Wrong".into(),
                });
            }
            "numeric" => {
                player.handle(&Input::TextEntered { text: "99".into() });
            }
            "short_answer" => {
                player.handle(&Input::TextEntered {
                    text: "Short".into(),
                });
            }
            "essay" => {
                player.handle(&Input::TextEntered {
                    text: "Essay".into(),
                });
            }
            "word_bank" => {
                player.handle(&Input::WordBankPlaced {
                    blank: 0,
                    word: Some(2),
                });
                player.handle(&Input::WordBankPlaced {
                    blank: 1,
                    word: Some(3),
                });
            }
            "sequence" => {
                player.handle(&Input::SequenceMoved {
                    choice: "s3".into(),
                    to: 0,
                });
                player.handle(&Input::SequenceMoved {
                    choice: "s2".into(),
                    to: 1,
                });
                player.handle(&Input::SequenceMoved {
                    choice: "s1".into(),
                    to: 2,
                });
            }
            "matching" => {
                player.handle(&Input::MatchSelected {
                    left: "p1".into(),
                    right: Some("p2".into()),
                });
                player.handle(&Input::MatchSelected {
                    left: "p2".into(),
                    right: Some("p1".into()),
                });
            }
            "hotspot" => {
                player.handle(&Input::HotspotClicked { x: 350.0, y: 250.0 });
            }
            "drag_drop" => {
                player.handle(&Input::DragDropped {
                    item: "d1".into(),
                    target: Some("t2".into()),
                    x: 520.0,
                    y: 330.0,
                });
            }
            "freeform" => {
                player.handle(&Input::Click {
                    object: "ff2".into(),
                });
            }
            _ => unreachable!(),
        }
        player.handle(&Input::Click {
            object: "btn_submit".into(),
        });
    }

    let mut bugs: Vec<String> = Vec::new();
    let frame = PlayerFrame::new();

    // Part A: Locked (not reviewing) AccessTree check across all 14 types
    for (i, &kind) in ALL_14_KINDS.iter().enumerate() {
        let sid = format!("q_{i}_{kind}");
        player.handle(&Input::Jump { slide: sid });
        let items = compose(&player);
        let tree = build_access_tree(&player, &frame, &items, true, true);
        let has_answer_node = tree.nodes.iter().any(|n| {
            n.key.starts_with("choice:")
                || n.key.starts_with("fill-in:")
                || n.key.starts_with("sequence:")
                || n.key.starts_with("match:")
                || n.key.starts_with("word-bank-blank:")
                || n.key.starts_with("hotspot")
                || n.key.starts_with("drag:")
        });
        if kind != "freeform" && !has_answer_node {
            bugs.push(format!("LOCKED_ACCESS_MISSING [{kind}]: after locking (not reviewing), AccessTree has NO answer nodes at all!"));
        }
    }

    // Part B: Enter review_quiz and inspect BOTH composed items AND AccessTree for all 14 types!
    player.handle(&Input::Jump {
        slide: "res".into(),
    });
    player.handle(&Input::Click {
        object: "btn_rev".into(),
    });
    assert!(player.is_reviewing());

    for (i, &kind) in ALL_14_KINDS.iter().enumerate() {
        let sid = format!("q_{i}_{kind}");
        assert_eq!(player.current_slide().unwrap().id, sid);
        let items = compose(&player);
        let tree = build_access_tree(&player, &frame, &items, true, true);

        // 1. Check whether correct answer is visually shown in review for every type that has one!
        let shows_correct = match kind {
            "multiple_choice" | "multiple_response" | "true_false" => items.iter().any(|it| {
                matches!(
                    it.visual,
                    Visual::ChoiceRow {
                        mark: Some(ReviewMark::MissedCorrect),
                        ..
                    }
                )
            }),
            "fill_in" | "numeric" | "matching" => items
                .iter()
                .any(|it| matches!(it.visual, Visual::CorrectAnswer { .. })),
            "hotspot" => items
                .iter()
                .any(|it| matches!(it.visual, Visual::RegionOutline { .. })),
            "sequence" => items
                .iter()
                .any(|it| matches!(it.visual, Visual::CorrectAnswer { .. })),
            "word_bank" => items
                .iter()
                .any(|it| matches!(it.visual, Visual::CorrectAnswer { .. })),
            "drag_drop" => items
                .iter()
                .any(|it| matches!(it.visual, Visual::CorrectAnswer { .. })),
            "likert" | "short_answer" | "essay" | "freeform" => true,
            _ => true,
        };
        if !shows_correct {
            bugs.push(format!(
                "REVIEW_NO_CORRECT_ANSWER [{kind}]: wrong answer in review mode does NOT show the correct answer (only marks wrong, no Visual::CorrectAnswer or target/order indication)"
            ));
        }

        // Check numeric CorrectAnswer decimal comma formatting in de-DE!
        if kind == "numeric" {
            for it in &items {
                if let Visual::CorrectAnswer { text } = &it.visual {
                    println!("NUMERIC de-DE review CorrectAnswer text: {text:?}");
                    if text.contains("42.5") {
                        bugs.push(format!(
                            "NUMERIC_REVIEW_DECIMAL_POINT_IN_COMMA_LOCALE: language=de-DE shows {text:?} with '.' instead of ','"
                        ));
                    }
                }
            }
        }

        // 2. Check AccessTree in review mode!
        if kind == "sequence" {
            let has_seq_node = tree
                .nodes
                .iter()
                .any(|n| n.key.starts_with("sequence:") || n.label.contains("First"));
            if !has_seq_node {
                bugs.push("REVIEW_SEQUENCE_ACCESS_EMPTY: in review mode, Sequence question has ZERO answer/row nodes in AccessTree (screen reader hears only prompt)!".into());
            }
        }
        if kind == "word_bank" {
            let bank_word_nodes: Vec<_> = tree
                .nodes
                .iter()
                .filter(|n| n.key.starts_with("word-bank-word:"))
                .collect();
            if !bank_word_nodes.is_empty() {
                bugs.push(format!(
                    "REVIEW_WORD_BANK_LEAVES_CHIPS_FOCUSABLE: in review mode, {} unused WordBankWord chips remain interactive focus stops in AccessTree/FocusManager!",
                    bank_word_nodes.len()
                ));
            }
        }
        // Check disabled flag on review question controls in AccessTree!
        for node in &tree.nodes {
            let is_q_ctrl = node.key.starts_with("choice:")
                || node.key.starts_with("fill-in:")
                || node.key.starts_with("match:")
                || node.key.starts_with("word-bank-blank:")
                || node.key.starts_with("hotspot")
                || node.key.starts_with("drag:");
            if is_q_ctrl && !node.disabled {
                bugs.push(format!(
                    "REVIEW_ACCESS_NOT_DISABLED [{kind}]: node {} (role={:?}) has disabled=false during review!",
                    node.key, node.role
                ));
            }
        }

        player.handle(&Input::Next);
    }

    println!("RENDER_01 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in render_01:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn render_02_keyboard_only_fresh_entry_all_14_types() {
    // Test whether a keyboard-only learner (NO mouse events!) can answer EVERY one of the 14 types
    // starting directly from slide entry!
    let mut bugs: Vec<String> = Vec::new();

    for &kind in &ALL_14_KINDS {
        let slide = make_question_slide(kind, "s1", json!({}));
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": format!("kb-{kind}"),
            "title": "KB Test",
            "scenes": [{ "id": "sc1", "title": "S", "slides": [slide] }]
        }))
        .unwrap();
        let mut player = Player::new(&course).unwrap();
        player.handle(&Input::Start);

        let ctx = egui::Context::default();
        let mut frame = PlayerFrame::new();
        let mut view = SlideView::new();

        // Frame 1: initial paint
        let _ = run_frame_events(&ctx, &mut frame, &mut view, &player, vec![], 0.1);
        // Frame 2: press Tab once to enter keyboard mode (reveals focus ring on first item, does not move)
        let _ = run_frame_events(
            &ctx,
            &mut frame,
            &mut view,
            &player,
            vec![key_event(Key::Tab, false)],
            0.2,
        );

        let first_focus = frame.focus().focused().cloned();
        println!("KB [{kind}]: first focus = {first_focus:?}");

        match kind {
            "hotspot" => {
                // Hotspot is the first focus target! Now press ArrowRight and Enter to place a marker!
                let in1 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![
                        key_event(Key::ArrowRight, false),
                        key_event(Key::Enter, false),
                    ],
                    0.3,
                );
                for inp in &in1 {
                    player.handle(inp);
                }
                if player.state().hotspot_markers.is_empty() {
                    bugs.push(format!(
                        "KB_HOTSPOT_STUCK_ON_FIRST_STOP: Hotspot is first focus target ({first_focus:?}), pressing ArrowRight + Enter emitted {in1:?} and placed ZERO markers (hotspot_cursor was None on slide entry!)"
                    ));
                }
            }
            "multiple_choice" | "multiple_response" | "true_false" | "likert" => {
                let in1 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Space, false)],
                    0.3,
                );
                for inp in &in1 {
                    player.handle(inp);
                }
                if player.state().selected.is_empty() {
                    bugs.push(format!("KB [{kind}]: Space on first focus {first_focus:?} did not select choice: {in1:?}"));
                }
            }
            "sequence" => {
                let before = player.sequence_order().to_vec();
                let in1 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Enter, false)],
                    0.3,
                );
                for inp in &in1 {
                    player.handle(inp);
                }
                if player.sequence_order() == before.as_slice() {
                    bugs.push(format!("KB [sequence]: Enter on first focus {first_focus:?} did not move item: {in1:?}"));
                }
            }
            "matching" => {
                let in1 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::ArrowDown, false)],
                    0.3,
                );
                for inp in &in1 {
                    player.handle(inp);
                }
                if player.state().matches.is_empty() {
                    bugs.push(format!("KB [matching]: ArrowDown on first focus {first_focus:?} did not select match: {in1:?}"));
                }
            }
            "word_bank" => {
                // First focus is WordBankBlank(0): press Enter to remember blank 0, Tab twice to WordBankWord, press Enter!
                let _ = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Enter, false)],
                    0.3,
                );
                let _ = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Tab, false)],
                    0.4,
                );
                let _ = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Tab, false)],
                    0.5,
                );
                let in2 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Enter, false)],
                    0.6,
                );
                for inp in &in2 {
                    player.handle(inp);
                }
                if player.word_bank_fill(0).is_none() {
                    bugs.push(format!("KB [word_bank]: blank+Tab+Tab+Enter did not fill blank 0 (focus={:?}, inputs={in2:?})", frame.focus().focused()));
                }
            }
            "drag_drop" => {
                // First focus is DragItem("d1"): Space to pick up, Space to drop on first target!
                let _ = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Space, false)],
                    0.3,
                );
                let in2 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![key_event(Key::Space, false)],
                    0.4,
                );
                for inp in &in2 {
                    player.handle(inp);
                }
                if player.state().drops.is_empty() {
                    bugs.push(format!(
                        "KB [drag_drop]: Space+Space on DragItem did not drop on target: {in2:?}"
                    ));
                }
            }
            "freeform" => {
                // Freeform shapes with selected state: can Tab reach ff1?!
                let list = coursecraft_render::build_list(&player, true, true, false);
                if !list.contains(&FocusTarget::Object("ff1".into())) {
                    bugs.push(format!("KB [freeform]: shape 'ff1' with built-in 'selected' state (no explicit click trigger) is NOT in keyboard focus order! list={list:?}"));
                }
            }
            "fill_in" | "numeric" | "short_answer" | "essay" => {
                // Focus is FillIn; next frame Text event should type into TextEdit
                let in1 = run_frame_events(
                    &ctx,
                    &mut frame,
                    &mut view,
                    &player,
                    vec![Event::Text("42.5".into())],
                    0.3,
                );
                for inp in &in1 {
                    player.handle(inp);
                }
                if player.text_entry() != "42.5" {
                    bugs.push(format!("KB [{kind}]: typing after focusing FillIn did not enter text (got {:?}, inputs={in1:?})", player.text_entry()));
                }
                if kind == "numeric" {
                    // Enter in Numeric should submit!
                    let in_sub = run_frame_events(
                        &ctx,
                        &mut frame,
                        &mut view,
                        &player,
                        vec![key_event(Key::Enter, false)],
                        0.4,
                    );
                    for inp in &in_sub {
                        player.handle(inp);
                    }
                    if !player.question_locked() {
                        bugs.push(format!(
                            "KB [numeric]: Enter did not submit numeric question: {in_sub:?}"
                        ));
                    }
                }
            }
            _ => {}
        }
    }

    println!("RENDER_02 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in render_02:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn render_03_placed_layouts_hit_areas_focus_rings_and_long_prompt() {
    let mut bugs: Vec<String> = Vec::new();
    let ctx = egui::Context::default();
    let mut init_out = ctx.run_ui(RawInput::default(), |_| {});
    init_out.textures_delta.clear();

    // 1. Placed prompt_frame on all 14 kinds: drawn Prompt rect AND AccessTree prompt rect must match!
    for &kind in &ALL_14_KINDS {
        let slide = make_question_slide(
            kind,
            "s1",
            json!({
                "prompt_frame": { "x": 220.0, "y": 40.0, "w": 500.0, "h": 70.0 }
            }),
        );
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": format!("pf-{kind}"),
            "title": "PF",
            "scenes": [{ "id": "sc1", "title": "S", "slides": [slide] }]
        }))
        .unwrap();
        let mut p = Player::new(&course).unwrap();
        p.handle(&Input::Start);
        let items = compose(&p);
        let prompt_item = items
            .iter()
            .find(|it| matches!(it.visual, Visual::Prompt { .. }));
        let expected = Rect::from_min_size(pos2(220.0, 40.0), vec2(500.0, 70.0));
        if prompt_item.map(|i| i.rect) != Some(expected) {
            bugs.push(format!(
                "PROMPT_FRAME [{kind}]: drawn prompt rect={:?}, expected {expected:?}",
                prompt_item.map(|i| i.rect)
            ));
        }
        let tree = build_access_tree(&p, &PlayerFrame::new(), &items, true, true);
        let p_node = tree.nodes.iter().find(|n| n.key == "prompt:s1");
        if p_node.map(|n| n.rect) != Some(expected) {
            bugs.push(format!(
                "PROMPT_FRAME_ACCESS [{kind}]: access prompt rect={:?}, expected {expected:?}",
                p_node.map(|n| n.rect)
            ));
        }
    }

    // 2. Placed rows_frame on all 7 block types: drawn rects, hit tests, and AccessTree rects must stay inside rows_frame!
    let placed_rows = Rect::from_min_size(pos2(420.0, 260.0), vec2(520.0, 280.0));
    for &kind in &[
        "fill_in",
        "numeric",
        "short_answer",
        "essay",
        "word_bank",
        "sequence",
        "matching",
    ] {
        let slide = make_question_slide(
            kind,
            "s1",
            json!({
                "rows_frame": { "x": 420.0, "y": 260.0, "w": 520.0, "h": 280.0 }
            }),
        );
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": format!("rf-{kind}"),
            "title": "RF",
            "scenes": [{ "id": "sc1", "title": "S", "slides": [slide] }]
        }))
        .unwrap();
        let mut p = Player::new(&course).unwrap();
        p.handle(&Input::Start);
        let items = compose(&p);
        let answer_items: Vec<&DrawItem> = items
            .iter()
            .filter(|it| {
                matches!(
                    it.visual,
                    Visual::FillIn { .. }
                        | Visual::SequenceRow { .. }
                        | Visual::SequenceButton { .. }
                        | Visual::MatchRow { .. }
                        | Visual::WordBankBlank { .. }
                        | Visual::WordBankWord { .. }
                )
            })
            .collect();
        assert!(!answer_items.is_empty(), "{kind}: no answer items composed");
        for it in &answer_items {
            if it.rect.min.x < placed_rows.min.x - 1.0 || it.rect.min.y < placed_rows.min.y - 1.0 {
                bugs.push(format!(
                    "ROWS_FRAME [{kind}]: item {:?} at {:?} outside rows_frame {placed_rows:?}",
                    it.hit, it.rect
                ));
            }
            if it.hit != Hit::None {
                let hit = hit_test(&items, it.rect.center());
                if hit != Some(it.hit.clone()) {
                    bugs.push(format!(
                        "ROWS_FRAME_HIT [{kind}]: hit at center of {:?} returned {hit:?}",
                        it.hit
                    ));
                }
            }
        }
    }

    // 3. Mixed placed choice.frame + unplaced choice WITH a long prompt (`adjust_question_prompt_layout`)!
    // Spec: "An unplaced row takes the slot of its position in the display order, computed over all answers,
    // so placing one row never moves the others."
    let long_prompt = "This is a very long question prompt designed to wrap across many lines so that adjust_question_prompt_layout grows the prompt box vertically and shifts unplaced choices downward. ".repeat(4);
    let slide_mixed = json!({
        "id": "s_mixed",
        "title": "Mixed",
        "duration_ms": 5000,
        "objects": [],
        "question": {
            "kind": "multiple_choice",
            "prompt": long_prompt,
            "choices": [
                { "id": "c1", "text": "Placed at slot 0 position", "correct": true, "frame": { "x": 80.0, "y": 240.0, "w": 400.0, "h": 56.0 } },
                { "id": "c2", "text": "Unplaced choice 1", "correct": false },
                { "id": "c3", "text": "Unplaced choice 2", "correct": false }
            ]
        }
    });
    let c_mixed: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "mixed-long",
        "title": "Mixed",
        "scenes": [{ "id": "sc1", "title": "S", "slides": [slide_mixed] }]
    }))
    .unwrap();
    let mut pm = Player::new(&c_mixed).unwrap();
    pm.handle(&Input::Start);
    let mut items_m = compose(&pm);
    // Measure before adjust
    let c1_before = items_m
        .iter()
        .find(|i| i.hit == Hit::Choice("c1".into()))
        .unwrap()
        .rect;
    let c2_before = items_m
        .iter()
        .find(|i| i.hit == Hit::Choice("c2".into()))
        .unwrap()
        .rect;
    adjust_question_prompt_layout(
        &ctx,
        &mut items_m,
        pm.current_slide().unwrap(),
        Some(&c_mixed.theme),
        c_mixed.slide_size,
    );
    let c1_after = items_m
        .iter()
        .find(|i| i.hit == Hit::Choice("c1".into()))
        .unwrap()
        .rect;
    let c2_after = items_m
        .iter()
        .find(|i| i.hit == Hit::Choice("c2".into()))
        .unwrap()
        .rect;
    println!("MIXED LONG PROMPT: c1={c1_before:?}->{c1_after:?}, c2={c2_before:?}->{c2_after:?}");
    if c1_after.intersects(c2_after) {
        bugs.push(format!(
            "LONG_PROMPT_REINDEXES_UNPLACED_OVER_PLACED: adjust_unplaced_choices moved unplaced c2 to {c2_after:?}, overlapping placed c1 at {c1_after:?}!"
        ));
    }

    // 4. Choice backed by choice.object (all 4 choice kinds) + prompt_object blank prompt on FillIn AccessTree!
    for &kind in &[
        "multiple_choice",
        "multiple_response",
        "true_false",
        "likert",
    ] {
        let slide_obj = json!({
            "id": "s_obj",
            "title": "ChoiceObj",
            "duration_ms": 5000,
            "objects": [
                {
                    "id": "obj_a",
                    "name": "Obj A",
                    "frame": { "x": 150, "y": 250, "w": 220, "h": 60 },
                    "kind": { "type": "button", "label": "Custom Label A", "fill": "#2F6FEB" }
                },
                {
                    "id": "obj_b",
                    "name": "Obj B",
                    "frame": { "x": 450, "y": 250, "w": 220, "h": 60 },
                    "kind": { "type": "button", "label": "Custom Label B", "fill": "#2F6FEB" }
                }
            ],
            "question": {
                "kind": kind,
                "prompt": "Pick object",
                "choices": [
                    { "id": "c1", "text": "Fallback A", "correct": kind != "likert", "object": "obj_a" },
                    { "id": "c2", "text": "Fallback B", "correct": false, "object": "obj_b" }
                ]
            }
        });
        let c: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": format!("co-{kind}"),
            "title": "CO",
            "scenes": [{ "id": "sc1", "title": "S", "slides": [slide_obj] }]
        }))
        .unwrap();
        let mut p = Player::new(&c).unwrap();
        p.handle(&Input::Start);
        let items = compose(&p);
        let h_a = hit_test(&items, pos2(260.0, 280.0));
        let h_b = hit_test(&items, pos2(560.0, 280.0));
        if h_a != Some(Hit::Choice("c1".into())) || h_b != Some(Hit::Choice("c2".into())) {
            bugs.push(format!(
                "CHOICE_OBJECT_HIT [{kind}]: h_a={h_a:?}, h_b={h_b:?}"
            ));
        }
        let tree = build_access_tree(&p, &PlayerFrame::new(), &items, true, true);
        let n_a = tree.nodes.iter().find(|n| n.key == "choice:s_obj:c1");
        if n_a.map(|n| n.label.as_str()) != Some("Custom Label A") {
            bugs.push(format!(
                "CHOICE_OBJECT_LABEL [{kind}]: got {:?}",
                n_a.map(|n| &n.label)
            ));
        }
        // Object itself must NOT be a separate focus stop!
        let list = coursecraft_render::build_list(&p, true, true, false);
        if list.contains(&FocusTarget::Object("obj_a".into())) {
            bugs.push(format!(
                "CHOICE_OBJECT_DUPLICATE_FOCUS [{kind}]: obj_a is also in focus list!"
            ));
        }
    }

    // 5. FillIn with prompt_object and empty prompt: check AccessTree FillIn label!
    let c_po: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "po-fill",
        "title": "PO Fill",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "objects": [{
                    "id": "p_box",
                    "name": "Prompt Box",
                    "frame": { "x": 80, "y": 40, "w": 600, "h": 60 },
                    "kind": { "type": "text", "text": "What is the capital?", "style": { "font": "Inter", "size": 24, "color": "#000000", "bold": true } }
                }],
                "question": {
                    "kind": "fill_in",
                    "prompt": "",
                    "prompt_object": "p_box",
                    "choices": [],
                    "accepted": ["Paris"]
                }
            }]
        }]
    }))
    .unwrap();
    let mut p_po = Player::new(&c_po).unwrap();
    p_po.handle(&Input::Start);
    let items_po = compose(&p_po);
    let tree_po = build_access_tree(&p_po, &PlayerFrame::new(), &items_po, true, true);
    let fill_node = tree_po.nodes.iter().find(|n| n.key == "fill-in:s1");
    if fill_node.is_some_and(|n| n.label.trim().is_empty()) {
        bugs.push(format!(
            "FILL_IN_PROMPT_OBJECT_EMPTY_ACCESS_LABEL: FillIn with prompt_object='p_box' and blank prompt gives fill-in textbox empty accessible label {:?}",
            fill_node.map(|n| &n.label)
        ));
    }

    println!("RENDER_03 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in render_03:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn render_04_bound_fill_in_locked_and_review_widget_editable_probe() {
    let mut bugs: Vec<String> = Vec::new();
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "bound-widget",
        "title": "Bound Widget",
        "variables": [{ "name": "ans", "value": "" }],
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [
                {
                    "id": "s1",
                    "title": "Bound",
                    "objects": [
                        {
                            "id": "entry1",
                            "name": "Entry",
                            "frame": { "x": 100, "y": 200, "w": 400, "h": 50 },
                            "kind": { "type": "text_entry", "variable": "ans", "placeholder": "Answer" }
                        },
                        {
                            "id": "btn_sub",
                            "name": "Submit",
                            "frame": { "x": 100, "y": 300, "w": 160, "h": 48 },
                            "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" }
                        }
                    ],
                    "triggers": [{
                        "when": { "event": "click", "object": "btn_sub" },
                        "action": { "action": "submit_question" }
                    }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "Type Paris",
                        "choices": [],
                        "accepted": ["Paris"],
                        "input_object": "entry1"
                    }
                },
                results_slide()
            ]
        }]
    }))
    .unwrap();
    let mut player = Player::new(&course).unwrap();
    player.handle(&Input::Start);
    player.handle(&Input::SetInputValue {
        object: "entry1".into(),
        value: Value::Text("Paris".into()),
    });
    player.handle(&Input::Click {
        object: "btn_sub".into(),
    });
    assert!(player.question_locked());

    // Enter review mode
    player.handle(&Input::Jump {
        slide: "res".into(),
    });
    player.handle(&Input::Click {
        object: "btn_rev".into(),
    });
    assert!(player.is_reviewing());

    // 1. Check AccessTree for entry1 during review: is it disabled?
    let items = compose(&player);
    let tree = build_access_tree(&player, &PlayerFrame::new(), &items, true, true);
    let entry_node = tree.nodes.iter().find(|n| n.key.contains("entry1"));
    println!("BOUND FILL_IN REVIEW ACCESS NODE: {entry_node:?}");
    if let Some(node) = entry_node {
        if !node.disabled && !node.is_disabled_input() {
            bugs.push(format!(
                "BOUND_FILL_IN_REVIEW_ACCESS_EDITABLE: entry1 node has disabled=false and is_disabled_input=false while question is locked/reviewing!"
            ));
        }
    }

    // 2. Try clicking & typing into entry1's egui TextEdit in SlideView while locked/reviewing!
    let ctx = egui::Context::default();
    let mut view = SlideView::new();
    let click_pos = pos2(200.0, 225.0);
    let run_v = |ctx: &egui::Context,
                 view: &mut SlideView,
                 player: &Player<'_>,
                 events: Vec<Event>,
                 t: f64| {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
            events,
            time: Some(t),
            ..Default::default()
        };
        let mut out_in = Vec::new();
        let mut out = ctx.run_ui(raw, |ui| {
            out_in = view.show(ui, player, None);
        });
        out.textures_delta.clear();
        out_in
    };
    let _ = run_v(&ctx, &mut view, &player, vec![], 0.1);
    let _ = run_v(
        &ctx,
        &mut view,
        &player,
        vec![
            Event::PointerMoved(click_pos),
            Event::PointerButton {
                pos: click_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: click_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        0.2,
    );
    let _ = run_v(
        &ctx,
        &mut view,
        &player,
        vec![Event::Text("HACK".into())],
        0.3,
    );
    // Check if the TextEdit actually took focus and accepted typing!
    let entry_id = coursecraft_render::input_text_id("entry1");
    let took_focus = ctx.memory(|m| m.has_focus(entry_id));
    if took_focus {
        bugs.push("BOUND_FILL_IN_LOCKED_TEXTEDIT_INTERACTIVE: egui TextEdit for bound input_object stayed interactive & took focus/typing while question is locked and under review!".into());
    }

    // 3. Also test keyboard focus order for locked (non-reviewing) bound fill_in!
    player.handle(&Input::ExitReview);
    player.handle(&Input::Jump { slide: "s1".into() });
    assert!(player.question_locked() && !player.is_reviewing());
    let list = coursecraft_render::build_list(&player, true, true, false);
    if list.contains(&FocusTarget::Object("entry1".into())) {
        bugs.push(format!(
            "BOUND_FILL_IN_LOCKED_STILL_IN_TAB_ORDER: bound input_object 'entry1' stays in keyboard focus order after question locks (unlike FillIn row which leaves focus order)! list={list:?}"
        ));
    }

    println!("RENDER_04 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in render_04:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn render_05_mouse_and_touch_answering_all_14_types() {
    // Verify mouse click/drag and touch tap/drag produce the right inputs via SlideView
    let mut bugs: Vec<String> = Vec::new();
    let ctx = egui::Context::default();
    let mut init_out = ctx.run_ui(RawInput::default(), |_| {});
    init_out.textures_delta.clear();

    for &kind in &[
        "multiple_choice",
        "multiple_response",
        "true_false",
        "likert",
        "sequence",
        "word_bank",
        "hotspot",
        "drag_drop",
        "freeform",
    ] {
        let slide = make_question_slide(kind, "s1", json!({}));
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": format!("mt-{kind}"),
            "title": "MT",
            "scenes": [{ "id": "sc1", "title": "S", "slides": [slide] }]
        }))
        .unwrap();

        for is_touch in [false, true] {
            let mut player = Player::new(&course).unwrap();
            player.handle(&Input::Start);
            let mut view = SlideView::new();
            let t = SlideTransform::fit(
                Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0)),
                course.slide_size,
            )
            .unwrap();
            let items = compose(&player);

            let tap_events = |pos: Pos2| -> Vec<Event> {
                if is_touch {
                    vec![
                        Event::Touch {
                            device_id: TouchDeviceId(0),
                            id: TouchId(1),
                            phase: TouchPhase::Start,
                            pos,
                            force: None,
                        },
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                        Event::Touch {
                            device_id: TouchDeviceId(0),
                            id: TouchId(1),
                            phase: TouchPhase::End,
                            pos,
                            force: None,
                        },
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else {
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                        Event::PointerButton {
                            pos,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                }
            };

            let drag_events = |from: Pos2, to: Pos2| -> Vec<Event> {
                if is_touch {
                    vec![
                        Event::Touch {
                            device_id: TouchDeviceId(0),
                            id: TouchId(1),
                            phase: TouchPhase::Start,
                            pos: from,
                            force: None,
                        },
                        Event::PointerMoved(from),
                        Event::PointerButton {
                            pos: from,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                        Event::Touch {
                            device_id: TouchDeviceId(0),
                            id: TouchId(1),
                            phase: TouchPhase::Move,
                            pos: to,
                            force: None,
                        },
                        Event::PointerMoved(to),
                        Event::Touch {
                            device_id: TouchDeviceId(0),
                            id: TouchId(1),
                            phase: TouchPhase::End,
                            pos: to,
                            force: None,
                        },
                        Event::PointerButton {
                            pos: to,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                } else {
                    vec![
                        Event::PointerMoved(from),
                        Event::PointerButton {
                            pos: from,
                            button: PointerButton::Primary,
                            pressed: true,
                            modifiers: Modifiers::NONE,
                        },
                        Event::PointerMoved(to),
                        Event::PointerButton {
                            pos: to,
                            button: PointerButton::Primary,
                            pressed: false,
                            modifiers: Modifiers::NONE,
                        },
                    ]
                }
            };

            let events = match kind {
                "multiple_choice" | "multiple_response" | "true_false" | "likert" => {
                    let rect = items
                        .iter()
                        .find(|i| matches!(i.hit, Hit::Choice(_)))
                        .unwrap()
                        .rect;
                    tap_events(t.to_screen_pos(rect.center()))
                }
                "sequence" => {
                    let rect = items
                        .iter()
                        .find(|i| matches!(i.hit, Hit::SequenceMove { .. }))
                        .unwrap()
                        .rect;
                    tap_events(t.to_screen_pos(rect.center()))
                }
                "word_bank" => {
                    let chip = items
                        .iter()
                        .find(|i| matches!(i.hit, Hit::WordBankWord(_)))
                        .unwrap()
                        .rect;
                    let blank = items
                        .iter()
                        .find(|i| matches!(i.hit, Hit::WordBankBlank(0)))
                        .unwrap()
                        .rect;
                    drag_events(
                        t.to_screen_pos(chip.center()),
                        t.to_screen_pos(blank.center()),
                    )
                }
                "hotspot" => tap_events(t.to_screen_pos(pos2(200.0, 270.0))),
                "drag_drop" => {
                    let d1 = items
                        .iter()
                        .find(|i| i.hit == Hit::DragItem("d1".into()))
                        .unwrap()
                        .rect;
                    let t1 = items
                        .iter()
                        .find(|i| i.hit == Hit::Object("t1".into()))
                        .unwrap()
                        .rect;
                    drag_events(t.to_screen_pos(d1.center()), t.to_screen_pos(t1.center()))
                }
                "freeform" => {
                    let ff1 = items
                        .iter()
                        .find(|i| i.hit == Hit::Object("ff1".into()))
                        .unwrap()
                        .rect;
                    tap_events(t.to_screen_pos(ff1.center()))
                }
                _ => vec![],
            };

            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
                events,
                time: Some(0.1),
                ..Default::default()
            };
            let mut inputs = Vec::new();
            let mut out = ctx.run_ui(raw, |ui| {
                inputs = view.show(ui, &player, None);
            });
            out.textures_delta.clear();
            for inp in &inputs {
                player.handle(inp);
            }
            let ok = match kind {
                "multiple_choice" | "multiple_response" | "true_false" | "likert" => {
                    !player.state().selected.is_empty()
                }
                "sequence" => inputs
                    .iter()
                    .any(|i| matches!(i, Input::SequenceMoved { .. })),
                "word_bank" => player.word_bank_fill(0).is_some(),
                "hotspot" => !player.state().hotspot_markers.is_empty(),
                "drag_drop" => player.state().drops.get("d1").map(String::as_str) == Some("t1"),
                "freeform" => player.object_state("ff1") == Some("selected"),
                _ => true,
            };
            if !ok {
                bugs.push(format!(
                    "{} [{kind}]: interaction did not change answer! inputs={inputs:?}",
                    if is_touch { "TOUCH" } else { "MOUSE" }
                ));
            }
        }
    }

    let _ = (
        QuestionKind::FillIn,
        AccessRole::Button,
        std::any::type_name::<FocusManager>(),
    );
    println!("RENDER_05 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in render_05:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn render_06_adjust_unplaced_choices_overlap_focus_access_order_and_hotspot_choice() {
    let mut bugs: Vec<String> = Vec::new();

    // 1. Prove adjust_unplaced_choices re-indexes unplaced c2 (slot 1) into slot 0, overlapping placed c1!
    let c_ov: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "ov-mc",
        "title": "OV MC",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s1",
                "title": "OV",
                "objects": [],
                "question": {
                    "kind": "multiple_choice",
                    // ~3 lines at 28px in 1120px width -> prompt bottom grows past 140 so new_row_top ~ 180..220
                    "prompt": "Line one of a moderately long question prompt that wraps cleanly across several lines so the measured prompt height exceeds the default 80 pixel box and pushes rows down slightly onto placed choice one.",
                    "choices": [
                        { "id": "c1", "text": "Placed Choice 1", "correct": true, "frame": { "x": 80, "y": 180, "w": 500, "h": 56 } },
                        { "id": "c2", "text": "Unplaced Choice 2", "correct": false },
                        { "id": "c3", "text": "Unplaced Choice 3", "correct": false }
                    ]
                }
            }]
        }]
    }))
    .unwrap();
    let mut p_ov = Player::new(&c_ov).unwrap();
    p_ov.handle(&Input::Start);
    let ctx = egui::Context::default();
    let mut view = SlideView::new();
    let mut out_ov = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
            ..Default::default()
        },
        |ui| {
            let _ = view.show(ui, &p_ov, None);
        },
    );
    out_ov.textures_delta.clear();
    let items_ov = view.last_items().to_vec();
    let r_c1 = items_ov
        .iter()
        .find(|i| i.hit == Hit::Choice("c1".into()))
        .unwrap()
        .rect;
    let r_c2 = items_ov
        .iter()
        .find(|i| i.hit == Hit::Choice("c2".into()))
        .unwrap()
        .rect;
    let r_c3 = items_ov
        .iter()
        .find(|i| i.hit == Hit::Choice("c3".into()))
        .unwrap()
        .rect;
    println!("ADJUST_UNPLACED_CHOICES: c1={r_c1:?}, c2={r_c2:?}, c3={r_c3:?}");
    if r_c1.intersects(r_c2) {
        bugs.push(format!(
            "ADJUST_UNPLACED_CHOICES_OVERLAP: when prompt wraps slightly past 80px, adjust_unplaced_choices re-indexes unplaced choice c2 to unplaced_idx=0 ({r_c2:?}), directly overlapping placed choice c1 ({r_c1:?})!"
        ));
    }

    // 2. Verify FocusManager interactive order == AccessTree interactive target order across ALL 14 types
    //    (unlocked, including shuffled MC/MR/TF, and labelled HotspotChoice)!
    for &kind in ALL_14_KINDS.iter() {
        let extra = match kind {
            "multiple_choice" | "multiple_response" | "true_false" => json!({ "shuffle": true }),
            _ => json!({}),
        };
        let course: Course = serde_json::from_value(json!({
            "schema_version": 1,
            "id": format!("ord-{kind}"),
            "title": "Order",
            "scenes": [{ "id": "sc1", "title": "S", "slides": [make_question_slide(kind, "s_ord", extra)] }]
        }))
        .unwrap();
        let mut p = Player::with_draw_seed(&course, 42).unwrap();
        p.handle(&Input::Start);
        let items = compose(&p);
        let focus_list = coursecraft_render::build_list(&p, true, true, false);
        let tree = build_access_tree(&p, &PlayerFrame::new(), &items, true, true);
        let tree_targets: Vec<FocusTarget> =
            tree.nodes.iter().filter_map(|n| n.target.clone()).collect();
        if focus_list != tree_targets {
            bugs.push(format!(
                "FOCUS_ACCESS_ORDER_MISMATCH [{kind}]: focus_list={focus_list:?} != access_targets={tree_targets:?}"
            ));
        }
    }

    // 3. Labelled HotspotChoice (screen-reader & keyboard region selection, multi-marker, review mode)
    let c_hsc: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "hs-labelled",
        "title": "HS Labelled",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [
                {
                    "id": "s_hs",
                    "title": "HS",
                    "objects": [
                        { "id": "hs_img", "name": "Map", "frame": { "x": 100, "y": 140, "w": 400, "h": 300 }, "kind": { "type": "image", "src": "map.png", "alt": "Map" } },
                        { "id": "btn_submit", "name": "Submit", "frame": { "x": 1000, "y": 620, "w": 160, "h": 48 }, "kind": { "type": "button", "label": "Submit", "fill": "#2F6FEB" } }
                    ],
                    "triggers": [{ "when": { "event": "click", "object": "btn_submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "hotspot",
                        "prompt": "Pick regions",
                        "choices": [],
                        "hotspot_image": "hs_img",
                        "markers": 2,
                        "regions": [
                            { "id": "r1", "shape": "rect", "x": 120, "y": 160, "w": 80, "h": 80, "correct": true, "label": "North Zone" },
                            { "id": "r2", "shape": "rect", "x": 260, "y": 160, "w": 80, "h": 80, "correct": true, "label": "South Zone" }
                        ]
                    }
                },
                results_slide()
            ]
        }]
    }))
    .unwrap();
    let mut p_hs = Player::new(&c_hsc).unwrap();
    p_hs.handle(&Input::Start);
    let fl_hs = coursecraft_render::build_list(&p_hs, true, true, false);
    assert!(fl_hs.contains(&FocusTarget::HotspotChoice("r1".into())));
    assert!(fl_hs.contains(&FocusTarget::HotspotChoice("r2".into())));
    let ctx_hs = egui::Context::default();
    let mut frame_hs = PlayerFrame::new();
    let mut view_hs = SlideView::new();
    let _ = run_frame_events(&ctx_hs, &mut frame_hs, &mut view_hs, &p_hs, vec![], 0.1);
    // Activate keyboard mode (focus r1), press Space, Tab to r2, press Space
    let _ = run_frame_events(
        &ctx_hs,
        &mut frame_hs,
        &mut view_hs,
        &p_hs,
        vec![key_event(Key::Tab, false)],
        0.2,
    );
    let in1 = run_frame_events(
        &ctx_hs,
        &mut frame_hs,
        &mut view_hs,
        &p_hs,
        vec![key_event(Key::Space, false)],
        0.3,
    );
    for inp in in1 {
        p_hs.handle(&inp);
    }
    let _ = run_frame_events(
        &ctx_hs,
        &mut frame_hs,
        &mut view_hs,
        &p_hs,
        vec![key_event(Key::Tab, false)],
        0.4,
    );
    let in2 = run_frame_events(
        &ctx_hs,
        &mut frame_hs,
        &mut view_hs,
        &p_hs,
        vec![key_event(Key::Space, false)],
        0.5,
    );
    for inp in in2 {
        p_hs.handle(&inp);
    }
    assert_eq!(p_hs.state().hotspot_markers.len(), 2);
    // Submit and enter review -> check HotspotChoice nodes in review!
    p_hs.handle(&Input::Click {
        object: "btn_submit".into(),
    });
    p_hs.handle(&Input::Jump {
        slide: "res".into(),
    });
    p_hs.handle(&Input::Click {
        object: "btn_rev".into(),
    });
    let items_rev = compose(&p_hs);
    let tree_rev = build_access_tree(&p_hs, &PlayerFrame::new(), &items_rev, true, true);
    let hsc_rev: Vec<&coursecraft_render::AccessNode> = tree_rev
        .nodes
        .iter()
        .filter(|n| n.key.starts_with("hotspot-choice:"))
        .collect();
    println!("HOTSPOT_CHOICE REVIEW NODES: {hsc_rev:?}");
    if hsc_rev.iter().any(|n| !n.disabled) {
        bugs.push(format!(
            "HOTSPOT_CHOICE_REVIEW_NOT_DISABLED: labelled HotspotChoice access nodes have disabled=false in review mode!"
        ));
    }

    // 4. WordBank with word_bank_reuse: true -> check focus & access tree after placing word 0 in blank 0!
    let c_wbr: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "wb-reuse-render",
        "title": "WB Reuse",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [make_question_slide("word_bank", "s_wbr", json!({
                "word_bank_text": "{go} and {go}.",
                "word_bank_distractors": ["stop"],
                "word_bank_reuse": true
            }))]
        }]
    }))
    .unwrap();
    let mut p_wbr = Player::new(&c_wbr).unwrap();
    p_wbr.handle(&Input::Start);
    p_wbr.handle(&Input::WordBankPlaced {
        blank: 0,
        word: Some(0),
    });
    let fl_wbr = coursecraft_render::build_list(&p_wbr, true, true, false);
    let items_wbr = compose(&p_wbr);
    let tree_wbr = build_access_tree(&p_wbr, &PlayerFrame::new(), &items_wbr, true, true);
    let tt_wbr: Vec<FocusTarget> = tree_wbr
        .nodes
        .iter()
        .filter_map(|n| n.target.clone())
        .collect();
    assert!(
        fl_wbr.contains(&FocusTarget::WordBankWord(0)),
        "reusable word 0 disappeared from focus list after placing in blank 0"
    );
    if fl_wbr != tt_wbr {
        bugs.push(format!(
            "WB_REUSE_FOCUS_ACCESS_MISMATCH: {fl_wbr:?} != {tt_wbr:?}"
        ));
    }

    println!("RENDER_06 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in render_06:\n{}",
        bugs.join("\n")
    );
}
