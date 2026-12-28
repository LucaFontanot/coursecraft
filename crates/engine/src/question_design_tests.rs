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

fn frame_of(s: &Session, id: &str) -> coursecraft_course::Rect {
    slide(s).object(id).expect("object").0.frame
}

#[test]
fn a_design_moves_the_states_of_a_drag_item_and_leaves_a_heading_label() {
    let mut s = session("drag_drop");
    let item = slide(&s).question.as_ref().expect("q").drag_items[0]
        .item
        .clone();
    let mut at = frame_of(&s, &item);
    at.x += 10.0;
    s.execute(
        "object.add_state",
        &json!({ "slide": "q", "object": item, "state": { "name": "hover" } }),
    )
    .expect("add state");
    s.execute(
        "object.patch_state",
        &json!({ "slide": "q", "object": item, "name": "hover", "patch": { "frame": at } }),
    )
    .expect("state");
    let label = slide(&s)
        .objects
        .iter()
        .find(|o| matches!(o.kind, coursecraft_course::ObjectKind::Text { .. }))
        .expect("label")
        .id
        .clone();
    s.execute(
        "object.update",
        &json!({ "slide": "q", "object": label, "patch": { "kind": { "text_style": "heading1" } } }),
    )
    .ok();
    let before = (frame_of(&s, &item), frame_of(&s, &label));
    design(&mut s, "text-panel");
    let after = (frame_of(&s, &item), frame_of(&s, &label));
    assert_ne!(before.0, after.0);
    assert!((after.1.x - before.1.x - (after.0.x - before.0.x)).abs() < 0.1);
    let hover = slide(&s)
        .object(&item)
        .expect("item")
        .0
        .states
        .iter()
        .find_map(|st| st.frame)
        .expect("hover frame");
    assert!(
        (hover.x - after.0.x - 10.0).abs() < 0.1,
        "{hover:?} {after:?}"
    );
}

#[test]
fn changing_the_kind_leaves_nothing_the_new_kind_cannot_use() {
    let mut s = session("multiple_choice");
    s.execute(
        "question.set_feedback_mode",
        &json!({ "slide": "q", "mode": "by_choice" }),
    )
    .expect("by choice");
    s.execute("question.add_try_again_layer", &json!({ "slide": "q" }))
        .expect("retry");
    let first = slide(&s).question.as_ref().expect("q").choices[0]
        .id
        .clone();
    s.execute(
        "trigger.add",
        &json!({ "slide": "q", "trigger": {
            "when": { "event": "choice_selected", "choice": first },
            "action": { "action": "complete_course", "status": "completed" }
        } }),
    )
    .expect("trigger");
    let waits = |s: &Session| {
        slide(s)
            .triggers
            .iter()
            .filter(|t| matches!(t.when, coursecraft_course::Event::ChoiceSelected { .. }))
            .count()
    };
    s.execute(
        "question.set_kind",
        &json!({ "slide": "q", "kind": "multiple_response" }),
    )
    .expect("multiple response");
    assert_eq!(waits(&s), 1, "the answer is still there");
    let q = slide(&s).question.as_ref().expect("q");
    assert_eq!(
        q.feedback_mode(),
        coursecraft_course::FeedbackMode::ByQuestion
    );
    s.execute(
        "question.set_kind",
        &json!({ "slide": "q", "kind": "likert" }),
    )
    .expect("likert");
    assert_eq!(waits(&s), 0);
    let q = slide(&s).question.as_ref().expect("q");
    assert_eq!((q.attempts, q.try_again_layer.as_ref()), (1, None));
}

#[test]
fn deleting_a_question_takes_its_choice_triggers() {
    let mut s = session("multiple_choice");
    s.execute(
        "trigger.add",
        &json!({ "slide": "q", "trigger": {
            "when": { "event": "choice_selected" }, "action": { "action": "complete_course", "status": "completed" }
        } }),
    )
    .expect("trigger");
    s.execute("question.delete", &json!({ "slide": "q" }))
        .expect("delete");
    assert!(slide(&s).triggers.is_empty(), "{:?}", slide(&s).triggers);
}

#[test]
fn a_bank_question_has_no_second_submit_button() {
    for bar in [false, true] {
        let mut s = session("essay");
        s.execute("course.set_player", &json!({ "show_submit": bar }))
            .expect("player");
        s.execute("bank.create", &json!({ "title": "Bank" }))
            .expect("bank");
        let bank = s.course.banks[0].id.clone();
        let id = s
            .execute(
                "bank.add_question",
                &json!({ "bank": bank, "kind": "essay" }),
            )
            .expect("question")["id"]
            .as_str()
            .expect("id")
            .to_owned();
        let slide = s.course.slide(&id).expect("slide");
        assert_eq!(slide.objects.iter().any(|o| o.name == "Submit"), !bar);
        assert_eq!(slide.triggers.is_empty(), bar);
    }
}

#[test]
fn an_imported_word_bank_title_does_not_name_the_answers() {
    let mut s = session("essay");
    s.execute(
        "bank.import_csv",
        &json!({ "csv": "type,question,correct\nword_bank,The cat {sat} on the mat.,ran;slept\n" }),
    )
    .expect("import");
    let title = &s.course.banks[0].slides[0].title;
    assert_eq!(title, "The cat _____ on the mat.");
}

#[test]
fn a_fill_in_typed_into_an_object_has_no_answer_block_to_move() {
    let mut s = session("fill_in");
    s.execute("variable.add", &json!({ "name": "typed", "value": "" }))
        .expect("variable");
    let q = slide(&s).question.clone().expect("q");
    s.execute(
        "object.add",
        &json!({ "slide": "q", "id": "entry", "kind": { "type": "text_entry", "variable": "typed" },
                 "frame": { "x": 100, "y": 300, "w": 300, "h": 50 } }),
    )
    .expect("entry");
    let q = coursecraft_course::Question {
        input_object: Some("entry".into()),
        ..q
    };
    s.execute("question.set", &json!({ "slide": "q", "question": q }))
        .expect("bind");
    let frame = json!({ "x": 100, "y": 200, "w": 300, "h": 80 });
    assert!(
        s.execute(
            "question.set_rows_frame",
            &json!({ "slide": "q", "frame": frame })
        )
        .is_err()
    );
}
