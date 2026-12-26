//! Headless UI tests for the Hard-to-read colours window.

use coursecraft_course::ObjectKind;
use coursecraft_engine::Session;
use serde_json::json;

use crate::contrast_fix::Choice;
use crate::test_harness::TestHarness;

/// Two pale texts of different colours on white.
fn harness() -> TestHarness {
    let mut s = Session::blank("Readable");
    for (id, color, y) in [("one", "#DDDDDD", 20.0), ("two", "#CCCCFF", 90.0)] {
        s.execute(
            "object.add",
            &json!({
                "slide": "slide1",
                "id": id,
                "kind": {
                    "type": "text",
                    "text": "Pale words",
                    "style": { "color": color },
                    "fill": "#FFFFFF",
                },
                "frame": { "x": 40.0, "y": y, "w": 300.0, "h": 40.0 },
            }),
        )
        .expect("add text");
    }
    TestHarness::new(s.course)
}

fn color(h: &TestHarness, id: &str) -> String {
    let slide = h.editor.session.course.slide("slide1").expect("slide1");
    match &slide.object(id).expect("object").0.kind {
        ObjectKind::Text { style, .. } => style.color.0.clone(),
        _ => panic!("not text"),
    }
}

#[test]
fn apply_writes_every_choice_as_one_undo_step() {
    let mut h = harness();
    crate::contrast_fix::open(&mut h.editor);
    h.idle_frame();
    h.idle_frame();
    let rows = &mut h.editor.ui.contrast_fix.rows;
    assert_eq!(rows.len(), 2);
    for row in rows.iter_mut() {
        row.choice = if row.pair.text.0 == "#DDDDDD" {
            Choice::Black
        } else {
            Choice::Keep
        };
    }
    let steps = h.editor.session.undo_len();
    h.idle_frame();
    let at = *h.find_texts("Apply").last().expect("Apply button");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.session.undo_len(), steps + 1);
    assert_eq!(color(&h, "one"), "#000000");
    assert_eq!(color(&h, "two"), "#CCCCFF");
    assert!(!h.editor.ui.contrast_fix.open);
}

#[test]
fn keeping_every_colour_cannot_be_applied() {
    let mut h = harness();
    crate::contrast_fix::open(&mut h.editor);
    h.idle_frame();
    for row in &mut h.editor.ui.contrast_fix.rows {
        row.choice = Choice::Keep;
    }
    let steps = h.editor.session.undo_len();
    h.idle_frame();
    let at = *h.find_texts("Apply").last().expect("Apply button");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.session.undo_len(), steps);
    assert!(h.editor.ui.contrast_fix.open);
}

#[test]
fn check_course_and_the_import_report_offer_the_window() {
    let mut h = harness();
    h.editor.refresh_audit_now();
    assert!(crate::contrast_fix::has_pairs(&h.editor));
    h.editor.set_import_report("Imported 1 slide.");
    h.idle_frame();
    h.idle_frame();
    let at = *h
        .find_texts("Fix colours…")
        .last()
        .expect("button in the report");
    h.click_at(at);
    h.idle_frame();
    assert!(h.editor.ui.contrast_fix.open);
    assert!(h.editor.ui.pptx_import_report.is_none());

    h.editor.ui.contrast_fix = crate::contrast_fix::ContrastFixState::default();
    h.editor.ui.check_tab = crate::status::CheckTab::Accessibility;
    h.editor.ui.show_validation_window = true;
    h.idle_frame();
    h.idle_frame();
    let at = *h
        .find_texts("Fix hard-to-read colours…")
        .last()
        .expect("button in Check course");
    h.click_at(at);
    h.idle_frame();
    assert!(h.editor.ui.contrast_fix.open);
}

#[test]
fn the_status_says_what_is_left_to_check() {
    let mut h = harness();
    for (id, kind) in [
        (
            "photo",
            json!({ "type": "image", "src": "photo.png", "alt": "A photo" }),
        ),
        (
            "over",
            json!({ "type": "text", "text": "Over a photo", "style": { "color": "#DDDDDD" } }),
        ),
        (
            "note",
            json!({ "type": "marker", "title": "Note", "body": "Text" }),
        ),
    ] {
        h.editor
            .run(
                "object.add",
                json!({
                    "slide": "slide1", "id": id, "kind": kind,
                    "frame": { "x": 40.0, "y": 300.0, "w": 300.0, "h": 40.0 },
                }),
            )
            .expect("add");
    }
    crate::contrast_fix::open(&mut h.editor);
    h.idle_frame();
    for row in &mut h.editor.ui.contrast_fix.rows {
        if row.pair.text.0 == "#CCCCFF" {
            row.choice = Choice::Keep;
        }
    }
    h.idle_frame();
    let at = *h.find_texts("Apply").last().expect("Apply button");
    h.click_at(at);
    h.idle_frame();
    let status = h
        .editor
        .ui
        .status_message
        .as_ref()
        .map(|(text, _)| text.clone())
        .unwrap_or_default();
    for part in [
        "Changed the colour of 1 text.",
        "1 is still hard to read.",
        "1 has a background that cannot be measured",
        "is not checked",
    ] {
        assert!(status.contains(part), "{part:?} is missing: {status}");
    }
}
