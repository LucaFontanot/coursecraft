//! M58: the navigation rules of one slide: going on by itself, the conditions that lock
//! Next and Previous, slides that are not counted and questions left out of the review.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::{Course, Value};
use serde_json::{Value as Json, json};

use crate::{Input, Player};

/// Three slides. `second` is merged into the second one.
fn course(player: Json, second: Json) -> Course {
    let mut slide = json!({ "id": "s2", "title": "Two", "duration_ms": 5000 });
    for (key, value) in second.as_object().expect("an object") {
        slide[key.as_str()] = value.clone();
    }
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Rules",
        "player": player,
        "variables": [{ "name": "ok", "value": false }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            slide,
            { "id": "s3", "title": "Three", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn at_second(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player.handle(&Input::Next);
    assert_eq!(slide(&player), "s2");
    player
}

fn slide<'p>(player: &'p Player<'_>) -> &'p str {
    player.current_slide().map_or("", |s| s.id.as_str())
}

fn set_ok(player: &mut Player<'_>, value: bool) {
    player.handle(&Input::SetVariable {
        variable: "ok".into(),
        value: Value::Bool(value),
    });
}

fn ok_is_true() -> Json {
    json!({ "compare": { "variable": "ok", "op": "eq", "value": true } })
}

fn question() -> Json {
    json!({
        "kind": "multiple_choice", "prompt": "Q?", "points": 10,
        "choices": [
            { "id": "a", "text": "A", "correct": true },
            { "id": "b", "text": "B" }
        ]
    })
}

#[test]
fn a_slide_goes_on_when_its_timeline_ends() {
    let c = course(json!({}), json!({ "player": { "auto_advance": true } }));
    let mut p = at_second(&c);
    p.handle(&Input::Tick { ms: 4000 });
    assert_eq!(slide(&p), "s2");
    p.handle(&Input::Tick { ms: 1000 });
    assert_eq!(slide(&p), "s3");
    p.handle(&Input::Tick { ms: 5000 });
    assert_eq!(slide(&p), "s3", "the other slides wait for the learner");
}

#[test]
fn the_last_slide_stays() {
    let mut c = course(json!({}), json!({}));
    c.slide_mut("s3").expect("s3").player =
        serde_json::from_value(json!({ "auto_advance": true })).expect("overrides");
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Tick { ms: 5000 });
    assert_eq!(slide(&p), "s3");
}

#[test]
fn going_on_waits_for_the_lock_on_next() {
    let c = course(
        json!({}),
        json!({ "player": { "auto_advance": true, "next_when": ok_is_true() } }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Tick { ms: 5000 });
    assert_eq!(slide(&p), "s2");
    set_ok(&mut p, true);
    assert_eq!(slide(&p), "s3");
}

#[test]
fn going_on_waits_for_an_open_question() {
    let c = course(
        json!({ "show_submit": true }),
        json!({ "question": question(), "player": { "auto_advance": true } }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Tick { ms: 5000 });
    assert_eq!(slide(&p), "s2");
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    p.handle(&Input::Tick { ms: 100 });
    assert_eq!(slide(&p), "s3");
}

#[test]
fn going_on_waits_for_a_dialog() {
    let c = course(
        json!({}),
        json!({
            "player": { "auto_advance": true },
            "layers": [{ "id": "talk", "name": "Talk", "duration_ms": 1000, "presentation": "dialog" }],
            "triggers": [{
                "when": { "event": "timeline_ends" },
                "action": { "action": "show_layer", "layer": "talk" }
            }]
        }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Tick { ms: 500 });
    assert_eq!(slide(&p), "s2");
}

#[test]
fn next_opens_with_its_condition_for_the_button_and_the_swipe() {
    let c = course(
        json!({}),
        json!({ "player": { "next_when": ok_is_true() } }),
    );
    for input in [Input::Next, Input::SwipeNext] {
        let mut p = at_second(&c);
        assert!(!p.can_next() && !p.can_swipe_next() && p.can_previous());
        p.handle(&input);
        assert_eq!(slide(&p), "s2");
        set_ok(&mut p, true);
        assert!(p.can_next() && p.can_swipe_next());
        set_ok(&mut p, false);
        assert!(!p.can_next(), "the condition is read all the time");
        set_ok(&mut p, true);
        p.handle(&input);
        assert_eq!(slide(&p), "s3");
    }
}

#[test]
fn both_rules_must_let_next_go() {
    let c = course(
        json!({ "next_requires": { "kind": "timeline_ends" } }),
        json!({ "player": { "next_requires": { "kind": "timeline_ends" }, "next_when": ok_is_true() } }),
    );
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Jump { slide: "s2".into() });
    set_ok(&mut p, true);
    assert!(!p.can_next(), "the timeline has not ended");
    p.handle(&Input::Tick { ms: 5000 });
    assert!(p.can_next());
}

#[test]
fn previous_opens_with_its_condition_for_the_button_and_the_swipe() {
    let c = course(
        json!({}),
        json!({ "player": { "previous_when": ok_is_true() } }),
    );
    for input in [Input::Previous, Input::SwipePrevious] {
        let mut p = at_second(&c);
        assert!(!p.can_previous() && !p.can_swipe_previous() && p.can_next());
        p.handle(&input);
        assert_eq!(slide(&p), "s2");
        set_ok(&mut p, true);
        p.handle(&input);
        assert_eq!(slide(&p), "s1");
    }
}

#[test]
fn a_slide_that_is_not_counted_has_no_number() {
    let c = course(json!({}), json!({ "player": { "uncounted": true } }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    assert_eq!(p.slide_number(), Some((1, 2)));
    p.handle(&Input::Next);
    assert_eq!(p.slide_number(), None);
    p.handle(&Input::Next);
    assert_eq!(p.slide_number(), Some((2, 2)));
}

#[test]
fn the_built_in_numbers_leave_out_a_slide_that_is_not_counted() {
    let text = "%Course.SlideNumber%/%Course.TotalSlides% %Course.SlidesViewed% %Course.Progress% %Scene.SlideNumber%/%Scene.TotalSlides% %Menu.SlideNumber%/%Menu.TotalSlides%";
    let c = course(json!({}), json!({ "player": { "uncounted": true } }));
    let mut p = at_second(&c);
    assert_eq!(p.display_text(text), "1/2 1 50 1/2 1/2");
    p.handle(&Input::Next);
    assert_eq!(p.display_text(text), "2/2 2 100 2/2 2/2");
}

#[test]
fn a_review_leaves_out_a_question_that_is_not_shown_in_it() {
    let review = |hidden: bool| {
        let mut c = course(
            json!({ "show_submit": true }),
            json!({ "question": question(), "player": { "skip_in_review": hidden } }),
        );
        let end = c.slide_mut("s3").expect("s3");
        end.triggers = serde_json::from_value(json!([{
            "when": { "event": "key_pressed", "key": "r" },
            "action": { "action": "review_quiz" }
        }]))
        .expect("triggers");
        let mut p = at_second(&c);
        p.handle(&Input::SelectChoice { choice: "a".into() });
        p.handle(&Input::Submit);
        p.handle(&Input::Next);
        assert_eq!(slide(&p), "s3");
        p.handle(&Input::KeyPressed { key: "r".into() });
        (p.is_reviewing(), slide(&p).to_owned())
    };
    assert_eq!(review(false), (true, "s2".to_owned()));
    assert_eq!(review(true), (false, "s3".to_owned()));
}

#[test]
fn a_question_without_attempts_left_holds_no_lock() {
    let mut asked = question();
    asked["attempts"] = json!(1);
    let c = course(
        json!({ "show_submit": true }),
        json!({
            "question": asked,
            "player": { "next_when": ok_is_true(), "previous_when": ok_is_true() }
        }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    assert!(!p.can_next(), "answered right: the lock is the author's");

    let mut p = at_second(&c);
    p.handle(&Input::SelectChoice { choice: "b".into() });
    assert!(!p.can_next() && !p.can_previous(), "still open");
    p.handle(&Input::Submit);
    assert!(p.can_next() && p.can_previous());
}

#[test]
fn a_question_out_of_time_holds_no_lock() {
    let mut c = course(
        json!({}),
        json!({ "question": question(), "player": { "next_when": ok_is_true() } }),
    );
    c.quiz = serde_json::from_value(json!({ "passing_percent": 50, "time_limit_s": 60 }))
        .expect("quiz settings");
    let mut p = at_second(&c);
    p.handle(&Input::Tick { ms: 59_000 });
    assert!(!p.can_next());
    p.handle(&Input::Tick { ms: 1000 });
    assert!(p.quiz_time_over());
    assert!(p.can_next());
}
