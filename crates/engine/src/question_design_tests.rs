//! A slide design on a question whose answers are objects.

use crate::Session;
use coursecraft_course::{Course, Slide};
use serde_json::json;

fn session(kind: &str) -> Session {
    let course = Course::from_json(include_str!("../../../examples/hello-course/course.json"))
        .expect("the example");
    let mut s = Session::new(course);
    s.execute("slide.add", &json!({ "id": "q", "title": "Q" }))
        .expect("slide");
    s.execute(
        "question.insert",
        &json!({ "slide": "q", "kind": kind, "prompt": "Sort these" }),
    )
    .expect("question");
    s
}

fn slide(s: &Session) -> &Slide {
    s.course.slide("q").expect("slide")
}

fn design(s: &mut Session, name: &str) {
    s.execute(
        "slide.set_design",
        &json!({ "slides": ["q"], "design": format!("builtin:{name}"), "leftovers": "keep" }),
    )
    .expect("design");
}

#[test]
fn a_design_gives_the_title_place_to_the_prompt_and_moves_the_drag_block_as_one() {
    let mut s = session("drag_drop");
    let before = slide(&s).clone();
    design(&mut s, "text-panel");
    let after = slide(&s);
    let q = after.question.as_ref().expect("question");
    let title = s.course.slide_title_placeholder(after).expect("title");
    assert_eq!(q.layout_prompt_frame, Some(title.frame));
    let place = q.answers_frame.expect("answers place");
    let mut moved = Vec::new();
    for old in &before.objects {
        let new = after.objects.iter().find(|o| o.id == old.id).expect("kept");
        assert_eq!((new.frame.w, new.frame.h), (old.frame.w, old.frame.h));
        assert!(new.place.is_none(), "{}", new.name);
        if old.name == "Submit" {
            continue;
        }
        moved.push((new.frame.x - old.frame.x, new.frame.y - old.frame.y));
        assert!(
            new.frame.x >= place.x
                && new.frame.y >= place.y
                && new.frame.x + new.frame.w <= place.x + place.w
                && new.frame.y + new.frame.h <= place.y + place.h,
            "{}: {:?} in {place:?}",
            new.name,
            new.frame
        );
    }
    assert_eq!(moved.len(), 3);
    assert!(moved.iter().all(|d| *d == moved[0]), "{moved:?}");
    s.execute("edit.undo", &json!({})).expect("undo");
    assert_eq!(slide(&s), &before);
}

#[test]
fn a_locked_drag_block_stays_where_the_author_put_it() {
    let mut s = session("drag_drop");
    let item = slide(&s).question.as_ref().expect("question").drag_items[0]
        .item
        .clone();
    s.execute(
        "object.lock",
        &json!({ "slide": "q", "objects": [item], "locked": true }),
    )
    .expect("lock");
    let frames = |s: &Session| -> Vec<_> { slide(s).objects.iter().map(|o| o.frame).collect() };
    let before = frames(&s);
    design(&mut s, "text-panel");
    assert_eq!(frames(&s), before);
}

fn overlap(a: coursecraft_course::Rect, b: coursecraft_course::Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn answers_never_cover_the_submit_button_of_a_design() {
    for kind in ["essay", "likert", "drag_drop", "hotspot"] {
        for name in ["text-panel", "picture-top"] {
            let mut s = session(kind);
            design(&mut s, name);
            let slide = slide(&s);
            let submit = slide
                .objects
                .iter()
                .find(|o| o.name == "Submit")
                .expect("submit")
                .frame;
            let q = slide.question.as_ref().expect("question");
            let answers = q.answers_frame.expect("answers place");
            assert!(!overlap(answers, submit), "{kind} {name}: {answers:?}");
            for o in slide.objects.iter().filter(|o| o.name != "Submit") {
                assert!(!overlap(o.frame, submit), "{kind} {name}: {}", o.name);
            }
        }
    }
}

#[test]
fn a_hotspot_picture_shrinks_into_the_design_with_its_regions() {
    let mut s = session("hotspot");
    s.execute(
        "question.add_region",
        &json!({ "slide": "q", "x": 340, "y": 270, "w": 80, "h": 36, "correct": true }),
    )
    .expect("region");
    let relative = |s: &Session| -> [f32; 4] {
        let slide = slide(s);
        let q = slide.question.as_ref().expect("question");
        let image = q.hotspot_image.as_deref().expect("image");
        let f = slide.object(image).expect("image object").0.frame;
        let r = q.regions.last().expect("region");
        [(r.x - f.x) / f.w, (r.y - f.y) / f.h, r.w / f.w, r.h / f.h]
    };
    let before = relative(&s);
    design(&mut s, "picture-top");
    for (a, b) in before.iter().zip(relative(&s)) {
        assert!((a - b).abs() < 1e-3, "{before:?}");
    }
    let slide = slide(&s);
    let q = slide.question.as_ref().expect("question");
    let image = slide
        .object(q.hotspot_image.as_deref().expect("image"))
        .expect("object")
        .0
        .frame;
    let place = q.answers_frame.expect("place");
    assert!(image.y >= place.y - 0.1 && image.y + image.h <= place.y + place.h + 0.1);
}

fn correct_card_texts(s: &Session) -> Vec<String> {
    let slide = slide(s);
    let id = slide
        .question
        .as_ref()
        .and_then(|q| q.correct_layer.clone());
    slide
        .layers
        .iter()
        .filter(|l| Some(&l.id) == id.as_ref())
        .flat_map(|l| &l.objects)
        .filter_map(|o| match &o.kind {
            coursecraft_course::ObjectKind::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn a_question_without_a_right_answer_never_says_correct() {
    let graded = ["Correct!", "That's the right answer."];
    let survey = ["Thank you!", "Your answer has been saved."];
    for layouts in [false, true] {
        for kind in ["likert", "short_answer", "essay"] {
            let mut s = session(kind);
            if layouts {
                s.execute("feedback_layouts.init", &json!({}))
                    .expect("init");
                s.execute("question.add_feedback_layers", &json!({ "slide": "q" }))
                    .expect("layers");
            }
            assert_eq!(correct_card_texts(&s), survey, "{kind}");
            s.execute(
                "question.set_kind",
                &json!({ "slide": "q", "kind": "fill_in" }),
            )
            .expect("graded");
            assert_eq!(correct_card_texts(&s), graded, "{kind}");
            s.execute("question.set_kind", &json!({ "slide": "q", "kind": kind }))
                .expect("survey");
            assert_eq!(correct_card_texts(&s), survey, "{kind}");
        }
    }
    assert_eq!(correct_card_texts(&session("multiple_choice")), graded);
}
