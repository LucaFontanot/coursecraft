//! The stacked text direction in the engine: the command, undo and the box of point text.

use coursecraft_course::{ObjectKind, TextDirection};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn direction(s: &Session) -> TextDirection {
    let slide = s.course.slide("slide1").expect("slide1");
    match slide.object("words").map(|(object, _)| &object.kind) {
        Some(ObjectKind::Text { style, .. }) => style.direction,
        _ => panic!("no text"),
    }
}

fn size(s: &Session) -> (f32, f32) {
    let slide = s.course.slide("slide1").expect("slide1");
    let (object, _) = slide.object("words").expect("words");
    (object.frame.w, object.frame.h)
}

fn session(kind: Json) -> Session {
    let mut s = Session::blank("Course");
    ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "id": "words",
            "kind": kind,
            "frame": { "x": 100.0, "y": 100.0, "w": 200.0, "h": 40.0 },
        }),
    );
    s
}

fn stack(s: &mut Session) {
    ok(
        s,
        "text.set_paragraph",
        json!({ "slide": "slide1", "object": "words", "direction": "stacked" }),
    );
}

#[test]
fn stacked_is_a_direction_that_saves_and_undoes() {
    let mut s = session(json!({ "type": "text", "text": "Letters" }));
    let before = s.course.clone();
    stack(&mut s);
    assert_eq!(direction(&s), TextDirection::Stacked);
    let json = s.course.to_json().expect("json");
    assert!(json.contains("\"stacked\""));
    let back = coursecraft_course::Course::from_json(&json).expect("course");
    assert_eq!(back.schema_version, 2);
    let mut expected = s.course.clone();
    expected.schema_version = 2;
    assert_eq!(back, expected);
    s.undo().expect("undo");
    assert_eq!(s.course, before);
}

#[test]
fn stacked_point_text_gets_a_high_narrow_box() {
    let mut s = session(json!({ "type": "text", "text": "Letters", "point_text": true }));
    stack(&mut s);
    let (w, h) = size(&s);
    assert!(h > w * 3.0, "{w} x {h}");
}

#[test]
fn a_growing_box_keeps_its_size_when_stacked() {
    let mut s = session(json!({ "type": "text", "text": "Letters", "autofit": "grow" }));
    let before = size(&s);
    stack(&mut s);
    assert_eq!(size(&s), before);
}

#[test]
fn a_letter_with_its_marks_is_one_letter_high() {
    let height = |text: &str| {
        let mut s = session(json!({ "type": "text", "text": text, "point_text": true }));
        stack(&mut s);
        size(&s).1
    };
    assert_eq!(height("e\u{301}e\u{301}e\u{301}"), height("eee"));
}

#[test]
fn stacked_text_that_is_not_drawn_to_its_end_is_warned_about() {
    let warned = |s: &Session| {
        s.course
            .validate()
            .iter()
            .any(|issue| issue.message.contains("first 4000 letters"))
    };
    let mut s = session(json!({ "type": "text", "text": "a".repeat(4_001) }));
    assert!(!warned(&s));
    stack(&mut s);
    assert!(warned(&s));
    let mut s = session(json!({ "type": "text", "text": "a".repeat(4_000) }));
    stack(&mut s);
    assert!(!warned(&s));
}
