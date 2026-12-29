//! Phone column review layout, accessibility ordering, and player chrome regression tests.

use std::collections::HashSet;

use coursecraft_course::{Color, Course, PlayerColorSource, TextSize, Theme};
use coursecraft_logic::{Input, Player};
use coursecraft_render::design::contrast_ratio;
use coursecraft_render::drawer::DrawerTab;
use coursecraft_render::focus::LearnerSetting;
use coursecraft_render::{
    AccessRole, AccessTree, ChromeButton, ChromePalette, ExternalFocus, FocusTarget,
    LanguageChoice, PlayerFrame, SlideView, Visual, build_access_tree,
};
use egui::{Event, Key, Modifiers, Pos2, RawInput, Rect, vec2};
use serde_json::json;

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn step_frame(
    ctx: &egui::Context,
    frame: &mut PlayerFrame,
    view: &mut SlideView,
    player: &mut Player<'_>,
    size: egui::Vec2,
    events: Vec<Event>,
) -> Vec<Input> {
    let raw = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
        events,
        ..Default::default()
    };
    let mut out_inputs = Vec::new();
    let out = ctx.run_ui(raw, |ui| {
        out_inputs = frame.show(ui, player, view, None).inputs;
    });
    out.drop_without_applying_deltas();
    for inp in &out_inputs {
        player.handle(inp);
    }
    out_inputs
}

fn key_event(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

fn assert_no_duplicate_keys(label: &str, tree: &AccessTree) {
    let mut seen = HashSet::new();
    for n in &tree.nodes {
        assert!(
            seen.insert(&n.key),
            "{label}: duplicate access node key {:?}",
            n.key
        );
    }
}

#[test]
fn phone_column_bound_fill_in_correct_answer_does_not_overlap_following_block() {
    let text = json!({
        "schema_version": 1,
        "id": "phone-bound-fill",
        "title": "Bound FillIn Phone",
        "slide_size": { "w": 1280, "h": 720 },
        "player": { "phone_layout": "column" },
        "quiz": { "passing_percent": 50 },
        "variables": [{ "name": "ans", "value": "" }],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Q1",
                    "duration_ms": 5000,
                    "objects": [
                        { "id": "entry", "kind": { "type": "text_entry", "variable": "ans", "placeholder": "Type" }, "frame": { "x": 80, "y": 180, "w": 320, "h": 48 } },
                        { "id": "below_txt", "kind": { "type": "text", "text": "Important text right under the entry box" }, "frame": { "x": 80, "y": 320, "w": 500, "h": 60 } },
                        { "id": "submit_btn", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 1000, "y": 640, "w": 110, "h": 44 } },
                        { "id": "next_btn", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 1130, "y": 640, "w": 110, "h": 44 } }
                    ],
                    "question": {
                        "kind": "fill_in", "prompt": "Capital of Germany?", "choices": [],
                        "input_object": "entry", "accepted": ["Berlin"], "points": 10, "attempts": 1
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
                    "objects": [{ "id": "rev", "kind": { "type": "button", "label": "Review" }, "frame": { "x": 40, "y": 40, "w": 140, "h": 44 } }],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }
                    ]
                }
            ]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("valid course");
    let mut player = started(&course);
    player.handle(&Input::SetVariable {
        variable: "ans".into(),
        value: coursecraft_course::Value::Text("Munich".into()),
    });
    player.handle(&Input::Click {
        object: "submit_btn".into(),
    });
    player.handle(&Input::Click {
        object: "next_btn".into(),
    });
    player.handle(&Input::Click {
        object: "rev".into(),
    });
    assert!(player.is_reviewing());

    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    let size = vec2(390.0, 844.0);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    assert!(view.phone_stage().is_some());

    let items = view.last_items();
    let ca = items
        .iter()
        .find(|i| matches!(i.visual, Visual::CorrectAnswer { .. }))
        .expect("CorrectAnswer item");
    let below = items
        .iter()
        .find(|i| {
            matches!(&i.visual, Visual::Text { runs, .. } if runs.iter().any(|r| r.text.contains("Important text")))
        })
        .expect("below_txt item");
    assert!(
        !ca.rect.intersect(below.rect).is_positive(),
        "bound fill-in CorrectAnswer ({:?}) overlaps below_txt ({:?})",
        ca.rect,
        below.rect
    );

    // Accessibility tree also keeps `correct-answer` grouped with the bound entry before `below_txt`.
    let tree = build_access_tree(&player, &frame, items, true, true);
    let pos_entry = tree
        .nodes
        .iter()
        .position(|n| n.key == "object:q1:entry")
        .expect("entry");
    let pos_ca = tree
        .nodes
        .iter()
        .position(|n| n.key.starts_with("correct-answer:q1:"))
        .expect("correct-answer");
    let pos_below = tree
        .nodes
        .iter()
        .position(|n| n.key == "object:q1:below_txt")
        .expect("below_txt");
    assert!(
        pos_entry < pos_ca && pos_ca < pos_below,
        "expected entry ({pos_entry}) < correct-answer ({pos_ca}) < below_txt ({pos_below})"
    );
}

#[test]
fn phone_column_access_order_keeps_review_sequence_rows_and_correct_answer_with_question() {
    let text = json!({
        "schema_version": 1,
        "id": "phone-seq-order",
        "title": "Phone Seq Order",
        "slide_size": { "w": 1280, "h": 720 },
        "player": { "phone_layout": "column" },
        "quiz": { "passing_percent": 50 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Q1",
                    "duration_ms": 5000,
                    "objects": [
                        { "id": "top_note", "kind": { "type": "text", "text": "HeaderNote" }, "frame": { "x": 40, "y": 10, "w": 400, "h": 30 } },
                        { "id": "bottom_note", "kind": { "type": "text", "text": "FooterNote" }, "frame": { "x": 40, "y": 600, "w": 400, "h": 40 } },
                        { "id": "submit_btn", "kind": { "type": "button", "label": "Submit" }, "frame": { "x": 1000, "y": 640, "w": 110, "h": 44 } },
                        { "id": "next_btn", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 1130, "y": 640, "w": 110, "h": 44 } }
                    ],
                    "question": {
                        "kind": "sequence", "prompt": "Order items", "points": 10, "attempts": 1,
                        "frame": { "x": 40, "y": 80, "w": 800, "h": 400 },
                        "choices": [
                            { "id": "c1", "text": "AlphaStep" },
                            { "id": "c2", "text": "BetaStep" }
                        ]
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
                    "objects": [{ "id": "rev", "kind": { "type": "button", "label": "Review" }, "frame": { "x": 40, "y": 40, "w": 140, "h": 44 } }],
                    "triggers": [
                        { "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } },
                        { "when": { "event": "click", "object": "rev" }, "action": { "action": "review_quiz" } }
                    ]
                }
            ]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("valid course");
    let mut player = started(&course);
    player.handle(&Input::SequenceMoved {
        choice: "c1".into(),
        to: 1,
    });
    player.handle(&Input::Click {
        object: "submit_btn".into(),
    });
    player.handle(&Input::Click {
        object: "next_btn".into(),
    });
    player.handle(&Input::Click {
        object: "rev".into(),
    });

    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    let size = vec2(390.0, 844.0);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    assert!(view.phone_stage().is_some());

    let tree = build_access_tree(&player, &frame, view.last_items(), true, true);
    let pos_prompt = tree
        .nodes
        .iter()
        .position(|n| n.key == "prompt:q1")
        .expect("prompt");
    let pos_seq = tree
        .nodes
        .iter()
        .position(|n| n.key.starts_with("sequence-row:q1:"))
        .expect("seq row");
    let pos_ca = tree
        .nodes
        .iter()
        .position(|n| n.key.starts_with("correct-answer:q1:"))
        .expect("correct answer");
    let pos_footer = tree
        .nodes
        .iter()
        .position(|n| n.key == "object:q1:bottom_note")
        .expect("footer");
    assert!(
        pos_prompt < pos_seq && pos_seq < pos_ca && pos_ca < pos_footer,
        "expected prompt ({pos_prompt}) < seq ({pos_seq}) < ca ({pos_ca}) < footer ({pos_footer})"
    );
}

#[test]
fn notice_banner_does_not_overlap_docked_sidebar_on_either_side() {
    for layout in ["sidebar", "sidebar_right"] {
        let text = json!({
            "schema_version": 1,
            "id": "sidebar-notice",
            "title": "Sidebar Notice",
            "player": { "layout": layout, "show_bar": true, "show_menu": true },
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{ "id": "s1", "title": "One", "duration_ms": 5000 }] }]
        })
        .to_string();
        let course = Course::from_json(&text).expect("course");
        let mut player = started(&course);
        let ctx = egui::Context::default();
        let mut frame = PlayerFrame::new();
        frame.post_notice("Connection lost — progress will be saved when back online.".into());
        let mut view = SlideView::new();
        step_frame(
            &ctx,
            &mut frame,
            &mut view,
            &mut player,
            vec2(1280.0, 720.0),
            vec![],
        );

        let drawer = frame.drawer_rect().expect("docked sidebar rect");
        let notice = frame.notice_rect().expect("notice banner rect");
        assert!(
            !notice.intersect(drawer).is_positive(),
            "{layout}: notice ({notice:?}) overlaps docked sidebar ({drawer:?})"
        );
    }
}

#[test]
fn gate_language_menu_highlights_cursor_on_keyboard_navigation() {
    let text = json!({
        "schema_version": 1,
        "id": "gate-lang",
        "title": "Gate Lang",
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [{ "id": "s1", "title": "One", "duration_ms": 5000 }] }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("course");
    let player = Player::new(&course).expect("player");
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    frame.awaiting_start = true;
    frame.languages.choices = vec![
        LanguageChoice {
            tag: "en".into(),
            name: "English".into(),
        },
        LanguageChoice {
            tag: "de".into(),
            name: "Deutsch".into(),
        },
    ];
    frame.languages.current = 0;
    let mut view = SlideView::new();
    let raw = |time: f64, events: Vec<Event>| RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
        time: Some(time),
        events,
        ..Default::default()
    };

    // Click gate button to open menu.
    ctx.run_ui(raw(1.0, vec![]), |ui| {
        frame.show(ui, &player, &mut view, None);
    })
    .drop_without_applying_deltas();
    let btn = frame.languages.gate_button_rect().expect("gate button");
    let click = vec![
        Event::PointerMoved(btn.center()),
        Event::PointerButton {
            pos: btn.center(),
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        },
        Event::PointerButton {
            pos: btn.center(),
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        },
    ];
    ctx.run_ui(raw(1.1, click), |ui| {
        frame.show(ui, &player, &mut view, None);
    })
    .drop_without_applying_deltas();
    assert!(frame.languages.is_open());

    // Navigate with ArrowDown -> cursor moves to Deutsch and draws a focus ring in the popup.
    ctx.run_ui(raw(1.2, vec![key_event(Key::ArrowDown)]), |ui| {
        frame.show(ui, &player, &mut view, None);
    })
    .drop_without_applying_deltas();
    let out = ctx.run_ui(raw(2.0, vec![]), |ui| {
        frame.show(ui, &player, &mut view, None);
    });
    assert_eq!(frame.languages.announced_name(), "Deutsch");
    let focus_ring = egui::Color32::from_rgb(0x4D, 0x9D, 0xFF);
    fn collect_strokes(shape: &egui::Shape, out: &mut Vec<(egui::Color32, f32)>) {
        match shape {
            egui::Shape::Rect(r) if r.stroke.width > 0.0 => {
                out.push((r.stroke.color, r.stroke.width));
            }
            egui::Shape::Vec(list) => {
                for s in list {
                    collect_strokes(s, out);
                }
            }
            _ => {}
        }
    }
    let mut strokes = Vec::new();
    for s in &out.shapes {
        collect_strokes(&s.shape, &mut strokes);
    }
    out.drop_without_applying_deltas();
    assert!(
        strokes.iter().any(|(c, w)| *c == focus_ring && *w >= 1.5),
        "keyboard navigation in the start-gate language menu must draw a focus ring; strokes={strokes:?}"
    );
}

#[test]
fn custom_player_theme_colors_enforce_spec_contrast_on_panel_and_bar() {
    let mut theme = Theme::default();
    theme.player.colors = PlayerColorSource::Theme;
    theme.background = Color("#FFFFFF".into());
    theme.text = Color("#B0B0B0".into());
    let pal = ChromePalette::from_theme(&theme);
    assert!(contrast_ratio(pal.drawer_text, pal.drawer_bg) >= 4.5);

    let text = json!({
        "schema_version": 1,
        "id": "bar-contrast",
        "title": "Bar Contrast",
        "theme": {
            "background": "#FFFFFF",
            "text": "#FAFAFA",
            "player": { "mode": "dark", "colors": "theme" }
        },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000, "objects": [] }
        ] }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("course");
    let player = started(&course);
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    let out = ctx.run_ui(
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 720.0))),
            ..Default::default()
        },
        |ui| {
            frame.show(ui, &player, &mut view, None);
        },
    );
    let mut checked = 0;
    for clipped in &out.shapes {
        if let egui::Shape::Text(t) = &clipped.shape
            && t.pos.y > 620.0
        {
            let c = t.override_text_color.unwrap_or_else(|| {
                t.galley
                    .job
                    .sections
                    .first()
                    .map(|s| s.format.color)
                    .unwrap_or(egui::Color32::TRANSPARENT)
            });
            if c.a() > 0 {
                checked += 1;
                assert!(contrast_ratio(c, egui::Color32::WHITE) >= 3.0);
            }
        }
    }
    out.drop_without_applying_deltas();
    assert!(checked > 0);
}

#[test]
fn phone_column_text_size_layers_scroll_focus_reveal_and_hotspot_mapping() {
    let text = json!({
        "schema_version": 1,
        "id": "phone-full",
        "title": "Phone Check",
        "slide_size": { "w": 1280, "h": 720 },
        "player": { "phone_layout": "column", "show_bar": true },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Column Slide",
                "duration_ms": 5000,
                "objects": [
                    { "id": "t_tiny", "kind": { "type": "text", "text": "Small text that must grow", "style": { "size": 8.0 } }, "frame": { "x": 40, "y": 40, "w": 500, "h": 60 } },
                    { "id": "t_huge", "kind": { "type": "text", "text": "Huge heading that must cap", "style": { "size": 72.0 } }, "frame": { "x": 40, "y": 140, "w": 500, "h": 120 } },
                    { "id": "t_body1", "kind": { "type": "text", "text": "Paragraph one with enough words to take up vertical space in a narrow phone column so scrolling is needed. Adding extra sentences so that even at minimum readable size this block wraps across many lines in a 375 point wide column." }, "frame": { "x": 40, "y": 280, "w": 500, "h": 100 } },
                    { "id": "t_body2", "kind": { "type": "text", "text": "Paragraph two with even more words to push the bottom button well below the first phone screen viewport. Adding several more sentences here to guarantee vertical overflow well beyond 667 screen points." }, "frame": { "x": 660, "y": 40, "w": 500, "h": 100 } },
                    { "id": "t_body3", "kind": { "type": "text", "text": "Paragraph three filling more height so that the button at the end requires scrolling down to reach it. More text here ensures the column extends past two full phone viewports." }, "frame": { "x": 660, "y": 200, "w": 500, "h": 120 } },
                    { "id": "t_body4", "kind": { "type": "text", "text": "Paragraph four adding even more vertical height so the column overflows 844 points cleanly. Extra lines guarantee a positive scroll limit on any font metrics. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too. The page goes on with one more plain sentence, so that a narrow font needs to scroll too." }, "frame": { "x": 660, "y": 360, "w": 500, "h": 120 } },
                    { "id": "btn_open_dlg", "kind": { "type": "button", "label": "Open Dialog" }, "frame": { "x": 660, "y": 540, "w": 220, "h": 60 } },
                    { "id": "btn_open_hide", "kind": { "type": "button", "label": "Hide Base Layer" }, "frame": { "x": 920, "y": 540, "w": 220, "h": 60 } }
                ],
                "layers": [
                    {
                        "id": "dlg",
                        "name": "Info Dialog",
                        "presentation": "dialog",
                        "objects": [
                            { "id": "dlg_txt", "kind": { "type": "text", "text": "Dialog body text" }, "frame": { "x": 200, "y": 200, "w": 600, "h": 120 } },
                            { "id": "dlg_close", "kind": { "type": "button", "label": "Close" }, "frame": { "x": 400, "y": 360, "w": 160, "h": 50 } }
                        ],
                        "triggers": [{ "when": { "event": "click", "object": "dlg_close" }, "action": { "action": "hide_layer", "layer": "dlg" } }]
                    },
                    {
                        "id": "replace_layer",
                        "name": "Replacement",
                        "hide_base_objects": true,
                        "objects": [
                            { "id": "rep_txt", "kind": { "type": "text", "text": "Replacement layer content" }, "frame": { "x": 100, "y": 100, "w": 500, "h": 100 } },
                            { "id": "rep_close", "kind": { "type": "button", "label": "Back" }, "frame": { "x": 100, "y": 240, "w": 160, "h": 50 } }
                        ],
                        "triggers": [{ "when": { "event": "click", "object": "rep_close" }, "action": { "action": "hide_layer", "layer": "replace_layer" } }]
                    }
                ],
                "triggers": [
                    { "when": { "event": "click", "object": "btn_open_dlg" }, "action": { "action": "show_layer", "layer": "dlg" } },
                    { "when": { "event": "click", "object": "btn_open_hide" }, "action": { "action": "show_layer", "layer": "replace_layer" } }
                ]
            }]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("course");
    let mut player = started(&course);
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    let phone_size = vec2(375.0, 667.0);

    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);

    let metrics = coursecraft_course::PhoneMetrics::new(1280.0, 375.0);
    for item in view.last_items() {
        if let Visual::Text { runs, .. } = &item.visual {
            for r in runs {
                assert!(r.size >= metrics.min_text - 0.1 && r.size <= metrics.max_text + 0.1);
            }
        }
    }

    step_frame(
        &ctx,
        &mut frame,
        &mut view,
        &mut player,
        phone_size,
        vec![key_event(Key::End)],
    );
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    let scrolled_y = view.phone_stage().expect("stage").scroll().column;
    assert!(scrolled_y > 0.0);

    player.handle(&Input::Click {
        object: "btn_open_hide".into(),
    });
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    assert_eq!(view.phone_stage().expect("stage").scroll().column, 0.0);
    player.handle(&Input::Click {
        object: "rep_close".into(),
    });
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    assert!((view.phone_stage().expect("stage").scroll().column - scrolled_y).abs() < 1.0);

    step_frame(
        &ctx,
        &mut frame,
        &mut view,
        &mut player,
        phone_size,
        vec![key_event(Key::Home)],
    );
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    frame
        .focus_mut()
        .external(ExternalFocus::Focused(FocusTarget::Object(
            "btn_open_dlg".into(),
        )));
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    assert!(view.phone_stage().expect("stage").scroll().column > 0.0);

    player.handle(&Input::Click {
        object: "btn_open_dlg".into(),
    });
    step_frame(&ctx, &mut frame, &mut view, &mut player, phone_size, vec![]);
    assert_eq!(view.phone_stage().expect("stage").sheet(), Some("dlg"));
    let tree = build_access_tree(&player, &frame, view.last_items(), true, true);
    assert_no_duplicate_keys("phone-dialog", &tree);
    assert!(tree.nodes.iter().any(|n| n.role == AccessRole::Dialog));
}

#[test]
fn custom_player_menu_buttons_tabs_settings_and_keyboard() {
    let text = json!({
        "schema_version": 1,
        "id": "custom-player",
        "title": "Custom Player",
        "slide_size": { "w": 1280, "h": 720 },
        "menu": {
            "numbered": true,
            "search": true,
            "entries": [
                { "id": "h1", "title": "Part One" },
                { "id": "m1", "slide": "s1", "level": 1 },
                { "id": "m2", "slide": "s2", "level": 1 },
                { "id": "ml", "title": "Reference", "url": "https://example.org" },
                { "id": "h2", "title": "Trailing Heading" }
            ]
        },
        "player": {
            "layout": "top_bar",
            "show_bar": true,
            "show_menu": true,
            "show_nav": true,
            "learner_settings": true,
            "buttons": [
                { "id": "b1", "label": "Btn 1", "place": "bar", "steps": [{ "action": { "action": "jump_to_slide", "target": "next" } }] },
                { "id": "b2", "label": "Btn 2", "place": "bar", "steps": [] },
                { "id": "b3", "label": "Btn 3", "place": "bar", "steps": [] },
                { "id": "b4", "label": "Btn 4", "place": "bar", "steps": [] },
                { "id": "b5", "label": "Btn 5", "place": "bar", "steps": [] },
                { "id": "b6", "label": "Btn 6", "place": "bar", "steps": [] },
                { "id": "b7", "label": "Btn 7", "place": "bar", "steps": [] },
                { "id": "b8", "label": "Btn 8", "place": "tab", "steps": [] }
            ]
        },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                { "id": "s1", "title": "Slide One", "duration_ms": 5000, "objects": [] },
                { "id": "s2", "title": "Slide Two", "duration_ms": 5000, "objects": [] }
            ]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("course");
    let mut player = started(&course);
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    let size = vec2(1280.0, 720.0);

    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    frame
        .focus_mut()
        .external(ExternalFocus::Activated(FocusTarget::Chrome(
            ChromeButton::Settings,
        )));
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    let tree_settings = build_access_tree(&player, &frame, view.last_items(), true, true);
    assert_no_duplicate_keys("settings_open", &tree_settings);
    assert!(tree_settings.nodes.iter().any(|n| {
        n.target
            == Some(FocusTarget::Chrome(ChromeButton::Setting(
                LearnerSetting::HighContrast,
            )))
    }));

    frame
        .focus_mut()
        .external(ExternalFocus::Activated(FocusTarget::Chrome(
            ChromeButton::Setting(LearnerSetting::HighContrast),
        )));
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    assert!(player.learner_look().high_contrast);

    frame
        .focus_mut()
        .external(ExternalFocus::Activated(FocusTarget::Chrome(
            ChromeButton::Setting(LearnerSetting::TextSize),
        )));
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    assert_ne!(player.learner_look().text, TextSize::default());

    step_frame(
        &ctx,
        &mut frame,
        &mut view,
        &mut player,
        size,
        vec![key_event(Key::Escape)],
    );
    frame
        .focus_mut()
        .external(ExternalFocus::Activated(FocusTarget::Chrome(
            ChromeButton::BarTab(DrawerTab::Menu),
        )));
    step_frame(&ctx, &mut frame, &mut view, &mut player, size, vec![]);
    assert!(frame.drawer_open());
    let tree_menu = build_access_tree(&player, &frame, view.last_items(), true, true);
    assert_no_duplicate_keys("custom_menu_open", &tree_menu);
    assert!(tree_menu.nodes.iter().any(|n| n.label.contains("Part One")));
    assert!(
        tree_menu
            .nodes
            .iter()
            .any(|n| n.label.contains("Trailing Heading"))
    );
    assert!(
        tree_menu
            .nodes
            .iter()
            .any(|n| n.role == AccessRole::Link && n.label.contains("Reference"))
    );
}

#[test]
fn access_tree_has_unique_keys_and_targets_on_complex_slide() {
    let text = json!({
        "schema_version": 1,
        "id": "a11y-complex",
        "title": "Complex",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Complex Slide",
                "duration_ms": 5000,
                "objects": [
                    {
                        "id": "ordered_link_txt",
                        "focus_order": 1,
                        "kind": {
                            "type": "text",
                            "text": "Visit Example",
                            "runs": [
                                { "text": "Visit " },
                                { "text": "Example", "link": { "type": "url", "url": "https://example.com" } }
                            ]
                        },
                        "frame": { "x": 40, "y": 40, "w": 300, "h": 60 }
                    },
                    {
                        "id": "ordered_chart",
                        "focus_order": 2,
                        "kind": {
                            "type": "chart",
                            "chart_kind": "column",
                            "title": "Sales",
                            "categories": ["Q1", "Q2"],
                            "series": [{ "name": "2026", "values": [10.0, 20.0] }]
                        },
                        "frame": { "x": 40, "y": 120, "w": 400, "h": 250 }
                    },
                    {
                        "id": "scroll_txt",
                        "kind": {
                            "type": "text",
                            "text": "Line 1\nLine 2\nLine 3\nLine 4\nLine 5\nLine 6\nLine 7\nLine 8\nLine 9\nLine 10",
                            "autofit": "scroll"
                        },
                        "frame": { "x": 500, "y": 40, "w": 300, "h": 80 }
                    },
                    {
                        "id": "tbl",
                        "kind": {
                            "type": "table",
                            "columns": [1.0, 1.0],
                            "rows": [
                                { "cells": [{ "text": "H1" }, { "text": "H2" }] },
                                { "cells": [{ "text": "C1" }, { "text": "C2" }] }
                            ]
                        },
                        "frame": { "x": 40, "y": 400, "w": 400, "h": 150 }
                    }
                ],
                "triggers": [
                    { "when": { "event": "click", "object": "ordered_link_txt" }, "action": { "action": "jump_to_slide", "target": "next" } },
                    { "when": { "event": "click", "object": "ordered_chart" }, "action": { "action": "jump_to_slide", "target": "next" } }
                ]
            }]
        }]
    })
    .to_string();
    let course = Course::from_json(&text).expect("course");
    let mut player = started(&course);
    let ctx = egui::Context::default();
    let mut frame = PlayerFrame::new();
    let mut view = SlideView::new();
    step_frame(
        &ctx,
        &mut frame,
        &mut view,
        &mut player,
        vec2(1280.0, 720.0),
        vec![],
    );
    let tree = build_access_tree(&player, &frame, view.last_items(), true, true);
    assert_no_duplicate_keys("complex-slide", &tree);
    let mut seen_targets = Vec::new();
    for n in &tree.nodes {
        if let Some(t) = &n.target {
            assert!(!seen_targets.contains(t), "duplicate FocusTarget {t:?}");
            seen_targets.push(t.clone());
        }
    }
}
