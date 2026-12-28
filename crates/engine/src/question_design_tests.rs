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
