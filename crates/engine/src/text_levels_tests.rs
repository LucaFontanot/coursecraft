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

/// The slide on layout `la` of master `m`, with a second master `n` and its layout `lb`.
fn two_masters() -> Session {
    let mut course = session().course.clone();
    let mut other = course.masters[0].clone();
    other.id = "n".into();
    other.uid.clear();
    other.text_levels = serde_json::from_value(
        json!([{ "size": 40 }, { "size": 24, "list": "bullet", "bullet": "-" }]),
    )
    .expect("levels");
    for (layout, master) in [("la", "m"), ("lb", "n")] {
        let mut copy = course.masters[0].clone();
        copy.id = layout.into();
        copy.uid.clear();
        copy.master = Some(master.into());
        course.masters.push(copy);
    }
    course.masters.insert(1, other);
    course.scenes[0].slides[0].master = Some("la".into());
    let mut s = Session::new(course);
    set(&mut s, json!([{ "size": 30 }, { "size": 20 }]));
    s
}

fn second_list(s: &Session) -> coursecraft_course::ListKind {
    let slide = s.course.slide("s1").expect("slide");
    let ObjectKind::Text { paragraphs, .. } = &slide.object("body").expect("body").0.kind else {
        panic!("not text");
    };
    paragraphs.get(1).map(|p| p.list).unwrap_or_default()
}

fn runs(first: Option<f32>, second: f32) -> Vec<(String, Option<f32>)> {
    vec![
        ("First\n".to_owned(), first),
        ("Second".to_owned(), Some(second)),
    ]
}

#[test]
fn another_master_gives_the_text_its_levels_and_a_reset_all_of_them() {
    use coursecraft_course::ListKind;
    let mut s = two_masters();
    let go = |s: &mut Session, master: &str| {
        s.execute(
            "slide.set_master",
            &json!({ "slides": ["s1"], "master": master }),
        )
        .expect("master");
    };
    go(&mut s, "lb");
    assert_eq!(sizes(&s, "s1"), (40.0, runs(None, 24.0)));
    assert_eq!(second_list(&s), ListKind::Bullet);
    go(&mut s, "la");
    assert_eq!(sizes(&s, "s1"), (30.0, runs(None, 20.0)));
    assert_eq!(second_list(&s), ListKind::None);

    // A list of the author's own stays, until the slide is reset.
    s.execute(
        "text.set_paragraphs",
        &json!({ "slide": "s1", "object": "body", "start": 1, "end": 2, "list": "number" }),
    )
    .expect("list");
    go(&mut s, "lb");
    assert_eq!(second_list(&s), ListKind::Number);
    s.execute("slide.reset_to_master", &json!({ "slide": "s1" }))
        .expect("reset");
    assert_eq!(second_list(&s), ListKind::Bullet);
    assert_eq!(sizes(&s, "s1"), (40.0, runs(None, 24.0)));
}

#[test]
fn another_design_keeps_what_the_author_changed() {
    let mut s = two_masters();
    s.execute(
        "text.style_range",
        &json!({ "slide": "s1", "object": "body", "start": 0, "end": 6, "size": 44 }),
    )
    .expect("own size");
    s.execute(
        "slide.set_design",
        &json!({ "slides": ["s1"], "design": "lb" }),
    )
    .expect("design");
    assert_eq!(sizes(&s, "s1"), (40.0, runs(Some(44.0), 24.0)));
}
