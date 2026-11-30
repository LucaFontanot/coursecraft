//! Timeline bar extras in the real editor: animation-length handles, the bar's
//! kind icon and text preview, and the horizontal scrollbar.

use coursecraft_course::Course;
use egui::{Modifiers, pos2, vec2};

use crate::test_harness::TestHarness;

fn course() -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "bars",
        "title": "Bars",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 5000,
                "objects": [{
                    "id": "t1",
                    "name": "Title",
                    "kind": { "type": "text", "text": "Prevenzione prima di tutto\nseconda riga" },
                    "frame": { "x": 100, "y": 100, "w": 400, "h": 80 },
                    "entrance": { "effect": { "type": "fade" }, "duration_ms": 500 },
                    "exit": { "effect": { "type": "fade" }, "duration_ms": 500 }
                }]
            }]
        }]
    });
    Course::from_json(&json.to_string()).expect("course")
}

fn setup() -> TestHarness {
    let mut h = TestHarness::new_with_size(course(), (1440.0, 900.0));
    h.editor.selection.slide = "s1".into();
    h.editor.selection.set_many(["t1"]);
    h.idle_frame();
    h.idle_frame();
    h
}

fn bar(h: &TestHarness) -> egui::Rect {
    *h.editor
        .ui
        .timeline
        .object_bar_rects
        .get("t1")
        .expect("t1 bar")
}

fn anim_ms(h: &TestHarness, entrance: bool) -> u32 {
    let slide = h.editor.session.course.slide("s1").expect("s1");
    let (obj, _) = slide.object("t1").expect("t1");
    let a = if entrance { &obj.entrance } else { &obj.exit };
    a.as_ref().expect("animation").duration_ms
}

#[test]
fn dragging_the_entrance_handle_lengthens_the_entrance() {
    let mut h = setup();
    let bar = bar(&h);
    let handle = pos2(bar.min.x + bar.width() * 0.1, bar.max.y - 4.0);
    h.drag_by(handle, vec2(bar.width() * 0.1, 0.0), 6, Modifiers::NONE);
    h.idle_frame();
    assert_eq!(anim_ms(&h, true), 1000);
    // The bar itself did not move or resize.
    let slide = h.editor.session.course.slide("s1").expect("s1");
    let (obj, _) = slide.object("t1").expect("t1");
    assert_eq!(obj.timing.start_ms, 0);
    assert_eq!(obj.timing.end_ms, None);
}

#[test]
fn dragging_the_exit_handle_left_lengthens_the_exit_and_undo_restores_it() {
    let mut h = setup();
    let bar = bar(&h);
    let handle = pos2(bar.max.x - bar.width() * 0.1, bar.max.y - 4.0);
    h.drag_by(handle, vec2(-bar.width() * 0.2, 0.0), 6, Modifiers::NONE);
    h.idle_frame();
    assert_eq!(anim_ms(&h, false), 1500);
    assert_eq!(anim_ms(&h, true), 500);
    h.editor.run("edit.undo", serde_json::json!({}));
    h.idle_frame();
    assert_eq!(anim_ms(&h, false), 500);
}

#[test]
fn escape_cancels_an_animation_drag() {
    let mut h = setup();
    let bar = bar(&h);
    let handle = pos2(bar.min.x + bar.width() * 0.1, bar.max.y - 4.0);
    h.frame(vec![egui::Event::PointerMoved(handle)]);
    h.frame(vec![egui::Event::PointerButton {
        pos: handle,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    h.frame(vec![egui::Event::PointerMoved(handle + vec2(80.0, 0.0))]);
    assert!(h.editor.ui.timeline.anim_drag.is_some());
    h.press(egui::Key::Escape, Modifiers::NONE);
    h.frame(vec![egui::Event::PointerButton {
        pos: handle + vec2(80.0, 0.0),
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }]);
    h.idle_frame();
    assert_eq!(anim_ms(&h, true), 500);
}

#[test]
fn bar_shows_the_first_line_of_the_text() {
    let mut h = setup();
    let bar = bar(&h);
    assert!(
        h.find_text_in("Prevenzione prima di tutto", bar).is_some(),
        "the bar previews its text"
    );
    assert!(h.find_text_in("seconda riga", bar).is_none());
}

#[test]
fn horizontal_scrollbar_pans_a_zoomed_timeline() {
    let mut h = setup();
    h.editor.ui.timeline.zoom = 4.0;
    h.idle_frame();
    h.idle_frame();
    let thumb = h
        .editor
        .ui
        .timeline
        .hscroll_thumb_rect
        .expect("scrollbar thumb");
    assert!(thumb.is_positive());
    assert!(h.editor.ui.timeline.scroll_x.abs() < 0.5);
    h.drag_by(thumb.center(), vec2(60.0, 0.0), 6, Modifiers::NONE);
    h.idle_frame();
    assert!(
        h.editor.ui.timeline.scroll_x > 100.0,
        "dragging the thumb scrolls the track, got {}",
        h.editor.ui.timeline.scroll_x
    );
    // The rows end above the scrollbar.
    let row = h.editor.ui.timeline.object_row_rects["t1"];
    assert!(row.max.y <= thumb.min.y);
}
