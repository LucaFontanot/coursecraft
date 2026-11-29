//! Headless UI tests for the Preview "Why?" panel (`F4`) and trigger links.

use crate::BottomTab;
use crate::test_harness::TestHarness;
use coursecraft_course::Course;
use coursecraft_logic::Input;
use egui::{Key, Modifiers};

fn why_test_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-why-test",
        "title": "Why Panel Test",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "Score", "value": 3 }
        ],
        "scenes": [
            {
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {
                        "id": "s-1",
                        "title": "Slide 1",
                        "duration_ms": 5000,
                        "objects": [
                            {
                                "id": "btn-go",
                                "name": "Next button",
                                "kind": { "type": "button", "label": "Next" },
                                "frame": { "x": 100, "y": 100, "w": 200, "h": 60 }
                            },
                            {
                                "id": "pic-plain",
                                "name": "Picture 2",
                                "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
                                "frame": { "x": 100, "y": 220, "w": 200, "h": 80 }
                            },
                            {
                                "id": "btn-open-modal",
                                "name": "Open Modal",
                                "kind": { "type": "button", "label": "Modal" },
                                "frame": { "x": 100, "y": 340, "w": 200, "h": 60 }
                            }
                        ],
                        "layers": [
                            {
                                "id": "lay-modal",
                                "name": "Feedback",
                                "prevent_base_clicks": true,
                                "objects": [
                                    {
                                        "id": "modal-box",
                                        "name": "Modal Box",
                                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
                                        "frame": { "x": 400, "y": 200, "w": 300, "h": 200 }
                                    }
                                ],
                                "triggers": []
                            }
                        ],
                        "triggers": [
                            {
                                "when": { "event": "click", "object": "btn-go" },
                                "condition": {
                                    "compare": { "variable": "Score", "op": "ge", "value": 5 }
                                },
                                "action": { "action": "jump_to_slide", "target": { "id": "s-2" } }
                            },
                            {
                                "when": { "event": "click", "object": "btn-open-modal" },
                                "action": { "action": "show_layer", "layer": "lay-modal" }
                            }
                        ]
                    },
                    {
                        "id": "s-2",
                        "title": "Slide 2",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    }
                ]
            }
        ]
    }"##;
    Course::from_json(json).expect("valid course")
}

fn open_preview(harness: &mut TestHarness) {
    harness.editor.open_preview();
    for _ in 0..3 {
        harness.idle_frame();
    }
}

#[test]
fn m51_s2_why_panel_closed_by_default() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert!(!preview.show_why);
    assert!(preview.why_entries.is_empty());
    assert!(harness.find_text("Why?").is_none());
}

#[test]
fn m51_s2_closed_panel_keeps_preview_draw_items_and_effects_identical() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    let baseline_log_len = harness.editor.preview.as_ref().expect("preview").log.len();
    let effects = harness.editor.preview.as_mut().expect("preview").handle(
        &Input::Click {
            object: "btn-open-modal".to_owned(),
        },
        None,
    );

    let preview = harness.editor.preview.as_ref().expect("preview");
    assert!(!preview.show_why);
    assert!(preview.why_entries.is_empty());
    assert!(!effects.is_empty());
    assert!(preview.log.len() > baseline_log_len);
}

#[test]
fn m51_s2_false_condition_shows_skip_reason_and_clear_empties_list() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.editor.preview.as_mut().expect("preview").show_why = true;
    harness.idle_frame();

    harness.editor.preview.as_mut().expect("preview").handle(
        &Input::Click {
            object: "btn-go".to_owned(),
        },
        None,
    );
    harness.idle_frame();

    let preview = harness.editor.preview.as_ref().expect("preview");
    assert_eq!(preview.why_entries.len(), 1);
    let entry = &preview.why_entries[0];
    assert!(entry.heading.contains("Next button"));
    assert_eq!(entry.lines.len(), 1);
    assert!(entry.lines[0].is_skipped);
    assert!(entry.lines[0].text.contains("Score"));
    assert!(entry.lines[0].text.contains('5'));
    assert!(entry.lines[0].text.contains('3'));

    assert!(harness.find_text_containing("Score").is_some());

    let clear_pos = harness.find_text("Clear").expect("Clear button");
    harness.click_at(clear_pos);
    harness.idle_frame();

    assert!(
        harness
            .editor
            .preview
            .as_ref()
            .expect("preview")
            .why_entries
            .is_empty()
    );
}

#[test]
fn m51_s2_clicking_object_with_no_triggers_or_modal_layer_adds_line() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.editor.preview.as_mut().expect("preview").show_why = true;
    harness.idle_frame();

    // Click object with no triggers.
    harness.editor.preview.as_mut().expect("preview").handle(
        &Input::Click {
            object: "pic-plain".to_owned(),
        },
        None,
    );
    // Open modal layer, then click base object.
    harness.editor.preview.as_mut().expect("preview").handle(
        &Input::Click {
            object: "btn-open-modal".to_owned(),
        },
        None,
    );
    harness.editor.preview.as_mut().expect("preview").handle(
        &Input::Click {
            object: "btn-go".to_owned(),
        },
        None,
    );
    harness.idle_frame();

    let entries = &harness
        .editor
        .preview
        .as_ref()
        .expect("preview")
        .why_entries;
    assert!(
        entries
            .iter()
            .any(|e| e.heading.contains("Picture 2") && e.heading.contains("no triggers"))
    );
    assert!(
        entries
            .iter()
            .any(|e| e.heading.contains("Next button") && e.heading.contains("blocking clicks"))
    );
}

#[test]
fn m51_s2_trigger_link_selects_slide_object_and_opens_triggers_tab_keeping_preview_open() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    // Start editor on Slide 2 with Timeline tab active, then open Preview from Slide 1.
    harness.editor.selection.slide = "s-2".to_owned();
    harness.editor.selection.object = None;
    harness.editor.ui.bottom_tab = BottomTab::Timeline;
    harness.editor.open_preview_from("s-1");
    for _ in 0..3 {
        harness.idle_frame();
    }

    harness.editor.preview.as_mut().expect("preview").show_why = true;
    harness.editor.preview.as_mut().expect("preview").handle(
        &Input::Click {
            object: "btn-go".to_owned(),
        },
        None,
    );
    harness.idle_frame();

    let open_btn = harness
        .find_text("Open trigger")
        .expect("Open trigger link button");
    harness.click_at(open_btn);
    harness.idle_frame();

    assert!(harness.editor.preview.is_some());
    assert_eq!(harness.editor.selection.slide, "s-1");
    assert_eq!(harness.editor.selection.object.as_deref(), Some("btn-go"));
    assert_eq!(harness.editor.ui.bottom_tab, BottomTab::Triggers);
}

#[test]
fn m51_s2_f4_key_toggles_why_panel() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    open_preview(&mut harness);
    assert!(!harness.editor.preview.as_ref().expect("preview").show_why);

    harness.press(Key::F4, Modifiers::NONE);
    harness.idle_frame();
    assert!(harness.editor.preview.as_ref().expect("preview").show_why);

    harness.press(Key::F4, Modifiers::NONE);
    harness.idle_frame();
    assert!(!harness.editor.preview.as_ref().expect("preview").show_why);
}

#[test]
fn m51_s2_why_panel_fits_inside_minimum_preview_window() {
    let mut harness = TestHarness::new_with_size(why_test_course(), (1280.0, 800.0));
    harness.editor.ui.preview_size = Some(egui::vec2(480.0, 320.0));
    open_preview(&mut harness);

    {
        let preview = harness.editor.preview.as_mut().expect("preview");
        preview.show_why = true;
        preview.handle(
            &Input::Click {
                object: "btn-go".to_owned(),
            },
            None,
        );
    }

    let report = harness.layout_report(3);
    assert!(
        report.findings.is_empty(),
        "unexpected layout findings at minimum preview size: {:?}",
        report.findings
    );
    let win_rect = harness
        .editor
        .preview
        .as_ref()
        .and_then(|p| p.window_rect)
        .expect("preview window_rect");
    assert!((win_rect.width() - 480.0).abs() <= 1.0);
    assert!((win_rect.height() - 320.0).abs() <= 1.0);
}
