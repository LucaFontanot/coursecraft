//! Review, dark themes, focus stops and narrow layouts of questions.

#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::useless_format
)]

use coursecraft_course::{Course, Severity};
use coursecraft_logic::{Input, Player};
use coursecraft_render::{
    PlayerFrame, SlideView, Visual, adjust_question_prompt_layout, build_access_tree, compose,
};
use egui::{Color32, RawInput, Rect, pos2, vec2};
use serde_json::{Value as Json, json};

fn load(val: Json) -> Course {
    let c: Course = serde_json::from_value(val).expect("parse course");
    let errs: Vec<_> = c
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "course invalid: {errs:?}");
    c
}

fn run_frame_shapes(
    ctx: &egui::Context,
    screen: Rect,
    player: &Player<'_>,
    view: &mut SlideView,
    frame: &mut PlayerFrame,
) -> Vec<egui::epaint::ClippedShape> {
    let raw = RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let _ = frame.show(ui, player, view, None);
            });
    });
    out.textures_delta.clear();
    out.shapes
}

fn collect_text_colors(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, Color32, Rect)> {
    let mut out = Vec::new();
    fn visit(shape: &egui::epaint::Shape, out: &mut Vec<(String, Color32, Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let text = t.galley.text().to_owned();
                let color = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.color)
                    .unwrap_or(t.fallback_color);
                let rect = t.galley.rect.translate(t.pos.to_vec2());
                out.push((text, color, rect));
            }
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    visit(s, out);
                }
            }
            _ => {}
        }
    }
    for cs in shapes {
        visit(&cs.shape, &mut out);
    }
    out
}

#[test]
fn render_01_dark_theme_live_widgets_still_draw_light_text_on_light_box() {
    // R1 Finding 1 regression check: paint_answer_visual was fixed with legible_ink,
    // but show_question_widgets (show_fill_in, show_matching) and show_text_entry_widgets
    // in view.rs still pass raw theme.text (#F4F5F0) into egui::TextEdit / ComboBox on a
    // light resting fill (#F7F8FA / #FFFFFF)!
    let c = load(json!({
        "schema_version": 1,
        "id": "dark-widgets",
        "title": "Dark Widgets",
        "theme": {
            "accent": "#E8FF47",
            "background": "#101216",
            "text": "#F4F5F0",
            "font": "Inter"
        },
        "variables": [{ "name": "bound_v", "value": "TypedBound" }],
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s_fill",
                    "title": "Fill",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "Type answer",
                        "choices": [],
                        "points": 10,
                        "accepted": ["Paris"]
                    }
                },
                {
                    "id": "s_match",
                    "title": "Match",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "matching",
                        "prompt": "Match",
                        "choices": [],
                        "points": 10,
                        "pairs": [
                            { "id": "p1", "left": "LeftAlpha", "right": "RightAlpha" },
                            { "id": "p2", "left": "LeftBeta", "right": "RightBeta" }
                        ]
                    }
                },
                {
                    "id": "s_bound",
                    "title": "Bound",
                    "objects": [{
                        "id": "entry1",
                        "name": "Entry",
                        "kind": { "type": "text_entry", "variable": "bound_v" },
                        "frame": { "x": 80, "y": 160, "w": 400, "h": 48 }
                    }],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "Bound fill",
                        "choices": [],
                        "points": 10,
                        "accepted": ["Paris"],
                        "input_object": "entry1"
                    }
                }
            ]
        }]
    }));
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::TextEntered {
        text: "ParisTyped".into(),
    });
    let mut view = SlideView::default();
    let mut frame = PlayerFrame::default();
    let shapes = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let fill_texts = collect_text_colors(&shapes);
    let fill_color = fill_texts
        .iter()
        .find(|(t, _, _)| t.contains("ParisTyped"))
        .map(|(_, c, _)| *c);
    println!("DARK_THEME_LIVE_FILL_IN_TEXT_COLOR: {fill_color:?}");

    // Matching live dropdown widget
    p.handle(&Input::Next);
    p.handle(&Input::MatchSelected {
        left: "p1".into(),
        right: Some("p1".into()),
    });
    let shapes_m = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let match_texts = collect_text_colors(&shapes_m);
    let match_color = match_texts
        .iter()
        .find(|(t, _, _)| t.contains("Choose"))
        .map(|(_, c, _)| *c);
    println!("DARK_THEME_LIVE_MATCHING_COMBO_COLOR: {match_color:?}");

    // Bound TextEntry live widget
    p.handle(&Input::Next);
    let shapes_b = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let bound_texts = collect_text_colors(&shapes_b);
    let bound_color = bound_texts
        .iter()
        .find(|(t, _, _)| t.contains("TypedBound"))
        .map(|(_, c, _)| *c);
    println!("DARK_THEME_LIVE_BOUND_TEXT_ENTRY_COLOR: {bound_color:?}");

    let is_near_white =
        |c: Option<Color32>| c.is_some_and(|c| c.r() > 220 && c.g() > 220 && c.b() > 220);
    assert!(
        !is_near_white(fill_color) && !is_near_white(match_color) && !is_near_white(bound_color),
        "Dark theme live widgets still paint near-white text on light boxes! fill={fill_color:?}, match={match_color:?}, bound={bound_color:?}"
    );
}

#[test]
fn render_02_keyboard_objects_duplicates_and_disabled_access_nodes() {
    // 1. DragDrop item with "selected" or "visited" state in Review AND Locked:
    //    is_control_object() returns false when question_locked() for DragDrop,
    //    so keyboard_objects() causes DragItem to appear TWICE in Focus/AccessTree during Review
    //    (once as disabled DragItem, once as ENABLED Object), and as an active stop when Locked!
    // 2. Freeform option with "selected" state in Review AND Locked:
    //    remains enabled (disabled=false) interactive focus stop!
    // 3. Bound FillIn input_object when Locked AND in Review:
    //    goes through content_node -> disabled=false and loses review mark!
    let c = load(json!({
        "schema_version": 1,
        "id": "kb-dup",
        "title": "KB Dup",
        "variables": [{ "name": "v_in", "value": "" }],
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s_dd",
                    "title": "DD",
                    "objects": [
                        {
                            "id": "d1",
                            "name": "Card One",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 80, "y": 160, "w": 120, "h": 50 },
                            "states": [{ "name": "visited", "fill": "#999999" }]
                        },
                        {
                            "id": "t1",
                            "name": "Slot One",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                            "frame": { "x": 400, "y": 160, "w": 120, "h": 50 }
                        }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop",
                        "prompt": "Drag",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "drag_items": [{ "item": "d1", "target": "t1" }],
                        "drop_targets": ["t1"]
                    }
                },
                {
                    "id": "s_ff",
                    "title": "FF",
                    "objects": [{
                        "id": "opt1",
                        "name": "Choice One",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 120, "h": 50 },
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
                    "id": "s_bound",
                    "title": "Bound",
                    "objects": [{
                        "id": "entry1",
                        "name": "Answer Box",
                        "kind": { "type": "text_entry", "variable": "v_in" },
                        "frame": { "x": 80, "y": 160, "w": 300, "h": 48 }
                    }],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "Type",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "accepted": ["Paris"],
                        "input_object": "entry1"
                    }
                },
                {
                    "id": "s_res",
                    "title": "Results",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let ctx = egui::Context::default();
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    // Answer DD
    p.handle(&Input::DragDropped {
        item: "d1".into(),
        target: Some("t1".into()),
        x: 400.0,
        y: 160.0,
    });
    p.handle(&Input::Submit);
    // Check locked DD access tree
    let mut view = SlideView::default();
    let mut frame = PlayerFrame::default();
    let _ = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let tree_dd_locked = build_access_tree(&p, &frame, view.last_items(), true, true);
    let dd_locked_nodes: Vec<_> = tree_dd_locked
        .nodes
        .iter()
        .filter(|n| n.key.contains("d1"))
        .map(|n| (n.key.clone(), n.role, n.disabled, n.target.clone()))
        .collect();
    println!("DD_LOCKED_NODES_FOR_D1: {dd_locked_nodes:?}");

    // Answer FF
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "opt1".into(),
    });
    p.handle(&Input::Submit);
    let _ = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let tree_ff_locked = build_access_tree(&p, &frame, view.last_items(), true, true);
    let ff_locked_nodes: Vec<_> = tree_ff_locked
        .nodes
        .iter()
        .filter(|n| n.key.contains("opt1"))
        .map(|n| (n.key.clone(), n.role, n.disabled, n.target.clone()))
        .collect();
    println!("FF_LOCKED_NODES_FOR_OPT1: {ff_locked_nodes:?}");

    // Answer Bound FillIn (wrong)
    p.handle(&Input::Next);
    p.handle(&Input::SetInputValue {
        object: "entry1".into(),
        value: coursecraft_course::Value::Text("Lyon".into()),
    });
    p.handle(&Input::Submit);
    let _ = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let tree_bound_locked = build_access_tree(&p, &frame, view.last_items(), true, true);
    let bound_locked_nodes: Vec<_> = tree_bound_locked
        .nodes
        .iter()
        .filter(|n| n.key.contains("entry1"))
        .map(|n| {
            (
                n.key.clone(),
                n.role,
                n.disabled,
                n.value.clone(),
                n.target.clone(),
            )
        })
        .collect();
    println!("BOUND_LOCKED_NODES_FOR_ENTRY1: {bound_locked_nodes:?}");

    // Enter Review!
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "rev".into(),
    });
    assert!(p.is_reviewing());
    // 1. DD in Review
    let _ = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let tree_dd_rev = build_access_tree(&p, &frame, view.last_items(), true, true);
    let dd_rev_nodes: Vec<_> = tree_dd_rev
        .nodes
        .iter()
        .filter(|n| n.key.contains("d1"))
        .map(|n| (n.key.clone(), n.role, n.disabled, n.target.clone()))
        .collect();
    println!("DD_REVIEW_NODES_FOR_D1: {dd_rev_nodes:?}");

    // 2. FF in Review
    p.handle(&Input::Next);
    let _ = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let tree_ff_rev = build_access_tree(&p, &frame, view.last_items(), true, true);
    let ff_rev_nodes: Vec<_> = tree_ff_rev
        .nodes
        .iter()
        .filter(|n| n.key.contains("opt1"))
        .map(|n| (n.key.clone(), n.role, n.disabled, n.target.clone()))
        .collect();
    println!("FF_REVIEW_NODES_FOR_OPT1: {ff_rev_nodes:?}");

    // 3. Bound FillIn in Review
    p.handle(&Input::Next);
    let _ = run_frame_shapes(&ctx, screen, &p, &mut view, &mut frame);
    let tree_bound_rev = build_access_tree(&p, &frame, view.last_items(), true, true);
    let bound_rev_nodes: Vec<_> = tree_bound_rev
        .nodes
        .iter()
        .filter(|n| n.key.contains("entry1"))
        .map(|n| {
            (
                n.key.clone(),
                n.role,
                n.disabled,
                n.value.clone(),
                n.target.clone(),
            )
        })
        .collect();
    println!("BOUND_REVIEW_NODES_FOR_ENTRY1: {bound_rev_nodes:?}");

    assert!(
        dd_rev_nodes.len() == 1
            && ff_rev_nodes.iter().all(|n| n.2)
            && bound_rev_nodes.iter().all(|n| n.2),
        "Review access tree bugs: dd_rev={dd_rev_nodes:?}, ff_rev={ff_rev_nodes:?}, bound_rev={bound_rev_nodes:?}"
    );
}

#[test]
fn render_03_correct_answer_placement_overflow_overlap_var_expansion_and_rtl() {
    let ctx = egui::Context::default();
    let mut init_out = ctx.run_ui(RawInput::default(), |_| {});
    init_out.textures_delta.clear();

    // 1. Matching with 15 pairs on 1280x720: CorrectAnswer overlaps next MatchRow!
    let pairs: Vec<Json> = (1..=15)
        .map(|i| json!({ "id": format!("p{i}"), "left": format!("Left {i}"), "right": format!("Right {i}") }))
        .collect();
    let c_match = load(json!({
        "schema_version": 1,
        "id": "m12",
        "title": "M12",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "matching",
                        "prompt": "Match all 12",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "pairs": pairs
                    }
                },
                {
                    "id": "s2",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut pm = Player::new(&c_match).expect("pm");
    pm.handle(&Input::Start);
    for i in 1..=15 {
        let wrong = if i == 15 { 1 } else { i + 1 };
        pm.handle(&Input::MatchSelected {
            left: format!("p{i}"),
            right: Some(format!("p{wrong}")),
        });
    }
    pm.handle(&Input::Submit);
    pm.handle(&Input::Next);
    pm.handle(&Input::Click {
        object: "rev".into(),
    });
    let items_m = compose(&pm);
    let match_rows: Vec<Rect> = items_m
        .iter()
        .filter(|it| matches!(it.visual, Visual::MatchRow { .. }))
        .map(|it| it.rect)
        .collect();
    let match_corrects: Vec<Rect> = items_m
        .iter()
        .filter(|it| matches!(it.visual, Visual::CorrectAnswer { .. }))
        .map(|it| it.rect)
        .collect();
    let match_overlaps = match_corrects
        .iter()
        .enumerate()
        .filter(|(i, cr)| {
            match_rows
                .get(i + 1)
                .is_some_and(|next_row| cr.max.y > next_row.min.y + 0.5)
        })
        .count();
    println!(
        "MATCHING_12_ROWS: row0={:?} corr0={:?} row1={:?} overlaps={match_overlaps}",
        match_rows.first(),
        match_corrects.first(),
        match_rows.get(1)
    );

    // 2. Sequence with 10 rows -> CorrectAnswer pushed past slide_h (720.0)!
    let seq_choices: Vec<Json> = (1..=10)
        .map(|i| json!({ "id": format!("c{i}"), "text": format!("Long Sequence Step Number {i} With Descriptive Words"), "correct": false }))
        .collect();
    let c_seq = load(json!({
        "schema_version": 1,
        "id": "seq10",
        "title": "Seq10",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "sequence",
                        "prompt": "Order 10",
                        "points": 10,
                        "attempts": 1,
                        "choices": seq_choices
                    }
                },
                {
                    "id": "s2",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut ps = Player::new(&c_seq).expect("ps");
    ps.handle(&Input::Start);
    ps.handle(&Input::Submit);
    ps.handle(&Input::Next);
    ps.handle(&Input::Click {
        object: "rev".into(),
    });
    let items_s = compose(&ps);
    let seq_corr = items_s
        .iter()
        .find(|it| matches!(it.visual, Visual::CorrectAnswer { .. }))
        .map(|it| it.rect);
    println!("SEQ_10_CORRECT_ANSWER_RECT: {seq_corr:?} (slide_h=720.0)");

    // 3. FillIn with %var% in accepted: fill_item_variables expands %var% in Visual::CorrectAnswer!
    let c_var = load(json!({
        "schema_version": 1,
        "id": "fill-var",
        "title": "Fill Var",
        "variables": [{ "name": "secret", "value": "EXPANDED_WRONG" }],
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "How do you reference secret?",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "accepted": ["%secret%"]
                    }
                },
                {
                    "id": "s2",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut pv = Player::new(&c_var).expect("pv");
    pv.handle(&Input::Start);
    // Typing EXPANDED_WRONG is graded INCORRECT because fill_in does NOT expand %var%!
    pv.handle(&Input::TextEntered {
        text: "EXPANDED_WRONG".into(),
    });
    pv.handle(&Input::Submit);
    assert!(!pv.state().answers["s1"].correct);
    pv.handle(&Input::Next);
    pv.handle(&Input::Click {
        object: "rev".into(),
    });
    let items_v = compose(&pv);
    let corr_var_text = items_v.iter().find_map(|it| match &it.visual {
        Visual::CorrectAnswer { text } => Some(text.clone()),
        _ => None,
    });
    println!("FILL_IN_VAR_CORRECT_ANSWER_TEXT: {corr_var_text:?}");

    // 4. WordBank RTL sentence made of ONLY blanks ("{أول} {ثاني}") -> flow_word_bank rtl=false!
    let c_rtl_wb = load(json!({
        "schema_version": 1,
        "id": "rtl-wb",
        "title": "RTL WB",
        "language": "ar",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "word_bank",
                    "prompt": "أكمل",
                    "choices": [],
                    "points": 10,
                    "attempts": 1,
                    "word_bank_text": "{الأول} {الثاني}",
                    "word_bank_distractors": ["ثالث"]
                }
            }]
        }]
    }));
    let mut pr = Player::new(&c_rtl_wb).expect("pr");
    pr.handle(&Input::Start);
    let mut items_r = compose(&pr);
    adjust_question_prompt_layout(
        &ctx,
        &mut items_r,
        pr.current_slide().unwrap(),
        Some(&c_rtl_wb.theme),
        c_rtl_wb.slide_size,
    );
    let blanks_x: Vec<f32> = items_r
        .iter()
        .filter(|it| matches!(it.visual, Visual::WordBankBlank { .. }))
        .map(|it| it.rect.min.x)
        .collect();
    println!("RTL_ALL_BLANK_WORD_BANK_X: {blanks_x:?} (expected blank0.x > blank1.x for RTL!)");

    assert!(
        match_overlaps == 0
            && seq_corr.is_some_and(|r| r.max.y <= 720.0)
            && corr_var_text
                .as_deref()
                .is_some_and(|t| t.contains("%secret%"))
            && blanks_x.len() == 2
            && blanks_x[0] > blanks_x[1],
        "One or more CorrectAnswer / RTL layout bugs proved (see stdout above)"
    );
}

#[test]
fn render_04_review_bar_docked_sidebar_overlap_and_phone_sizes() {
    let ctx = egui::Context::default();
    let c = load(json!({
        "schema_version": 1,
        "id": "rev-bar",
        "title": "Course Title In Sidebar",
        "player": {
            "layout": "sidebar",
            "show_bar": true,
            "show_menu": true,
            "show_nav": true
        },
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "objects": [
                        {
                            "id": "d1",
                            "name": "Item One",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 80, "y": 160, "w": 120, "h": 50 }
                        },
                        {
                            "id": "t1",
                            "name": "Target One",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                            "frame": { "x": 400, "y": 160, "w": 120, "h": 50 }
                        }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop",
                        "prompt": "Drag",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "drag_items": [{ "item": "d1", "target": "t1" }],
                        "drop_targets": ["t1"]
                    }
                },
                {
                    "id": "s2",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut p = Player::new(&c).expect("p");
    p.handle(&Input::Start);
    p.handle(&Input::DragDropped {
        item: "d1".into(),
        target: Some("t1".into()),
        x: 400.0,
        y: 160.0,
    });
    p.handle(&Input::Submit);
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "rev".into(),
    });
    assert!(p.is_reviewing());

    // 1. Desktop with docked sidebar (1280x720)
    let mut view = SlideView::default();
    let mut frame = PlayerFrame::default();
    let desktop = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));
    let _ = run_frame_shapes(&ctx, desktop, &p, &mut view, &mut frame);
    let rev_rect = frame.review_rect();
    let drawer_rect = frame.drawer_rect();
    let slide_rect = frame.slide_rect();
    let strip_rect = frame.strip_rect();
    println!(
        "SIDEBAR_REVIEW_LAYOUT: rev={rev_rect:?}, drawer={drawer_rect:?}, slide={slide_rect:?}, strip={strip_rect:?}"
    );
    let sidebar_overlapped = rev_rect
        .zip(drawer_rect)
        .is_some_and(|(r, d)| r.intersects(d.shrink(1.0)));
    println!("REVIEW_BAR_COVERS_DOCKED_SIDEBAR: {sidebar_overlapped}");

    // 2. Overlay strip on desktop (1280x720)
    let mut frame_ov = PlayerFrame::default();
    frame_ov.overlay_strip = true;
    let _ = run_frame_shapes(&ctx, desktop, &p, &mut view, &mut frame_ov);
    let ov_slide = frame_ov.slide_rect();
    let ov_strip = frame_ov.strip_rect();
    let ov_rev = frame_ov.review_rect();
    println!(
        "OVERLAY_STRIP_REVIEW_LAYOUT: rev={ov_rev:?}, slide={ov_slide:?}, strip={ov_strip:?}, strip_overlaps_slide={:?}",
        ov_slide.zip(ov_strip).map(|(s, st)| s.intersects(st))
    );

    // 3. Phone portrait (375x667) & landscape (568x320) & tiny (320x160)
    for (label, size) in [
        ("phone_portrait", vec2(375.0, 667.0)),
        ("phone_landscape", vec2(568.0, 320.0)),
        ("tiny_viewport", vec2(320.0, 140.0)),
    ] {
        let mut f = PlayerFrame::default();
        let rect = Rect::from_min_size(pos2(0.0, 0.0), size);
        let _ = run_frame_shapes(&ctx, rect, &p, &mut view, &mut f);
        let sr = f.slide_rect();
        let rr = f.review_rect();
        let overlaps = sr.zip(rr).is_some_and(|(s, r)| s.top() < r.bottom() - 0.5);
        println!(
            "{label}: rev={rr:?}, slide={sr:?}, strip={:?}, slide_under_rev_bar={overlaps}",
            f.strip_rect()
        );
    }

    assert!(
        !sidebar_overlapped,
        "Review banner spans full width and overlaps the top of the docked sidebar! rev={rev_rect:?} drawer={drawer_rect:?}"
    );
}

#[test]
fn render_05_extra_review_edges_rtl_overflow_overlay_and_cursor() {
    let ctx = egui::Context::default();
    let mut init_out = ctx.run_ui(RawInput::default(), |_| {});
    init_out.textures_delta.clear();
    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0));

    // 1. RTL (Arabic) Visual::CorrectAnswer alignment: check where painted text sits inside screen_rect
    let c_ar = load(json!({
        "schema_version": 1,
        "id": "ar-rev",
        "title": "AR Rev",
        "language": "ar",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "السؤال",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "accepted": ["باريس"]
                    }
                },
                {
                    "id": "s2",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut pa = Player::new(&c_ar).expect("pa");
    pa.handle(&Input::Start);
    pa.handle(&Input::TextEntered {
        text: "خطأ".into()
    });
    pa.handle(&Input::Submit);
    pa.handle(&Input::Next);
    pa.handle(&Input::Click {
        object: "rev".into(),
    });
    let mut view = SlideView::default();
    let mut frame = PlayerFrame::default();
    coursecraft_render::set_text_language(&ctx, Some("ar"));
    let shapes = run_frame_shapes(&ctx, screen, &pa, &mut view, &mut frame);
    coursecraft_render::set_text_language(&ctx, None);
    let texts = collect_text_colors(&shapes);
    let corr_rect = view
        .last_items()
        .iter()
        .find(|it| matches!(it.visual, Visual::CorrectAnswer { .. }))
        .map(|it| view.last_transform().unwrap().to_screen_rect(it.rect));
    let painted_ar = texts
        .iter()
        .find(|(t, _, _)| t.contains("باريس"))
        .map(|(t, _, r)| (t.clone(), *r));
    let (place, painted) = (corr_rect.unwrap(), painted_ar.unwrap().1);
    assert!(
        place.right() - painted.right() < 20.0,
        "{place:?} {painted:?}"
    );

    // 2. FillIn near bottom + WordBank with 8 long blanks + DragDrop with 12 long items
    let c_ov = load(json!({
        "schema_version": 1,
        "id": "ov-rev",
        "title": "OV Rev",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s_fill_bot",
                    "title": "FillBot",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "fill_in",
                        "prompt": "Near bottom",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "accepted": ["Very Long Expected Answer That Sits Under A Bottom Field"],
                        "rows_frame": { "x": 80, "y": 664, "w": 500, "h": 48 }
                    }
                },
                {
                    "id": "s_wb_long",
                    "title": "WBLong",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "word_bank",
                        "prompt": "Many blanks",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "word_bank_text": "One {ExtraordinarilyLongAnswerWordOne} two {ExtraordinarilyLongAnswerWordTwo} three {ExtraordinarilyLongAnswerWordThree} four {ExtraordinarilyLongAnswerWordFour} five {ExtraordinarilyLongAnswerWordFive} six {ExtraordinarilyLongAnswerWordSix} seven {ExtraordinarilyLongAnswerWordSeven} eight {ExtraordinarilyLongAnswerWordEight}.",
                        "word_bank_distractors": ["DistractorAlpha", "DistractorBeta"]
                    }
                },
                {
                    "id": "s_dd_many",
                    "title": "DDMany",
                    "objects": (1..=10).flat_map(|i| vec![
                        json!({
                            "id": format!("i{i}"),
                            "name": format!("Very Long Descriptive Drag Item Number {i} With Extra Words"),
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                            "frame": { "x": 40 + (i % 5) * 110, "y": 160 + (i / 5) * 60, "w": 100, "h": 40 }
                        }),
                        json!({
                            "id": format!("t{i}"),
                            "name": format!("Very Long Descriptive Drop Target Zone Number {i} With Extra Words"),
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                            "frame": { "x": 640 + (i % 5) * 110, "y": 160 + (i / 5) * 60, "w": 100, "h": 40 }
                        })
                    ]).collect::<Vec<_>>(),
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop",
                        "prompt": "Drag all 10",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "drag_items": (1..=10).map(|i| json!({ "item": format!("i{i}"), "target": format!("t{i}") })).collect::<Vec<_>>(),
                        "drop_targets": (1..=10).map(|i| format!("t{i}")).collect::<Vec<_>>()
                    }
                },
                {
                    "id": "s_res",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut po = Player::new(&c_ov).expect("po");
    po.handle(&Input::Start);
    po.handle(&Input::TextEntered {
        text: "wrong".into(),
    });
    po.handle(&Input::Submit);
    po.handle(&Input::Next);
    for b in 0..8 {
        po.handle(&Input::WordBankPlaced {
            blank: b,
            word: Some((b + 1) % 8),
        });
    }
    po.handle(&Input::Submit);
    po.handle(&Input::Next);
    po.handle(&Input::DragDropped {
        item: "i1".into(),
        target: Some("t2".into()),
        x: 750.0,
        y: 160.0,
    });
    po.handle(&Input::Submit);
    po.handle(&Input::Next);
    po.handle(&Input::Click {
        object: "rev".into(),
    });

    // Slide 1: FillIn near bottom
    let items_f = compose(&po);
    let fill_corr = items_f
        .iter()
        .find(|it| matches!(it.visual, Visual::CorrectAnswer { .. }))
        .map(|it| it.rect);
    println!("FILL_IN_BOTTOM_CORRECT_RECT: {fill_corr:?} (slide_h=720.0)");

    // Slide 2: WordBank with 8 long blanks
    po.handle(&Input::Next);
    let mut v2 = SlideView::default();
    let mut f2 = PlayerFrame::default();
    let shapes_wb = run_frame_shapes(&ctx, screen, &po, &mut v2, &mut f2);
    let wb_corr_item = v2
        .last_items()
        .iter()
        .find(|it| matches!(it.visual, Visual::CorrectAnswer { .. }))
        .map(|it| it.rect);
    let wb_galley = collect_text_colors(&shapes_wb)
        .into_iter()
        .find(|(t, _, _)| t.contains("ExtraordinarilyLongAnswerWordOne"))
        .map(|(_, _, r)| r);
    println!(
        "WB_8_BLANKS_CORRECT: item_rect={wb_corr_item:?}, painted_galley={wb_galley:?}, slide_rect={:?}",
        f2.slide_rect()
    );

    // Slide 3: DragDrop 10 long items + overlay strip on 1280x720 classic layout
    po.handle(&Input::Next);
    let mut v3 = SlideView::default();
    let mut f3 = PlayerFrame::default();
    f3.overlay_strip = true;
    let shapes_dd = run_frame_shapes(&ctx, screen, &po, &mut v3, &mut f3);
    let dd_corr_item = v3
        .last_items()
        .iter()
        .find(|it| matches!(it.visual, Visual::CorrectAnswer { .. }))
        .map(|it| it.rect);
    let dd_galley = collect_text_colors(&shapes_dd)
        .into_iter()
        .find(|(t, _, _)| t.contains("Very Long Descriptive Drag Item"))
        .map(|(_, _, r)| r);
    let dd_slide_rect = f3.slide_rect();
    let dd_strip_rect = f3.strip_rect();
    println!(
        "DD_10_LONG_OVERLAY: item_rect={dd_corr_item:?}, painted_galley={dd_galley:?}, slide_rect={dd_slide_rect:?}, strip_rect={dd_strip_rect:?}"
    );

    // 2b. DragDrop where item & target are Shapes with visible text ("Paris", "France")
    //     and generic object names ("Shape 1", "Shape 2"): spoken_name calls object_text_plain,
    //     which ignores Shape.text and Button.label, so review prints "Shape 1 → Shape 2"!
    let c_dd_shape = load(json!({
        "schema_version": 1,
        "id": "dd-shape-name",
        "title": "DD Shape Name",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Q1",
                    "objects": [
                        {
                            "id": "i1",
                            "name": "Shape 1",
                            "kind": {
                                "type": "shape",
                                "shape": "rectangle",
                                "fill": "#cccccc",
                                "text": { "text": "Paris", "style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false } }
                            },
                            "frame": { "x": 80, "y": 160, "w": 120, "h": 50 }
                        },
                        {
                            "id": "t1",
                            "name": "Shape 2",
                            "kind": {
                                "type": "shape",
                                "shape": "rectangle",
                                "fill": "#eeeeee",
                                "text": { "text": "France", "style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false } }
                            },
                            "frame": { "x": 400, "y": 160, "w": 120, "h": 50 }
                        },
                        {
                            "id": "t2",
                            "name": "Shape 3",
                            "kind": { "type": "button", "label": "Italy", "fill": "#eeeeee" },
                            "frame": { "x": 400, "y": 260, "w": 120, "h": 50 }
                        }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop",
                        "prompt": "Drag",
                        "choices": [],
                        "points": 10,
                        "attempts": 1,
                        "drag_items": [{ "item": "i1", "target": "t1" }],
                        "drop_targets": ["t1", "t2"]
                    }
                },
                {
                    "id": "s2",
                    "title": "R",
                    "objects": [{
                        "id": "rev",
                        "name": "Review",
                        "kind": { "type": "button", "label": "Review", "fill": "#2f6feb" },
                        "frame": { "x": 80, "y": 300, "w": 120, "h": 44 }
                    }],
                    "triggers": [{ "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }]
                }
            ]
        }]
    }));
    let mut pds = Player::new(&c_dd_shape).expect("pds");
    pds.handle(&Input::Start);
    pds.handle(&Input::DragDropped {
        item: "i1".into(),
        target: Some("t2".into()),
        x: 400.0,
        y: 260.0,
    });
    pds.handle(&Input::Submit);
    pds.handle(&Input::Next);
    pds.handle(&Input::Click {
        object: "rev".into(),
    });
    let dd_shape_corr = compose(&pds).into_iter().find_map(|it| match it.visual {
        Visual::CorrectAnswer { text } => Some(text),
        _ => None,
    });
    println!(
        "DD_SHAPE_TEXT_REVIEW_LINE: {dd_shape_corr:?} (expected Paris → France, not Shape 1 → Shape 2)"
    );

    // 3. Freeform option shape hover cursor check (no click trigger, only "selected" state)
    let c_cur = load(json!({
        "schema_version": 1,
        "id": "ff-cur",
        "title": "FF Cur",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [{
                    "id": "opt1",
                    "name": "Option 1",
                    "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                    "frame": { "x": 100, "y": 200, "w": 200, "h": 80 },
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
            }]
        }]
    }));
    let mut pc = Player::new(&c_cur).expect("pc");
    pc.handle(&Input::Start);
    let mut vc = SlideView::default();
    let mut fc = PlayerFrame::default();
    let _ = run_frame_shapes(&ctx, screen, &pc, &mut vc, &mut fc);
    let opt_center = vc
        .last_transform()
        .unwrap()
        .to_screen_pos(pos2(200.0, 240.0));
    let raw_hover = RawInput {
        screen_rect: Some(screen),
        events: vec![egui::Event::PointerMoved(opt_center)],
        ..Default::default()
    };
    let mut out_hover = ctx.run_ui(raw_hover.clone(), |ui| {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| {
                let _ = fc.show(ui, &pc, &mut vc, None);
            });
    });
    out_hover.textures_delta.clear();
    let cursor = out_hover.platform_output.cursor_icon;
    println!(
        "FREEFORM_OPTION_HOVER_CURSOR: {cursor:?} (kb_objects={:?})",
        pc.keyboard_objects()
    );

    assert!(
        fill_corr.is_some_and(|r| r.max.y <= 720.0)
            && dd_galley
                .zip(dd_slide_rect)
                .is_some_and(|(g, s)| g.max.y <= s.max.y + 1.0)
            && cursor == egui::CursorIcon::PointingHand,
        "Extra review edge bugs proved (see stdout above)"
    );
}
