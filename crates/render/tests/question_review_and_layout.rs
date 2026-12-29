//! Answer review, question layout, and multilingual review accessibility regression tests.

use std::collections::HashSet;

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use coursecraft_render::{
    AccessTree, DrawItem, PlayerFrame, ReviewMark, SlideView, Visual,
    adjust_question_prompt_layout, build_access_tree, compose, results_page,
};
use egui::{Pos2, RawInput, Rect, vec2};
use serde_json::{Value, json};

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn render_frame(
    player: &Player<'_>,
    size: egui::Vec2,
    whole_slides: bool,
) -> (
    egui::Context,
    PlayerFrame,
    SlideView,
    Vec<DrawItem>,
    AccessTree,
) {
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    frame.whole_slides = whole_slides;
    let mut view = SlideView::new();
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        ..Default::default()
    };
    for _ in 0..2 {
        ctx.run_ui(raw.clone(), |ui| {
            frame.show(ui, player, &mut view, None);
        })
        .drop_without_applying_deltas();
    }
    let items = view.last_items().to_vec();
    let settings = player.effective_player();
    let tree = build_access_tree(
        player,
        &frame,
        &items,
        settings.nav_available(),
        settings.menu_available(),
    );
    (ctx, frame, view, items, tree)
}

fn nav_buttons() -> Vec<Value> {
    vec![
        json!({ "id": "submit_btn", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 1000, "y": 640, "w": 110, "h": 44 } }),
        json!({ "id": "next_btn", "kind": { "type": "button", "label": "Continue" }, "frame": { "x": 1130, "y": 640, "w": 110, "h": 44 } }),
    ]
}

fn question_course(
    slide_obj: Value,
    question: Value,
    quiz: Value,
    player_settings: Value,
) -> Course {
    let text = json!({
        "schema_version": 1,
        "id": "review-q",
        "title": "Review",
        "slide_size": { "w": 1280, "h": 720 },
        "player": player_settings,
        "quiz": quiz,
        "variables": [
            { "name": "entry_var", "value": "" },
            { "name": "ff_picked", "value": false }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Question One",
                    "duration_ms": 5000,
                    "objects": slide_obj,
                    "question": question,
                    "triggers": [
                        { "when": { "event": "click", "object": "submit_btn" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "next_btn" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "res",
                    "title": "Results",
                    "duration_ms": 5000,
                    "objects": [
                        { "id": "rev_btn", "kind": { "type": "button", "label": "Review" }, "frame": { "x": 40, "y": 40, "w": 140, "h": 44 } }
                    ],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rev_btn" }, "action": { "action": "review_quiz" } }
                    ]
                }
            ]
        }]
    })
    .to_string();
    Course::from_json(&text).expect("valid course")
}

fn submit_and_review(player: &mut Player<'_>, inputs: &[Input]) {
    for input in inputs {
        player.handle(input);
    }
    player.handle(&Input::Click {
        object: "submit_btn".into(),
    });
    player.handle(&Input::Click {
        object: "next_btn".into(),
    });
    player.handle(&Input::Click {
        object: "rev_btn".into(),
    });
    assert!(player.is_reviewing());
    assert_eq!(player.current_slide().map(|s| s.id.as_str()), Some("q1"));
}

struct Case {
    name: &'static str,
    objects: Vec<Value>,
    question: Value,
    wrong_inputs: Vec<Input>,
    secret_answer: &'static str,
    reveals_right: bool,
    expected_correct_answer_lines: usize,
    expected_missed_marks: usize,
    expected_region_outlines: usize,
}

fn all_question_cases() -> Vec<Case> {
    let mut cases = Vec::new();
    cases.push(Case {
        name: "multiple_choice",
        objects: nav_buttons(),
        question: json!({
            "kind": "multiple_choice", "prompt": "Pick one", "points": 10, "attempts": 1,
            "choices": [
                { "id": "a", "text": "AlphaChoice", "correct": true },
                { "id": "b", "text": "BetaChoice" }
            ]
        }),
        wrong_inputs: vec![Input::SelectChoice { choice: "b".into() }],
        secret_answer: "Correct answer",
        reveals_right: true,
        expected_correct_answer_lines: 0,
        expected_missed_marks: 1,
        expected_region_outlines: 0,
    });
    {
        let mut objs = nav_buttons();
        objs.push(json!({ "id": "obj_a", "kind": { "type": "button", "label": "OptA" }, "frame": { "x": 80, "y": 160, "w": 220, "h": 60 } }));
        objs.push(json!({ "id": "obj_b", "kind": { "type": "button", "label": "OptB" }, "frame": { "x": 80, "y": 240, "w": 220, "h": 60 } }));
        cases.push(Case {
            name: "multiple_choice_object_backed",
            objects: objs,
            question: json!({
                "kind": "multiple_choice", "prompt": "Pick object", "points": 10, "attempts": 1,
                "choices": [
                    { "id": "a", "text": "OptA", "correct": true, "object": "obj_a" },
                    { "id": "b", "text": "OptB", "object": "obj_b" }
                ]
            }),
            wrong_inputs: vec![Input::SelectChoice { choice: "b".into() }],
            secret_answer: "Correct answer",
            reveals_right: true,
            expected_correct_answer_lines: 0,
            expected_missed_marks: 1,
            expected_region_outlines: 0,
        });
    }
    cases.push(Case {
        name: "multiple_response",
        objects: nav_buttons(),
        question: json!({
            "kind": "multiple_response", "prompt": "Pick all", "points": 10, "attempts": 1,
            "choices": [
                { "id": "a", "text": "Right1", "correct": true },
                { "id": "b", "text": "Wrong1" },
                { "id": "c", "text": "Right2", "correct": true }
            ]
        }),
        wrong_inputs: vec![
            Input::SelectChoice { choice: "a".into() },
            Input::SelectChoice { choice: "b".into() },
        ],
        secret_answer: "Correct answer",
        reveals_right: true,
        expected_correct_answer_lines: 0,
        expected_missed_marks: 1,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "true_false",
        objects: nav_buttons(),
        question: json!({
            "kind": "true_false", "prompt": "Statement?", "points": 10, "attempts": 1,
            "choices": [
                { "id": "true", "text": "True", "correct": true },
                { "id": "false", "text": "False" }
            ]
        }),
        wrong_inputs: vec![Input::SelectChoice {
            choice: "false".into(),
        }],
        secret_answer: "Correct answer",
        reveals_right: true,
        expected_correct_answer_lines: 0,
        expected_missed_marks: 1,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "fill_in",
        objects: nav_buttons(),
        question: json!({
            "kind": "fill_in", "prompt": "Capital of France?", "choices": [],
            "accepted": ["Paris"], "points": 10, "attempts": 1
        }),
        wrong_inputs: vec![Input::TextEntered {
            text: "Lyon".into(),
        }],
        secret_answer: "Paris",
        reveals_right: true,
        expected_correct_answer_lines: 1,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    {
        let mut objs = nav_buttons();
        objs.push(json!({
            "id": "entry_obj",
            "kind": { "type": "text_entry", "variable": "entry_var", "placeholder": "Type here" },
            "frame": { "x": 80, "y": 220, "w": 320, "h": 48 }
        }));
        cases.push(Case {
            name: "fill_in_bound",
            objects: objs,
            question: json!({
                "kind": "fill_in", "prompt": "Capital bound?", "choices": [],
                "input_object": "entry_obj",
                "accepted": ["Berlin"], "points": 10, "attempts": 1
            }),
            wrong_inputs: vec![Input::SetVariable {
                variable: "entry_var".into(),
                value: coursecraft_course::Value::Text("Munich".into()),
            }],
            secret_answer: "Berlin",
            reveals_right: true,
            expected_correct_answer_lines: 1,
            expected_missed_marks: 0,
            expected_region_outlines: 0,
        });
    }
    cases.push(Case {
        name: "numeric",
        objects: nav_buttons(),
        question: json!({
            "kind": "numeric", "prompt": "What is 6*7?", "choices": [],
            "numeric_answers": [{ "condition": "equal_to", "value": 42.0 }],
            "points": 10, "attempts": 1
        }),
        wrong_inputs: vec![Input::TextEntered { text: "99".into() }],
        secret_answer: "42",
        reveals_right: true,
        expected_correct_answer_lines: 1,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "word_bank",
        objects: nav_buttons(),
        question: json!({
            "kind": "word_bank", "prompt": "Fill the blank", "choices": [],
            "word_bank_text": "Water boils at {Hundred} degrees.",
            "word_bank_distractors": ["Zero"],
            "points": 10, "attempts": 1
        }),
        wrong_inputs: vec![Input::WordBankPlaced {
            blank: 0,
            word: Some(1),
        }],
        secret_answer: "Correct answer:",
        reveals_right: true,
        expected_correct_answer_lines: 1,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "sequence_reorder",
        objects: nav_buttons(),
        question: json!({
            "kind": "sequence", "prompt": "Order them", "points": 10, "attempts": 1,
            "choices": [
                { "id": "s1", "text": "First" },
                { "id": "s2", "text": "Second" },
                { "id": "s3", "text": "Third" }
            ]
        }),
        wrong_inputs: vec![Input::SequenceMoved {
            choice: "s1".into(),
            to: 2,
        }],
        secret_answer: "Correct answer:",
        reveals_right: true,
        expected_correct_answer_lines: 1,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "sequence_dropdowns",
        objects: nav_buttons(),
        question: json!({
            "kind": "sequence", "prompt": "Order dropdowns", "drop_downs": true, "points": 10, "attempts": 1,
            "choices": [
                { "id": "s1", "text": "DropFirst" },
                { "id": "s2", "text": "DropSecond" }
            ]
        }),
        wrong_inputs: vec![
            Input::MatchSelected {
                left: "s1".into(),
                right: Some("s2".into()),
            },
            Input::MatchSelected {
                left: "s2".into(),
                right: Some("s1".into()),
            },
        ],
        secret_answer: "Correct answer:",
        reveals_right: true,
        expected_correct_answer_lines: 2,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "matching",
        objects: nav_buttons(),
        question: json!({
            "kind": "matching", "prompt": "Match pairs", "choices": [], "points": 10, "attempts": 1,
            "pairs": [
                { "id": "p1", "left": "Earth", "right": "Planet" },
                { "id": "p2", "left": "Moon", "right": "Satellite" }
            ]
        }),
        wrong_inputs: vec![
            Input::MatchSelected {
                left: "p1".into(),
                right: Some("p2".into()),
            },
            Input::MatchSelected {
                left: "p2".into(),
                right: Some("p1".into()),
            },
        ],
        secret_answer: "Correct answer:",
        reveals_right: true,
        expected_correct_answer_lines: 2,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    {
        let mut objs = nav_buttons();
        objs.push(json!({
            "id": "hs_img",
            "kind": { "type": "image", "src": "media/pic.png", "alt": "Map" },
            "frame": { "x": 80, "y": 140, "w": 400, "h": 300 }
        }));
        cases.push(Case {
            name: "hotspot",
            objects: objs,
            question: json!({
                "kind": "hotspot", "prompt": "Find target", "choices": [],
                "hotspot_image": "hs_img", "points": 10, "attempts": 1,
                "regions": [
                    { "id": "r1", "shape": "rect", "x": 100, "y": 160, "w": 80, "h": 80, "correct": true, "label": "TargetZone" },
                    { "id": "r2", "shape": "ellipse", "x": 280, "y": 160, "w": 80, "h": 80, "correct": false, "label": "OtherZone" }
                ]
            }),
            wrong_inputs: vec![Input::HotspotClicked { x: 320.0, y: 200.0 }],
            secret_answer: "Correct answer",
            reveals_right: true,
            expected_correct_answer_lines: 0,
            expected_missed_marks: 0,
            expected_region_outlines: 1,
        });
    }
    for (name, prompt, prompt_obj) in [
        ("drag_drop", "Sort items", None),
        ("drag_drop_own_prompt", "", Some("p_txt")),
        ("drag_drop_blank_prompt", "", None),
    ] {
        let mut objs = nav_buttons();
        if let Some(pid) = prompt_obj {
            objs.push(json!({ "id": pid, "kind": { "type": "text", "text": "Sort items here" }, "frame": { "x": 80, "y": 40, "w": 500, "h": 50 } }));
        }
        objs.push(json!({ "id": "d1", "kind": { "type": "shape", "shape": "rectangle", "fill": "#DDEEFF", "text": { "text": "Apple" } }, "frame": { "x": 80, "y": 200, "w": 120, "h": 60 } }));
        objs.push(json!({ "id": "t1", "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEFFDD", "text": { "text": "FruitBin" } }, "frame": { "x": 380, "y": 200, "w": 160, "h": 80 } }));
        objs.push(json!({ "id": "t2", "kind": { "type": "shape", "shape": "rectangle", "fill": "#FFEEDD", "text": { "text": "VegBin" } }, "frame": { "x": 380, "y": 320, "w": 160, "h": 80 } }));
        let mut q = json!({
            "kind": "drag_drop", "prompt": prompt, "choices": [], "points": 10, "attempts": 1,
            "drag_items": [{ "item": "d1", "target": "t1" }],
            "drop_targets": ["t1", "t2"]
        });
        if let Some(pid) = prompt_obj {
            q["prompt_object"] = json!(pid);
        }
        cases.push(Case {
            name,
            objects: objs,
            question: q,
            wrong_inputs: vec![Input::DragDropped {
                item: "d1".into(),
                target: Some("t2".into()),
                x: 460.0,
                y: 360.0,
            }],
            secret_answer: "Apple \u{2192} FruitBin",
            reveals_right: true,
            expected_correct_answer_lines: 1,
            expected_missed_marks: 0,
            expected_region_outlines: 0,
        });
    }
    cases.push(Case {
        name: "likert",
        objects: nav_buttons(),
        question: json!({
            "kind": "likert", "prompt": "Rate this", "points": 0, "attempts": 1,
            "choices": [{ "id": "l1", "text": "Agree" }, { "id": "l2", "text": "Disagree" }]
        }),
        wrong_inputs: vec![Input::SelectChoice {
            choice: "l1".into(),
        }],
        secret_answer: "",
        reveals_right: false,
        expected_correct_answer_lines: 0,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "short_answer",
        objects: nav_buttons(),
        question: json!({
            "kind": "short_answer", "prompt": "Thoughts?", "choices": [], "points": 0, "attempts": 1
        }),
        wrong_inputs: vec![Input::TextEntered {
            text: "Good".into(),
        }],
        secret_answer: "",
        reveals_right: false,
        expected_correct_answer_lines: 0,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    cases.push(Case {
        name: "essay",
        objects: nav_buttons(),
        question: json!({
            "kind": "essay", "prompt": "Write an essay", "choices": [], "points": 0, "attempts": 1
        }),
        wrong_inputs: vec![Input::TextEntered {
            text: "Text".into(),
        }],
        secret_answer: "",
        reveals_right: false,
        expected_correct_answer_lines: 0,
        expected_missed_marks: 0,
        expected_region_outlines: 0,
    });
    {
        let mut objs = nav_buttons();
        objs.push(json!({ "id": "ff_obj", "kind": { "type": "button", "label": "PickMe" }, "frame": { "x": 80, "y": 200, "w": 160, "h": 60 } }));
        cases.push(Case {
            name: "freeform",
            objects: objs,
            question: json!({
                "kind": "freeform", "prompt": "Custom", "choices": [], "points": 10, "attempts": 1,
                "correct_when": { "compare": { "variable": "ff_picked", "op": "eq", "value": true } }
            }),
            wrong_inputs: vec![],
            secret_answer: "",
            reveals_right: false,
            expected_correct_answer_lines: 0,
            expected_missed_marks: 0,
            expected_region_outlines: 0,
        });
    }
    cases
}

fn count_review_visuals(items: &[DrawItem]) -> (usize, usize, usize) {
    let mut correct_lines = 0;
    let mut missed_marks = 0;
    let mut outlines = 0;
    for item in items {
        if item.mark == Some(ReviewMark::MissedCorrect) {
            missed_marks += 1;
        }
        match &item.visual {
            Visual::CorrectAnswer { .. } => correct_lines += 1,
            Visual::RegionOutline { .. } => outlines += 1,
            Visual::ChoiceRow { mark, .. }
            | Visual::FillIn { mark, .. }
            | Visual::SequenceRow { mark, .. }
            | Visual::WordBankBlank { mark, .. }
            | Visual::MatchRow { mark, .. }
                if *mark == Some(ReviewMark::MissedCorrect) =>
            {
                missed_marks += 1;
            }
            _ => {}
        }
    }
    (correct_lines, missed_marks, outlines)
}

fn check_no_duplicate_keys(label: &str, tree: &AccessTree, failures: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for node in &tree.nodes {
        if !seen.insert(&node.key) {
            failures.push(format!("{label}: duplicate key {:?}", node.key));
        }
    }
}

fn tree_answer_hits(tree: &AccessTree, needle: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for n in &tree.nodes {
        if n.key.starts_with("correct-answer:") {
            hits.push(format!("key={} label={:?}", n.key, n.label));
            continue;
        }
        if !needle.is_empty()
            && (n.label.contains(needle)
                || n.value.as_deref().is_some_and(|v| v.contains(needle))
                || n.hint.as_deref().is_some_and(|h| h.contains(needle)))
        {
            hits.push(format!("key={} label={:?}", n.key, n.label));
        }
        if n.value.as_deref() == Some("Correct answer")
            || n.hint.as_deref() == Some("Correct answer")
        {
            hits.push(format!("missed mark on {}", n.key));
        }
    }
    hits
}

#[test]
fn review_shows_and_hides_right_answers_across_all_question_kinds_on_slide_phone_and_access() {
    let mut failures = Vec::new();
    for case in all_question_cases() {
        for hide in [true, false] {
            let course = question_course(
                Value::Array(case.objects.clone()),
                case.question.clone(),
                json!({ "passing_percent": 50, "review_hide_correct": hide }),
                json!({ "phone_layout": "column" }),
            );
            let mut player = started(&course);
            submit_and_review(&mut player, &case.wrong_inputs);

            let (_, _, _, slide_items, slide_tree) =
                render_frame(&player, vec2(1280.0, 760.0), true);
            check_no_duplicate_keys(
                &format!("{}/slide/hide={hide}", case.name),
                &slide_tree,
                &mut failures,
            );
            let (s_lines, s_missed, s_outlines) = count_review_visuals(&slide_items);

            let (_, _, view_phone, phone_items, phone_tree) =
                render_frame(&player, vec2(390.0, 844.0), false);
            let in_col = view_phone.phone_stage().is_some();
            check_no_duplicate_keys(
                &format!("{}/phone(col={in_col})/hide={hide}", case.name),
                &phone_tree,
                &mut failures,
            );
            let (p_lines, p_missed, p_outlines) = count_review_visuals(&phone_items);
            let page = results_page(&player, None, "28 Dec");

            if hide {
                if s_lines != 0 || s_missed != 0 || s_outlines != 0 {
                    failures.push(format!("{}/slide/hide=true leaked visuals", case.name));
                }
                if p_lines != 0 || p_missed != 0 || p_outlines != 0 {
                    failures.push(format!("{}/phone/hide=true leaked visuals", case.name));
                }
                if !tree_answer_hits(&slide_tree, case.secret_answer).is_empty() {
                    failures.push(format!("{}/slide_tree/hide=true leaked", case.name));
                }
                if !tree_answer_hits(&phone_tree, case.secret_answer).is_empty() {
                    failures.push(format!("{}/phone_tree/hide=true leaked", case.name));
                }
                if page.contains("Correct answer:") {
                    failures.push(format!("{}/results_page/hide=true leaked", case.name));
                }
            } else {
                if s_lines != case.expected_correct_answer_lines
                    || p_lines != case.expected_correct_answer_lines
                {
                    failures.push(format!(
                        "{}/hide=false expected {} CorrectAnswer lines (slide={s_lines}, phone={p_lines})",
                        case.name, case.expected_correct_answer_lines
                    ));
                }
                if s_missed != case.expected_missed_marks || p_missed != case.expected_missed_marks
                {
                    failures.push(format!(
                        "{}/hide=false expected {} MissedCorrect marks (slide={s_missed}, phone={p_missed})",
                        case.name, case.expected_missed_marks
                    ));
                }
                if s_outlines != case.expected_region_outlines
                    || p_outlines != case.expected_region_outlines
                {
                    failures.push(format!(
                        "{}/hide=false expected {} RegionOutline items (slide={s_outlines}, phone={p_outlines})",
                        case.name, case.expected_region_outlines
                    ));
                }
                if case.reveals_right {
                    if tree_answer_hits(&slide_tree, case.secret_answer).is_empty() {
                        failures.push(format!(
                            "{}/slide_tree/hide=false missing answer",
                            case.name
                        ));
                    }
                    if tree_answer_hits(&phone_tree, case.secret_answer).is_empty() {
                        failures.push(format!(
                            "{}/phone_tree/hide=false missing answer",
                            case.name
                        ));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "failures:\n{}", failures.join("\n"));
}

#[test]
fn bound_fill_in_exposes_correct_and_incorrect_review_marks_in_accessibility_tree() {
    for (typed, expected_mark) in [("Lyon", "Incorrect"), ("Paris", "Correct")] {
        let mut objs = nav_buttons();
        objs.push(json!({
            "id": "entry_obj",
            "kind": { "type": "text_entry", "variable": "entry_var", "placeholder": "Type" },
            "frame": { "x": 80, "y": 220, "w": 320, "h": 48 }
        }));
        let course = question_course(
            Value::Array(objs),
            json!({
                "kind": "fill_in", "prompt": "Capital?", "choices": [],
                "input_object": "entry_obj", "accepted": ["Paris"], "points": 10, "attempts": 1
            }),
            json!({ "passing_percent": 50, "review_hide_correct": true }),
            json!({}),
        );
        let mut player = started(&course);
        submit_and_review(
            &mut player,
            &[Input::SetVariable {
                variable: "entry_var".into(),
                value: coursecraft_course::Value::Text(typed.into()),
            }],
        );
        let (_, _, _, _, tree) = render_frame(&player, vec2(1280.0, 760.0), true);
        let entry_node = tree
            .nodes
            .iter()
            .find(|n| n.key == "object:q1:entry_obj")
            .expect("bound fill-in text_entry node");
        assert_eq!(entry_node.hint.as_deref(), Some(expected_mark));
        assert_eq!(entry_node.value.as_deref(), Some(typed));
    }
}

#[test]
fn review_banner_excludes_skip_in_review_slides() {
    let text = json!({
        "schema_version": 1,
        "id": "rev-skip",
        "title": "Review Skip",
        "slide_size": { "w": 1280, "h": 720 },
        "quiz": { "passing_percent": 50 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q_skipped",
                    "title": "Skipped Q",
                    "duration_ms": 5000,
                    "player": { "skip_in_review": true },
                    "objects": nav_buttons(),
                    "question": {
                        "kind": "multiple_choice", "prompt": "Skip me?", "points": 10, "attempts": 1,
                        "choices": [{ "id": "a", "text": "Yes", "correct": true }, { "id": "b", "text": "No" }]
                    },
                    "triggers": [
                        { "when": { "event": "click", "object": "submit_btn" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "next_btn" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "q_shown",
                    "title": "Shown Q",
                    "duration_ms": 5000,
                    "objects": nav_buttons(),
                    "question": {
                        "kind": "multiple_choice", "prompt": "Shown?", "points": 10, "attempts": 1,
                        "choices": [{ "id": "a", "text": "Yes", "correct": true }, { "id": "b", "text": "No" }]
                    },
                    "triggers": [
                        { "when": { "event": "click", "object": "submit_btn" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "next_btn" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "res",
                    "title": "Results",
                    "duration_ms": 5000,
                    "objects": [
                        { "id": "rev_btn", "kind": { "type": "button", "label": "Review" }, "frame": { "x": 40, "y": 40, "w": 140, "h": 44 } }
                    ],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rev_btn" }, "action": { "action": "review_quiz" } }
                    ]
                }
            ]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("valid course");
    let mut player = started(&course);
    for _ in 0..2 {
        player.handle(&Input::SelectChoice { choice: "a".into() });
        player.handle(&Input::Click {
            object: "submit_btn".into(),
        });
        player.handle(&Input::Click {
            object: "next_btn".into(),
        });
    }
    player.handle(&Input::Click {
        object: "rev_btn".into(),
    });
    assert!(player.is_reviewing());
    assert_eq!(player.reviewed_slides().len(), 1);
    assert_eq!(
        player.current_slide().map(|s| s.id.as_str()),
        Some("q_shown")
    );

    let (_, _, _, _, tree) = render_frame(&player, vec2(1280.0, 760.0), true);
    let rev = tree
        .nodes
        .iter()
        .find(|n| n.key == "review")
        .expect("review banner node");
    assert!(
        rev.label.contains("Question 1 of 1"),
        "skipped slide must not be counted in review banner, got: {:?}",
        rev.label
    );
}

#[test]
fn matching_and_dropdown_sequence_with_long_prompt_keep_full_rows_when_right_answers_hidden() {
    let long_prompt = "This is a long question prompt that wraps across multiple lines so prompt growth triggers row re-layout on the slide. Adding extra text ensures it exceeds the default prompt height and shifts the rows downward.";
    let measure = |question: Value, hide: bool, wrong_inputs: &[Input]| {
        let text = json!({
            "schema_version": 1,
            "id": "match-room",
            "title": "Match Room",
            "slide_size": { "w": 800, "h": 600 },
            "quiz": { "passing_percent": 50, "review_hide_correct": hide },
            "scenes": [{
                "id": "sc",
                "title": "Scene",
                "slides": [
                    {
                        "id": "q1",
                        "title": "Q1",
                        "duration_ms": 5000,
                        "objects": [
                            { "id": "sub", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 600, "y": 540, "w": 90, "h": 40 } },
                            { "id": "nxt", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 700, "y": 540, "w": 90, "h": 40 } }
                        ],
                        "question": question,
                        "triggers": [
                            { "when": { "event": "click", "object": "sub" }, "action": { "action": "submit_question" } },
                            { "when": { "event": "click", "object": "nxt" }, "action": { "action": "jump_to_slide", "target": "next" } }
                        ]
                    },
                    {
                        "id": "res",
                        "title": "Results",
                        "duration_ms": 5000,
                        "objects": [{ "id": "rev", "kind": { "type": "button", "label": "Review" }, "frame": { "x": 40, "y": 40, "w": 120, "h": 40 } }],
                        "triggers": [
                            { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                            { "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }
                        ]
                    }
                ]
            }]
        })
        .to_string();
        let c = Course::from_json(&text).expect("course");
        let mut p = started(&c);
        for inp in wrong_inputs {
            p.handle(inp);
        }
        p.handle(&Input::Click {
            object: "sub".into(),
        });
        p.handle(&Input::Click {
            object: "nxt".into(),
        });
        p.handle(&Input::Click {
            object: "rev".into(),
        });
        let ctx = egui::Context::default();
        ctx.run_ui(RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let mut items = compose(&p);
        let slide = p.current_slide().expect("slide");
        adjust_question_prompt_layout(&ctx, &mut items, slide, Some(&c.theme), c.slide_size);
        items
            .iter()
            .find_map(|i| matches!(i.visual, Visual::MatchRow { .. }).then_some(i.rect))
            .expect("match row")
    };

    let wrong_pairs = [
        Input::MatchSelected {
            left: "p1".into(),
            right: Some("p2".into()),
        },
        Input::MatchSelected {
            left: "p2".into(),
            right: Some("p1".into()),
        },
        Input::MatchSelected {
            left: "p3".into(),
            right: Some("p4".into()),
        },
        Input::MatchSelected {
            left: "p4".into(),
            right: Some("p3".into()),
        },
        Input::MatchSelected {
            left: "p5".into(),
            right: Some("p6".into()),
        },
        Input::MatchSelected {
            left: "p6".into(),
            right: Some("p5".into()),
        },
    ];
    let matching_q = json!({
        "kind": "matching", "prompt": long_prompt, "choices": [], "points": 10, "attempts": 1,
        "pairs": [
            { "id": "p1", "left": "A", "right": "1" },
            { "id": "p2", "left": "B", "right": "2" },
            { "id": "p3", "left": "C", "right": "3" },
            { "id": "p4", "left": "D", "right": "4" },
            { "id": "p5", "left": "E", "right": "5" },
            { "id": "p6", "left": "F", "right": "6" }
        ]
    });
    let hidden_match = measure(matching_q.clone(), true, &wrong_pairs);
    let shown_match = measure(matching_q, false, &wrong_pairs);
    assert!(
        hidden_match.width() > shown_match.width() + 10.0
            || hidden_match.height() > shown_match.height() + 5.0,
        "matching with hidden right answers must keep full row size: hidden={hidden_match:?} shown={shown_match:?}"
    );

    let dropdown_seq_q = json!({
        "kind": "sequence", "prompt": long_prompt, "drop_downs": true, "points": 10, "attempts": 1,
        "choices": [
            { "id": "p1", "text": "One" },
            { "id": "p2", "text": "Two" },
            { "id": "p3", "text": "Three" },
            { "id": "p4", "text": "Four" },
            { "id": "p5", "text": "Five" },
            { "id": "p6", "text": "Six" }
        ]
    });
    let hidden_seq = measure(dropdown_seq_q.clone(), true, &wrong_pairs);
    let shown_seq = measure(dropdown_seq_q, false, &wrong_pairs);
    assert!(
        hidden_seq.width() > shown_seq.width() + 10.0
            || hidden_seq.height() > shown_seq.height() + 5.0,
        "drop-down sequence with hidden right answers must keep full row size: hidden={hidden_seq:?} shown={shown_seq:?}"
    );
}

#[test]
fn multilingual_sequence_review_rows_carry_slide_language_and_separate_mark() {
    let text = json!({
        "schema_version": 1,
        "id": "ml-seq",
        "title": "Multi",
        "language": "en",
        "quiz": { "passing_percent": 50 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Question",
                    "duration_ms": 5000,
                    "objects": [
                        { "id": "sub", "kind": { "type": "button", "label": "Valider" }, "frame": { "x": 900, "y": 600, "w": 120, "h": 44 } },
                        { "id": "nxt", "kind": { "type": "button", "label": "Suite" }, "frame": { "x": 1040, "y": 600, "w": 120, "h": 44 } }
                    ],
                    "question": {
                        "kind": "sequence", "prompt": "Ordonnez", "points": 10, "attempts": 1,
                        "choices": [
                            { "id": "c1", "text": "Premier" },
                            { "id": "c2", "text": "Deuxième" }
                        ]
                    },
                    "triggers": [
                        { "when": { "event": "click", "object": "sub" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "nxt" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "res",
                    "title": "Résultats",
                    "duration_ms": 5000,
                    "objects": [{ "id": "rev", "kind": { "type": "button", "label": "Revoir" }, "frame": { "x": 40, "y": 40, "w": 140, "h": 44 } }],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }
                    ]
                }
            ]
        }]
    })
    .to_string();
    let mut course = Course::from_json(&text).expect("ml course");
    course.shown = Some(coursecraft_course::ShownLanguage {
        tag: "en".into(),
        slides: "fr".into(),
        captions: "en".into(),
    });
    let mut player = started(&course);
    player.handle(&Input::SequenceMoved {
        choice: "c1".into(),
        to: 1,
    });
    player.handle(&Input::Click {
        object: "sub".into(),
    });
    player.handle(&Input::Click {
        object: "nxt".into(),
    });
    player.handle(&Input::Click {
        object: "rev".into(),
    });

    let (_, _, _, _, tree) = render_frame(&player, vec2(1280.0, 720.0), true);
    let prompt = tree
        .nodes
        .iter()
        .find(|n| n.key == "prompt:q1")
        .expect("prompt");
    assert_eq!(prompt.lang.as_deref(), Some("fr"));
    let seq_row = tree
        .nodes
        .iter()
        .find(|n| n.key == "sequence-row:q1:c2")
        .expect("sequence row");
    assert_eq!(seq_row.lang.as_deref(), Some("fr"));
    assert_eq!(seq_row.label, "1. Deuxième");
    assert_eq!(seq_row.value.as_deref(), Some("Incorrect"));
}

#[test]
fn multi_quiz_review_hide_correct_isolates_per_quiz_settings() {
    let text = json!({
        "schema_version": 1,
        "id": "multi-quiz-hide",
        "title": "Multi Quiz",
        "quizzes": [
            { "id": "qz_hide", "title": "Hidden Quiz", "slide": "res_hide", "questions": ["q_hide"], "settings": { "passing_percent": 50, "review_hide_correct": true } },
            { "id": "qz_show", "title": "Shown Quiz", "slide": "res_show", "questions": ["q_show"], "settings": { "passing_percent": 50, "review_hide_correct": false } }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q_hide", "title": "Q Hide", "duration_ms": 5000,
                    "objects": [
                        { "id": "s1", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 900, "y": 600, "w": 100, "h": 40 } },
                        { "id": "n1", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 1020, "y": 600, "w": 100, "h": 40 } }
                    ],
                    "question": {
                        "kind": "multiple_choice", "prompt": "Hidden?", "points": 10, "attempts": 1,
                        "choices": [{ "id": "a", "text": "RightH", "correct": true }, { "id": "b", "text": "WrongH" }]
                    },
                    "triggers": [
                        { "when": { "event": "click", "object": "s1" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "n1" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "res_hide", "title": "Res Hide", "duration_ms": 5000,
                    "objects": [
                        { "id": "rh", "kind": { "type": "button", "label": "Review H" }, "frame": { "x": 40, "y": 40, "w": 120, "h": 40 } },
                        { "id": "go", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 200, "y": 40, "w": 120, "h": 40 } }
                    ],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rh" }, "action": { "action": "review_quiz" } },
                        { "when": { "event": "click", "object": "go" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "q_show", "title": "Q Show", "duration_ms": 5000,
                    "objects": [
                        { "id": "s2", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 900, "y": 600, "w": 100, "h": 40 } },
                        { "id": "n2", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 1020, "y": 600, "w": 100, "h": 40 } }
                    ],
                    "question": {
                        "kind": "multiple_choice", "prompt": "Shown?", "points": 10, "attempts": 1,
                        "choices": [{ "id": "a", "text": "RightS", "correct": true }, { "id": "b", "text": "WrongS" }]
                    },
                    "triggers": [
                        { "when": { "event": "click", "object": "s2" }, "action": { "action": "submit_question" } },
                        { "when": { "event": "click", "object": "n2" }, "action": { "action": "jump_to_slide", "target": "next" } }
                    ]
                },
                {
                    "id": "res_show", "title": "Res Show", "duration_ms": 5000,
                    "objects": [{ "id": "rs", "kind": { "type": "button", "label": "Review S" }, "frame": { "x": 40, "y": 40, "w": 120, "h": 40 } }],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rs" }, "action": { "action": "review_quiz" } }
                    ]
                }
            ]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("multi-quiz course");
    let mut player = started(&course);
    player.handle(&Input::SelectChoice { choice: "b".into() });
    player.handle(&Input::Click {
        object: "s1".into(),
    });
    player.handle(&Input::Click {
        object: "n1".into(),
    });
    player.handle(&Input::Click {
        object: "rh".into(),
    });
    assert!(!player.review_shows_correct());
    assert!(!compose(&player).iter().any(|i| matches!(
        i.visual,
        Visual::ChoiceRow {
            mark: Some(ReviewMark::MissedCorrect),
            ..
        }
    )));
    player.handle(&Input::ExitReview);
    player.handle(&Input::Click {
        object: "go".into(),
    });
    player.handle(&Input::SelectChoice { choice: "b".into() });
    player.handle(&Input::Click {
        object: "s2".into(),
    });
    player.handle(&Input::Click {
        object: "n2".into(),
    });
    player.handle(&Input::Click {
        object: "rs".into(),
    });
    assert!(player.review_shows_correct());
    assert_eq!(
        compose(&player)
            .iter()
            .filter(|i| matches!(
                i.visual,
                Visual::ChoiceRow {
                    mark: Some(ReviewMark::MissedCorrect),
                    ..
                }
            ))
            .count(),
        1
    );
}

#[test]
fn review_bar_placement_avoids_chrome_and_slide_across_layouts() {
    let mut failures = Vec::new();
    for (label, layout, show_bar) in [
        ("classic", "classic", true),
        ("sidebar", "sidebar", true),
        ("sidebar_right", "sidebar_right", true),
        ("top_bar", "top_bar", true),
        ("no_bar", "classic", false),
    ] {
        for mode in ["dark", "light"] {
            for (win_name, size, whole) in [
                ("desktop", vec2(1280.0, 760.0), true),
                ("phone", vec2(390.0, 844.0), false),
            ] {
                let text = json!({
                    "schema_version": 1,
                    "id": "rev-layout",
                    "title": "Review Layout",
                    "slide_size": { "w": 1280, "h": 720 },
                    "theme": { "player": { "mode": mode } },
                    "player": {
                        "layout": layout,
                        "show_bar": show_bar,
                        "phone_layout": "column"
                    },
                    "quiz": { "passing_percent": 50 },
                    "scenes": [{
                        "id": "sc",
                        "title": "Scene",
                        "slides": [
                            {
                                "id": "q1",
                                "title": "Q1",
                                "duration_ms": 5000,
                                "objects": nav_buttons(),
                                "question": {
                                    "kind": "multiple_choice", "prompt": "Pick?", "points": 10, "attempts": 1,
                                    "choices": [{ "id": "a", "text": "Yes", "correct": true }, { "id": "b", "text": "No" }]
                                },
                                "triggers": [
                                    { "when": { "event": "click", "object": "submit_btn" }, "action": { "action": "submit_question" } },
                                    { "when": { "event": "click", "object": "next_btn" }, "action": { "action": "jump_to_slide", "target": "next" } }
                                ]
                            },
                            {
                                "id": "res",
                                "title": "Results",
                                "duration_ms": 5000,
                                "objects": [
                                    { "id": "rev_btn", "kind": { "type": "button", "label": "Review" }, "frame": { "x": 40, "y": 40, "w": 140, "h": 44 } }
                                ],
                                "triggers": [
                                    { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                                    { "when": { "event": "click", "object": "rev_btn" }, "action": { "action": "review_quiz" } }
                                ]
                            }
                        ]
                    }]
                })
                .to_string();
                let course = Course::from_json(&text).expect("valid course");
                let mut player = started(&course);
                submit_and_review(&mut player, &[Input::SelectChoice { choice: "b".into() }]);
                let (_, frame, _, _, tree) = render_frame(&player, size, whole);
                let tag = format!("{label}/{mode}/{win_name}");
                let Some(rev) = frame.review_rect() else {
                    failures.push(format!("{tag}: missing review_rect"));
                    continue;
                };
                if let Some(slide_rect) = frame.slide_rect()
                    && rev.intersects(slide_rect)
                    && rev.intersect(slide_rect).height() > 0.5
                {
                    failures.push(format!("{tag}: review_rect overlaps slide_rect"));
                }
                if (label == "sidebar" || label == "sidebar_right")
                    && win_name == "desktop"
                    && let Some(drawer) = frame.drawer_rect()
                    && rev.intersects(drawer)
                    && rev.intersect(drawer).width() > 0.5
                {
                    failures.push(format!("{tag}: review_rect overlaps docked sidebar"));
                }
                if layout == "top_bar" && rev.top() < 30.0 {
                    failures.push(format!("{tag}: review_rect overlaps top bar"));
                }
                check_no_duplicate_keys(&tag, &tree, &mut failures);
            }
        }
    }
    assert!(failures.is_empty(), "failures:\n{}", failures.join("\n"));
}
