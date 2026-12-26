//! `master.set_text_levels`, and slide text that follows it.

use coursecraft_course::{Course, ObjectKind};
use serde_json::{Value as Json, json};

use crate::Session;

fn session() -> Session {
    let text = |id: &str, place: Json| {
        let mut object = json!({
            "id": id, "frame": { "x": 40, "y": 40, "w": 600, "h": 300 },
            "kind": { "type": "text", "text": "First\nSecond",
                "paragraphs": [{}, { "level": 1 }],
                "style": { "font": "Inter", "size": 20, "color": "#000000" } }
        });
        if !place.is_null() {
            object["placeholder"] = place;
        }
        object
    };
    let course = Course::from_json(
        &json!({ "schema_version": 1, "id": "c", "title": "Course",
            "masters": [{ "id": "m", "title": "Master", "objects": [text("body", json!("text"))] }],
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [
                { "id": "s1", "title": "One", "master": "m", "objects": [text("body", Json::Null)] },
                { "id": "s2", "title": "Two", "objects": [text("body", Json::Null)] }] }] })
        .to_string(),
    )
    .expect("course");
    Session::new(course)
}

/// The size of the box and of each run of the text on `slide`.
fn sizes(s: &Session, slide: &str) -> (f32, Vec<(String, Option<f32>)>) {
    let slide = s.course.slide(slide).expect("slide");
    let ObjectKind::Text { style, runs, .. } = &slide.object("body").expect("body").0.kind else {
        panic!("not text");
    };
    let runs = runs.iter().map(|r| (r.text.clone(), r.size)).collect();
    (style.size, runs)
}

fn set(s: &mut Session, levels: Json) {
    s.execute(
        "master.set_text_levels",
        &json!({ "master": "m", "levels": levels }),
    )
    .expect("levels");
}

#[test]
fn slide_text_follows_the_levels_until_it_is_changed() {
    let mut s = session();
    let start = s.course.clone();
    set(&mut s, json!([{ "size": 30 }, { "size": 20 }]));
    let second = |size: f32| {
        vec![
            ("First\n".to_owned(), None),
            ("Second".to_owned(), Some(size)),
        ]
    };
    assert_eq!(sizes(&s, "s1"), (30.0, second(20.0)));
    assert_eq!(sizes(&s, "m"), (30.0, second(20.0)));
    // A slide without the master keeps its text.
    assert_eq!(sizes(&s, "s2"), (20.0, Vec::new()));
    let undone = s.undo_len();
    s.execute("edit.undo", &json!({})).expect("undo");
    assert_eq!(undone, 1);
    assert_eq!(s.course, start);

    set(&mut s, json!([{ "size": 30 }, { "size": 20 }]));
    s.execute(
        "text.style_range",
        &json!({ "slide": "s1", "object": "body", "start": 6, "end": 12, "size": 44 }),
    )
    .expect("own size");
    set(&mut s, json!([{ "size": 32 }, { "size": 18 }]));
    assert_eq!(sizes(&s, "s1"), (32.0, second(44.0)));
}

#[test]
fn a_paragraph_takes_the_look_of_its_new_level() {
    let mut s = session();
    set(&mut s, json!([{ "size": 30 }, { "size": 20 }]));
    s.execute(
        "text.set_paragraphs",
        &json!({ "slide": "s1", "object": "body", "start": 1, "end": 2, "level": 0 }),
    )
    .expect("level");
    assert_eq!(sizes(&s, "s1"), (30.0, Vec::new()));
}

#[test]
fn bad_levels_are_refused() {
    let mut s = session();
    for levels in [
        json!([{ "size": 0 }]),
        json!([{}, {}, {}, {}, {}, {}]),
        json!([{ "color": "red" }]),
    ] {
        assert!(
            s.execute(
                "master.set_text_levels",
                &json!({ "master": "m", "levels": levels }),
            )
            .is_err()
        );
    }
}
