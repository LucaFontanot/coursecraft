//! Guides of one slide beside those of every slide.

use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn ats(s: &Session, slide: &str) -> Vec<f32> {
    let view = s.course.editor.on_slide(slide);
    view.guides.iter().map(|guide| guide.at).collect()
}

#[test]
fn a_slide_guide_shows_on_its_own_slide_only() {
    let mut s = Session::blank("Course");
    let second = ok(&mut s, "slide.add", json!({ "title": "Two" }));
    let second = second["id"].as_str().expect("id").to_owned();
    ok(
        &mut s,
        "view.guides.add",
        json!({ "vertical": true, "at": 100.0 }),
    );
    ok(
        &mut s,
        "view.guides.add",
        json!({ "vertical": false, "at": 50.0, "slide": "slide1" }),
    );
    assert_eq!(ats(&s, "slide1"), [100.0, 50.0]);
    assert_eq!(ats(&s, &second), [100.0]);

    ok(
        &mut s,
        "view.guides.move",
        json!({ "index": 0, "at": 60.0, "slide": "slide1" }),
    );
    assert_eq!(ats(&s, "slide1"), [100.0, 60.0]);
    s.undo().expect("undo");
    assert_eq!(ats(&s, "slide1"), [100.0, 50.0]);

    let json = s.course.to_json().expect("json");
    let back = coursecraft_course::Course::from_json(&json).expect("course");
    assert_eq!(back.editor, s.course.editor);

    ok(
        &mut s,
        "view.guides.remove",
        json!({ "index": 0, "slide": "slide1" }),
    );
    assert!(s.course.editor.slide_guides.is_empty());
    assert_eq!(ats(&s, "slide1"), [100.0]);
}

#[test]
fn a_copy_of_the_slide_has_its_guides_and_deleting_drops_them() {
    let mut s = Session::blank("Course");
    ok(
        &mut s,
        "view.guides.add",
        json!({ "vertical": true, "at": 100.0, "slide": "slide1" }),
    );
    let copy = ok(&mut s, "slide.duplicate", json!({ "slide": "slide1" }));
    let copy = copy["id"].as_str().expect("id").to_owned();
    assert_eq!(ats(&s, &copy), [100.0]);
    ok(&mut s, "slide.delete", json!({ "slide": copy }));
    assert_eq!(s.course.editor.slide_guides.len(), 1);
    s.undo().expect("undo");
    assert_eq!(s.course.editor.slide_guides.len(), 2);
}

#[test]
fn a_pasted_slide_brings_its_guides() {
    let mut s = Session::blank("Course");
    let slide = serde_json::to_value(s.course.slide("slide1").expect("slide1")).expect("json");
    let pasted = ok(
        &mut s,
        "slide.paste",
        json!({ "slide": slide.clone(), "guides": [{ "vertical": true, "at": 70.0 }] }),
    );
    assert_eq!(ats(&s, pasted["id"].as_str().expect("id")), [70.0]);
    assert!(ats(&s, "slide1").is_empty());
    let far = json!({ "slide": slide, "guides": [{ "vertical": true, "at": 1e9 }] });
    assert!(s.execute("slide.paste", &far).is_err());
}

#[test]
fn a_guide_needs_a_slide_and_an_index_that_exist() {
    let mut s = Session::blank("Course");
    let before = s.course.clone();
    for (id, params) in [
        (
            "view.guides.add",
            json!({ "vertical": true, "at": 1.0, "slide": "none" }),
        ),
        (
            "view.guides.remove",
            json!({ "index": 0, "slide": "slide1" }),
        ),
        (
            "view.guides.move",
            json!({ "index": 0, "at": 1.0, "slide": "slide1" }),
        ),
    ] {
        assert!(s.execute(id, &params).is_err(), "{id}");
    }
    assert_eq!(s.course, before);
}
