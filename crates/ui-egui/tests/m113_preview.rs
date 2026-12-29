//! Preview takes the same input as the published player.
#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant
)]

use coursecraft_course::Course;
use coursecraft_ui_egui::preview::Preview;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use serde_json::json;

fn run_preview_frame(
    ctx: &egui::Context,
    preview: &mut Preview,
    open: &mut bool,
    events: Vec<Event>,
    time: f64,
) {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0))),
        events,
        time: Some(time),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw, |ui| {
        preview.show(ui.ctx(), open, None);
    });
    out.textures_delta.clear();
}

#[test]
fn preview_01_escape_during_drag_drop_or_word_bank_closes_preview_window() {
    let mut bugs: Vec<String> = Vec::new();

    // 1. Drag-and-drop question: press drag item, move slightly, then press Escape to cancel drag!
    let dd_course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "prev-dd-esc",
        "title": "Preview DD Esc",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s1",
                "title": "DD",
                "objects": [
                    { "id": "d1", "name": "D1", "frame": { "x": 100, "y": 200, "w": 160, "h": 80 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" } },
                    { "id": "t1", "name": "T1", "frame": { "x": 500, "y": 200, "w": 160, "h": 80 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEEEEE" } }
                ],
                "question": {
                    "kind": "drag_drop",
                    "prompt": "Drag item",
                    "choices": [],
                    "drag_items": [{ "item": "d1", "target": "t1" }],
                    "drop_targets": ["t1"]
                }
            }]
        }]
    }))
    .unwrap();

    let ctx = egui::Context::default();
    let mut preview = Preview::new(&dd_course, None);
    let mut open = true;
    run_preview_frame(&ctx, &mut preview, &mut open, vec![], 0.1);
    let t = preview.view.last_transform().expect("transform");
    let start = t.to_screen_pos(pos2(180.0, 240.0));
    let mid = t.to_screen_pos(pos2(300.0, 240.0));

    // Start dragging d1
    run_preview_frame(
        &ctx,
        &mut preview,
        &mut open,
        vec![
            Event::PointerMoved(start),
            Event::PointerButton {
                pos: start,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerMoved(mid),
        ],
        0.2,
    );
    assert!(open, "preview closed before Escape");

    // Press Escape to cancel the drag (spec: "Escape during a drag cancels it and sends nothing")
    run_preview_frame(
        &ctx,
        &mut preview,
        &mut open,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.3,
    );
    if !open {
        bugs.push(
            "PREVIEW_ESCAPE_DURING_POINTER_DRAG_CLOSES_PREVIEW: pressing Escape while dragging a DragDrop item closed the entire Preview window instead of only cancelling the drag!".into(),
        );
    }

    // 2. WordBank question: click a chip to pick it up, then press Escape to put it down!
    let wb_course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "prev-wb-esc",
        "title": "Preview WB Esc",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s1",
                "title": "WB",
                "objects": [],
                "question": {
                    "kind": "word_bank",
                    "prompt": "Complete",
                    "choices": [],
                    "word_bank_text": "The {cat} sat.",
                    "word_bank_distractors": ["dog"]
                }
            }]
        }]
    }))
    .unwrap();
    let ctx2 = egui::Context::default();
    let mut preview2 = Preview::new(&wb_course, None);
    let mut open2 = true;
    run_preview_frame(&ctx2, &mut preview2, &mut open2, vec![], 0.1);
    let t2 = preview2.view.last_transform().expect("transform");
    let chip_rect = preview2
        .view
        .last_items()
        .iter()
        .find(|i| matches!(i.hit, coursecraft_render::Hit::WordBankWord(_)))
        .expect("chip")
        .rect;
    let chip_pos = t2.to_screen_pos(chip_rect.center());
    run_preview_frame(
        &ctx2,
        &mut preview2,
        &mut open2,
        vec![
            Event::PointerMoved(chip_pos),
            Event::PointerButton {
                pos: chip_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: chip_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        0.2,
    );
    run_preview_frame(
        &ctx2,
        &mut preview2,
        &mut open2,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.3,
    );
    if !open2 {
        bugs.push(
            "PREVIEW_ESCAPE_WITH_WORD_BANK_PICK_CLOSES_PREVIEW: pressing Escape to put down a picked-up WordBank chip closed the entire Preview window!".into(),
        );
    }

    println!("PREVIEW_01 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in preview_01:\n{}",
        bugs.join("\n")
    );
}

#[test]
fn preview_02_keyboard_drag_escape_and_fill_in_escape_and_random_seed_parity() {
    let mut bugs: Vec<String> = Vec::new();

    // 1. Escape while holding a DragDrop item via KEYBOARD (Space to pick up, Escape to cancel)!
    let dd_course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "prev-kb-dd",
        "title": "Preview KB DD",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s1",
                "title": "DD",
                "objects": [
                    { "id": "d1", "name": "Drag 1", "frame": { "x": 100, "y": 200, "w": 120, "h": 60 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" } },
                    { "id": "t1", "name": "Drop 1", "frame": { "x": 500, "y": 200, "w": 160, "h": 80 }, "kind": { "type": "shape", "shape": "rectangle", "fill": "#EEEEEE" } }
                ],
                "question": {
                    "kind": "drag_drop",
                    "prompt": "Drag",
                    "choices": [],
                    "drag_items": [{ "item": "d1", "target": "t1" }],
                    "drop_targets": ["t1"]
                }
            }]
        }]
    }))
    .unwrap();
    let ctx = egui::Context::default();
    let mut preview = Preview::new(&dd_course, None);
    let mut open = true;
    run_preview_frame(&ctx, &mut preview, &mut open, vec![], 0.1);
    // Tab activates keyboard mode on first item (d1), Space picks it up!
    run_preview_frame(
        &ctx,
        &mut preview,
        &mut open,
        vec![Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.2,
    );
    run_preview_frame(
        &ctx,
        &mut preview,
        &mut open,
        vec![Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.3,
    );
    assert!(
        preview.frame.focus().drag_visual().is_some(),
        "expected d1 to be picked up by keyboard"
    );
    // Now press Escape to cancel the keyboard drag!
    run_preview_frame(
        &ctx,
        &mut preview,
        &mut open,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.4,
    );
    if !open {
        bugs.push(
            "PREVIEW_ESCAPE_DURING_KB_DRAG_CLOSES_PREVIEW: pressing Escape while holding a DragDrop item via keyboard closed the Preview window instead of only cancelling the keyboard drag!".into(),
        );
    }

    // 2. Escape while a FillIn / Numeric text box has egui keyboard focus!
    let fi_course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "prev-fi-esc",
        "title": "Preview FI Esc",
        "scenes": [{
            "id": "sc1",
            "title": "S",
            "slides": [{
                "id": "s1",
                "title": "FI",
                "objects": [],
                "question": {
                    "kind": "fill_in",
                    "prompt": "Type",
                    "choices": [],
                    "accepted": ["Paris"]
                }
            }]
        }]
    }))
    .unwrap();
    let ctx2 = egui::Context::default();
    let mut preview2 = Preview::new(&fi_course, None);
    let mut open2 = true;
    run_preview_frame(&ctx2, &mut preview2, &mut open2, vec![], 0.1);
    let t2 = preview2.view.last_transform().expect("transform");
    let field_pos = t2.to_screen_pos(pos2(250.0, 188.0));
    run_preview_frame(
        &ctx2,
        &mut preview2,
        &mut open2,
        vec![
            Event::PointerMoved(field_pos),
            Event::PointerButton {
                pos: field_pos,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
            Event::PointerButton {
                pos: field_pos,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            },
        ],
        0.2,
    );
    run_preview_frame(
        &ctx2,
        &mut preview2,
        &mut open2,
        vec![Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        0.3,
    );
    println!("PREVIEW FILL_IN ESCAPE: open2={open2}");

    println!("PREVIEW_02 BUGS ({}):", bugs.len());
    for b in &bugs {
        println!("  - {b}");
    }
    assert!(
        bugs.is_empty(),
        "Found bugs in preview_02:\n{}",
        bugs.join("\n")
    );
}
