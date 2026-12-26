//! Commands of a course in several languages.

use coursecraft_course::{Course, Object, Slide, Translation};
use coursecraft_format::languages::course_in_language;
use serde_json::json;

use crate::Session;

fn text_object(id: &str, text: &str) -> Object {
    serde_json::from_value(json!({
        "id": id,
        "kind": { "type": "text", "text": text },
        "frame": { "x": 0, "y": 0, "w": 200, "h": 60 },
    }))
    .unwrap()
}

/// One slide `s1` with a greeting, and French for it.
fn session() -> Session {
    let mut course = Session::blank("Course").course;
    let slide = &mut course.scenes[0].slides[0];
    slide.id = "s1".to_owned();
    slide.title = "Welcome".to_owned();
    slide.objects = vec![text_object("t1", "Hello %name%")];
    course.start_slide = None;
    course
        .variables
        .push(serde_json::from_value(json!({ "name": "name", "value": "you" })).unwrap());
    let mut s = Session::new(course);
    s.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    s.execute(
        "language.set_text",
        &json!({ "language": "fr", "id": "slide/s1/object/t1/text", "text": "Bonjour %name%" }),
    )
    .unwrap();
    s
}

fn french_text(course: &Course, slide: &str, object: usize) -> String {
    let french = course_in_language(course, "fr").unwrap();
    let slide: &Slide = french.slide(slide).unwrap();
    match &slide.objects[object].kind {
        coursecraft_course::ObjectKind::Text { text, .. } => text.clone(),
        other => panic!("not a text: {other:?}"),
    }
}

#[test]
fn a_translated_text_is_one_undo_step() {
    let mut s = session();
    assert_eq!(french_text(&s.course, "s1", 0), "Bonjour %name%");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(french_text(&s.course, "s1", 0), "Hello %name%");
    assert_eq!(s.course.languages.len(), 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.course.languages.is_empty());
}

#[test]
fn a_changed_source_shows_the_main_text_and_is_reported() {
    let mut s = session();
    s.execute(
        "text.set",
        &json!({ "slide": "s1", "object": "t1", "text": "Hi %name%" }),
    )
    .unwrap();
    assert_eq!(french_text(&s.course, "s1", 0), "Hi %name%");
    let report = s
        .execute("language.report", &json!({ "language": "fr" }))
        .unwrap();
    assert_eq!(report["out_of_date"], 1);
}

#[test]
fn a_translation_must_keep_its_variables() {
    let mut s = session();
    let before = s.course.clone();
    let refused = s.execute(
        "language.set_text",
        &json!({ "language": "fr", "id": "slide/s1/object/t1/text", "text": "Bonjour" }),
    );
    assert!(refused.is_err());
    assert_eq!(s.course, before);
}

#[test]
fn unknown_ids_languages_and_slots_are_refused() {
    let mut s = session();
    for (command, params) in [
        (
            "language.set_text",
            json!({ "language": "fr", "id": "slide/none/title", "text": "x" }),
        ),
        (
            "language.set_text",
            json!({ "language": "de", "id": "slide/s1/title", "text": "x" }),
        ),
        (
            "language.set_file",
            json!({ "language": "fr", "slot": "slide/s1/object/t1/image", "src": "images/a.png" }),
        ),
        ("language.add", json!({ "language": "FR" })),
        ("language.add", json!({ "language": "en" })),
        ("language.add", json!({ "language": "not a tag" })),
        ("language.remove", json!({ "language": "de" })),
    ] {
        assert!(s.execute(command, &params).is_err(), "{command} {params}");
    }
}

#[test]
fn renaming_a_variable_keeps_the_translation() {
    let mut s = session();
    s.execute(
        "variable.rename",
        &json!({ "name": "name", "new_name": "learner" }),
    )
    .unwrap();
    assert_eq!(french_text(&s.course, "s1", 0), "Bonjour %learner%");
}

#[test]
fn copies_bring_their_translations() {
    let mut s = session();
    let copy = s
        .execute("slide.duplicate", &json!({ "slide": "s1" }))
        .unwrap();
    let id = copy["id"].as_str().unwrap().to_owned();
    assert_eq!(french_text(&s.course, &id, 0), "Bonjour %name%");

    s.execute(
        "object.duplicate",
        &json!({ "slide": "s1", "object": "t1" }),
    )
    .unwrap();
    assert_eq!(french_text(&s.course, "s1", 1), "Bonjour %name%");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course.slide("s1").unwrap().objects.len(), 1);
}

#[test]
fn a_pasted_slide_brings_the_languages_both_courses_have() {
    let from = session();
    let slide = from.course.slide("s1").unwrap().clone();
    let mut languages = coursecraft_format::languages::languages_of_slide(&from.course, &slide);
    let mut german = coursecraft_course::CourseLanguage::new("de");
    german.texts.insert(
        "slide/s1/title".to_owned(),
        Translation {
            source: "Welcome".to_owned(),
            text: "Willkommen".to_owned(),
        },
    );
    languages.push(german);

    let mut to = Session::blank("Other");
    to.execute("variable.add", &json!({ "name": "name", "value": "you" }))
        .unwrap();
    to.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    let pasted = to
        .execute(
            "slide.paste",
            &json!({ "slide": slide, "languages": languages }),
        )
        .unwrap();
    let id = pasted["id"].as_str().unwrap();
    assert_eq!(french_text(&to.course, id, 0), "Bonjour %name%");
    assert_eq!(to.course.languages.len(), 1);
}

#[test]
fn a_course_in_one_language_saves_nothing_new() {
    let s = Session::blank("Plain");
    assert!(!s.course.to_json().unwrap().contains("languages"));
}
