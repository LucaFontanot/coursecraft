//! M115: outlines, scene order, question scaffolding, spreadsheets and interactions.

#![allow(clippy::unwrap_used)]

use coursecraft_course::{ObjectKind, Rect, Severity, Slide, outline_from_markdown};
use serde_json::{Value as Json, json};

use crate::Session;

fn run(s: &mut Session, id: &str, p: Json) -> Json {
    match s.execute(id, &p) {
        Ok(v) => v,
        Err(e) => panic!("{id} failed: {e}"),
    }
}

fn import(s: &mut Session, text: &str) -> (Json, Vec<Slide>) {
    let before = s.course.slides().count();
    let outline = outline_from_markdown(text).unwrap();
    let after = s.course.slides().last().unwrap().id.clone();
    let report = run(
        s,
        "course.import_outline",
        json!({ "outline": outline, "after": after }),
    );
    (report, s.course.slides().skip(before).cloned().collect())
}

fn text_of(slide: &Slide, wanted: &str) -> Option<Rect> {
    slide
        .objects
        .iter()
        .find(|o| matches!(&o.kind, ObjectKind::Text { text, .. } if text == wanted))
        .map(|o| o.frame)
}

fn apart(a: &Rect, b: &Rect) -> bool {
    a.x + a.w <= b.x || b.x + b.w <= a.x || a.y + a.h <= b.y || b.y + b.h <= a.y
}

#[test]
fn an_imported_question_keeps_its_text_clear_of_the_answers() {
    for mut s in [Session::blank("Plain"), Session::new_course("Layouts")] {
        let (report, slides) = import(
            &mut s,
            "# A\n## Check\n- Read this first\n- Then this\n? Which one?\n[x] Right\n[ ] Wrong\n",
        );
        assert_eq!(report["body_in_notes"], 0);
        let body = text_of(&slides[0], "Read this first\nThen this").unwrap();
        let size = s.course.slide_size;
        let layout = coursecraft_course::question_layout::question_layout(
            &slides[0],
            size.w as f32,
            size.h as f32,
            &[],
        )
        .unwrap();
        assert!(apart(&body, &layout.prompt), "{body:?} {:?}", layout.prompt);
        for row in &layout.choices {
            assert!(apart(&body, &row.rect), "{body:?} {:?}", row.rect);
        }
    }
}

#[test]
fn a_text_with_no_room_goes_to_the_notes_and_is_counted() {
    let mut text = "# A\n## Check\n".to_owned();
    for _ in 0..30 {
        text.push_str("- One more long line of the text that explains the question\n");
    }
    text.push_str("? Which one?\n[x] Right\n[ ] Wrong\n");
    let (report, slides) = import(&mut Session::new_course("Layouts"), &text);
    assert_eq!(report["body_in_notes"], 1);
    assert_eq!(slides[0].notes.lines().count(), 30);
}

#[test]
fn an_imported_slide_fills_the_places_of_its_layout() {
    let mut s = Session::new_course("Layouts");
    let (_, slides) = import(&mut s, "# A\n## Exits\n- One\n- Two\n");
    let slide = &slides[0];
    assert!(text_of(slide, "Exits").is_some() && text_of(slide, "One\nTwo").is_some());
    assert_eq!(slide.objects.len(), 2);
    for place in s.course.slide_placeholders(slide) {
        assert!(slide.place_is_filled(&place.id), "{} is empty", place.id);
    }
}

#[test]
fn a_scene_moves_and_the_move_can_be_undone() {
    let mut s = Session::blank("Scenes");
    run(&mut s, "scene.add", json!({ "id": "b", "title": "B" }));
    run(&mut s, "scene.add", json!({ "id": "c", "title": "C" }));
    let order = |s: &Session| -> Vec<String> {
        s.course.scenes.iter().map(|sc| sc.id.clone()).collect()
    };
    run(&mut s, "scene.move", json!({ "scene": "c", "index": 0 }));
    assert_eq!(order(&s), ["c", "scene1", "b"]);
    run(&mut s, "scene.move", json!({ "scene": "c", "index": 99 }));
    assert_eq!(order(&s), ["scene1", "b", "c"]);
    s.undo().unwrap();
    assert_eq!(order(&s), ["c", "scene1", "b"]);
    assert!(
        s.execute("scene.move", &json!({ "scene": "x", "index": 0 }))
            .is_err()
    );
}

#[test]
fn a_basic_layout_starts_with_empty_boxes() {
    let mut s = Session::blank("Layout");
    let id = run(
        &mut s,
        "slide.add_from_layout",
        json!({ "layout": "title_content" }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let slide = s.course.slide(&id).unwrap();
    assert_eq!(slide.objects.len(), 2);
    assert!(
        slide
            .objects
            .iter()
            .all(|o| matches!(&o.kind, ObjectKind::Text { text, .. } if text.is_empty()))
    );
}

#[test]
fn a_new_drag_question_asks_above_its_objects() {
    let mut s = Session::new_course("Drag");
    run(
        &mut s,
        "question.insert",
        json!({ "slide": "slide1", "kind": "drag_drop" }),
    );
    let slide = s.course.slide("slide1").unwrap();
    let size = s.course.slide_size;
    let prompt = coursecraft_course::question_layout::question_layout(
        slide,
        size.w as f32,
        size.h as f32,
        &[],
    )
    .unwrap()
    .prompt;
    for object in &slide.objects {
        assert!(apart(&prompt, &object.frame), "{}", object.name);
    }
}

#[test]
fn questions_import_with_semicolons_and_tabs() {
    for separator in [",", ";", "\t"] {
        let csv = "type,question,choice1,choice2,correct\nmultiple_choice,\"One, two; or three?\",A,B,1\n"
            .split('\n')
            .map(|line| match line.split_once('"') {
                Some((head, rest)) => {
                    let (quoted, tail) = rest.split_once('"').unwrap();
                    format!(
                        "{}\"{quoted}\"{}",
                        head.replace(',', separator),
                        tail.replace(',', separator)
                    )
                }
                None => line.replace(',', separator),
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut s = Session::blank("CSV");
        run(&mut s, "bank.import_csv", json!({ "csv": csv }));
        let question = s.course.banks[0].slides[0].question.as_ref().unwrap();
        assert_eq!(question.prompt, "One, two; or three?");
        assert_eq!(question.choices.len(), 2);
    }
}

fn warnings(s: &Session) -> Vec<String> {
    s.course
        .validate()
        .into_iter()
        .filter(|i| i.severity != Severity::Error)
        .map(|i| i.message)
        .collect()
}
