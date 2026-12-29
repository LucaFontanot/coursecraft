//! Tests for canvas, timeline and keyboard behaviour: the selection box, paragraph marks, the
//! timeline's fixed scale, resizing with the keyboard and typing straight into objects.

use crate::test_harness::TestHarness;
use coursecraft_course::{Course, Object, ObjectKind};
use egui::{Event, Key, Modifiers, Pos2, vec2};
use serde_json::{Value, json};

/// A course of one slide holding `objects`.
fn course(objects: Value) -> Course {
    serde_json::from_value(json!({
        "schema_version": 1, "id": "test", "title": "Test",
        "slide_size": {"w": 1280, "h": 720},
        "scenes": [{"id": "scene", "title": "Scene", "slides": [{
            "id": "slide", "title": "Slide", "duration_ms": 5000, "objects": objects
        }]}]
    }))
    .expect("course")
}

fn rectangle(id: &str, x: f32, y: f32, w: f32, h: f32) -> Value {
    json!({
        "id": id, "name": id,
        "kind": {"type": "shape", "shape": "rectangle", "fill": "#336699"},
        "frame": {"x": x, "y": y, "w": w, "h": h}
    })
}

fn harness(objects: Value) -> TestHarness {
    let mut h = TestHarness::new(course(objects));
    h.editor.selection.slide = "slide".into();
    h.idle_frame();
    h.idle_frame();
    h
}

/// The screen position of a point on the slide.
fn at(h: &TestHarness, x: f32, y: f32) -> Pos2 {
    let slide = h.editor.ui.last_slide_rect.expect("slide rect");
    slide.min + vec2(x, y) * (slide.width() / 1280.0)
}

fn object<'a>(h: &'a TestHarness, id: &str) -> &'a Object {
    h.editor
        .session
        .course
        .slide("slide")
        .and_then(|slide| slide.object(id))
        .map(|(object, _)| object)
        .expect("object")
}

fn size(h: &TestHarness, id: &str) -> (f32, f32) {
    let frame = object(h, id).frame;
    (frame.w, frame.h)
}

#[test]
fn a_selection_box_drawn_upwards_takes_only_what_is_inside() {
    let mut h = harness(json!([
        rectangle("inside", 200.0, 200.0, 100.0, 100.0),
        rectangle("touched", 500.0, 200.0, 400.0, 100.0),
    ]));
    let (top, bottom) = (at(&h, 150.0, 150.0), at(&h, 600.0, 400.0));
    h.drag_by(top, bottom - top, 4, Modifiers::NONE);
    h.idle_frame();
    assert!(h.editor.selection.contains("inside"));
    assert!(h.editor.selection.contains("touched"), "down: touched is enough");

    h.drag_by(bottom, top - bottom, 4, Modifiers::NONE);
    h.idle_frame();
    assert!(h.editor.selection.contains("inside"));
    assert!(!h.editor.selection.contains("touched"), "up: fully inside only");

    // Only up and down count, not left and right.
    let (left, right) = (at(&h, 150.0, 400.0), at(&h, 600.0, 150.0));
    h.drag_by(right, left - right, 4, Modifiers::NONE);
    h.idle_frame();
    assert!(h.editor.selection.contains("touched"));
}
