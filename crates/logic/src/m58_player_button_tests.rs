//! M58: triggers on the player's own Next, Previous, Submit and Menu buttons.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Course, PlayerButton, Value};
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player};

/// Three slides. `second` is merged into the second one, where the tests press buttons.
fn course(player: Json, second: Json) -> Course {
    let mut slide = json!({ "id": "s2", "title": "Two", "duration_ms": 5000 });
    for (key, value) in second.as_object().expect("an object") {
        slide[key.as_str()] = value.clone();
    }
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Buttons",
        "player": player,
        "variables": [{ "name": "n", "value": 0 }, { "name": "ok", "value": false }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            slide,
            { "id": "s3", "title": "Three", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn on(button: &str, replace: bool, action: Json) -> Json {
    json!({
        "when": { "event": "player_button_pressed", "button": button, "replace": replace },
        "action": action
    })
}

fn add() -> Json {
    json!({ "action": "set_variable", "variable": "n", "op": "add", "value": 1 })
}

fn at_second(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player.handle(&Input::Jump { slide: "s2".into() });
    assert_eq!(slide(&player), "s2");
    player
}

fn slide<'p>(player: &'p Player<'_>) -> &'p str {
    player.current_slide().map_or("", |s| s.id.as_str())
}

fn n(player: &Player<'_>) -> f64 {
    match player.variable("n") {
        Some(Value::Number(n)) => *n,
        other => panic!("n is {other:?}"),
    }
}

#[test]
fn a_trigger_runs_before_the_button_goes_on() {
    let c = course(
        json!({}),
        json!({ "triggers": [on("next", false, add()), on("previous", false, add())] }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    assert_eq!((slide(&p), n(&p)), ("s3", 1.0));
    p.handle(&Input::Previous);
    assert_eq!((slide(&p), n(&p)), ("s2", 1.0), "s3 has no trigger");
    p.handle(&Input::Previous);
    assert_eq!((slide(&p), n(&p)), ("s1", 2.0));
}

#[test]
fn a_replace_trigger_takes_the_place_of_the_button_for_a_swipe_too() {
    let c = course(json!({}), json!({ "triggers": [on("next", true, add())] }));
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    p.handle(&Input::SwipeNext);
    assert_eq!((slide(&p), n(&p)), ("s2", 2.0));
    p.handle(&Input::Previous);
    assert_eq!(slide(&p), "s1", "only Next is replaced");
}

#[test]
fn a_replace_trigger_that_does_not_run_leaves_the_button_its_job() {
    let mut conditional = on("next", true, add());
    conditional["condition"] =
        json!({ "compare": { "variable": "ok", "op": "eq", "value": true } });
    let mut disabled = on("next", true, add());
    disabled["disabled"] = json!(true);
    let c = course(json!({}), json!({ "triggers": [conditional, disabled] }));
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    assert_eq!((slide(&p), n(&p)), ("s3", 0.0));

    let mut p = at_second(&c);
    p.handle(&Input::SetVariable {
        variable: "ok".into(),
        value: Value::Bool(true),
    });
    p.handle(&Input::Next);
    assert_eq!((slide(&p), n(&p)), ("s2", 1.0));
}

#[test]
fn a_trigger_that_leaves_the_slide_wins_over_the_button() {
    let jump = json!({ "action": "jump_to_slide", "target": { "id": "s1" } });
    let c = course(json!({}), json!({ "triggers": [on("next", false, jump)] }));
    let mut p = at_second(&c);
    let effects = p.handle(&Input::Next);
    assert_eq!(slide(&p), "s1");
    let entered = effects
        .iter()
        .filter(|e| matches!(e, Effect::SlideEntered { .. }))
        .count();
    assert_eq!(entered, 1);
}

#[test]
fn a_locked_or_hidden_button_is_not_pressed() {
    let c = course(
        json!({ "next_requires": { "kind": "timeline_ends" } }),
        json!({ "triggers": [on("next", true, add())] }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    assert_eq!(n(&p), 0.0, "locked");
    p.handle(&Input::Tick { ms: 5000 });
    p.handle(&Input::Next);
    assert_eq!(n(&p), 1.0);

    let c = course(
        json!({ "show_nav": false }),
        json!({ "triggers": [on("next", true, add())] }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    assert_eq!(n(&p), 0.0, "turned off");
}

#[test]
fn a_dialog_layer_holds_the_buttons_and_an_open_layer_answers_them() {
    let layers = |presentation: &str| {
        json!({
            "triggers": [
                { "when": { "event": "timeline_starts" }, "action": { "action": "show_layer", "layer": "l1" } }
            ],
            "layers": [{
                "id": "l1", "name": "L1", "duration_ms": 5000, "presentation": presentation,
                "triggers": [on("next", true, add())]
            }]
        })
    };
    let c = course(json!({}), layers("dialog"));
    let mut p = at_second(&c);
    p.handle(&Input::Next);
    assert_eq!((slide(&p), n(&p)), ("s2", 0.0));

    let c = course(json!({}), layers("standard"));
    let mut p = at_second(&c);
    assert!(p.player_button_listens(PlayerButton::Next));
    p.handle(&Input::Next);
    assert_eq!((slide(&p), n(&p)), ("s2", 1.0));
}

#[test]
fn the_menu_opens_unless_a_trigger_replaces_it() {
    let c = course(json!({}), json!({ "triggers": [on("menu", false, add())] }));
    let mut p = at_second(&c);
    assert!(p.player_button_listens(PlayerButton::Menu));
    p.handle(&Input::Menu);
    assert_eq!((p.menu_requests(), n(&p)), (1, 1.0));

    let c = course(json!({}), json!({ "triggers": [on("menu", true, add())] }));
    let mut p = at_second(&c);
    p.handle(&Input::Menu);
    assert_eq!((p.menu_requests(), n(&p)), (0, 1.0));

    let c = course(
        json!({ "show_menu": false }),
        json!({ "triggers": [on("menu", false, add())] }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Menu);
    assert_eq!((p.menu_requests(), n(&p)), (0, 0.0));
}

#[test]
fn submit_runs_its_triggers_before_the_grade_or_in_its_place() {
    let question = |replace: bool| {
        json!({
            "question": {
                "kind": "multiple_choice", "prompt": "Q?", "points": 10,
                "choices": [
                    { "id": "a", "text": "A", "correct": true },
                    { "id": "b", "text": "B" }
                ]
            },
            "triggers": [
                on("submit", replace, add()),
                { "when": { "event": "submit" }, "action": add() }
            ]
        })
    };
    let settings = json!({ "show_submit": true });
    let c = course(settings.clone(), question(false));
    let mut p = at_second(&c);
    p.handle(&Input::Submit);
    assert_eq!(n(&p), 1.0, "nothing chosen: pressed, but not submitted");
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    assert_eq!(n(&p), 3.0);
    assert!(p.state().answers.contains_key("s2"));

    let c = course(settings, question(true));
    let mut p = at_second(&c);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    assert_eq!(n(&p), 1.0);
    assert!(!p.state().answers.contains_key("s2"), "not graded");
}

#[test]
fn the_event_saves_replace_only_when_set() {
    let c = course(
        json!({}),
        json!({ "triggers": [on("next", false, add()), on("menu", true, add())] }),
    );
    let whens: Vec<Json> = c.scenes[0].slides[1]
        .triggers
        .iter()
        .map(|t| serde_json::to_value(&t.when).expect("json"))
        .collect();
    assert_eq!(
        whens,
        [
            json!({ "event": "player_button_pressed", "button": "next" }),
            json!({ "event": "player_button_pressed", "button": "menu", "replace": true }),
        ]
    );
}

/// How often the question on the second slide was graded.
fn attempts(player: &Player<'_>) -> u32 {
    player.state().answers.get("s2").map_or(0, |a| a.attempts)
}

#[test]
fn one_press_of_submit_grades_once() {
    let grade = || json!({ "action": "submit_question" });
    let slide = |more: Json| {
        let mut triggers = vec![on("submit", false, grade())];
        triggers.extend(more.as_array().expect("a list").iter().cloned());
        json!({
            "question": {
                "kind": "multiple_choice", "prompt": "Q?", "points": 10, "attempts": 0,
                "choices": [
                    { "id": "a", "text": "A", "correct": true },
                    { "id": "b", "text": "B" }
                ]
            },
            "triggers": triggers
        })
    };
    let on_submit = json!([
        { "when": { "event": "submit" }, "action": grade() },
        { "when": { "event": "submit" }, "action": add() }
    ]);
    for more in [json!([]), on_submit] {
        let has_more = more != json!([]);
        let c = course(json!({ "show_submit": true }), slide(more));
        let mut p = at_second(&c);
        let effects = p.handle(&Input::Submit);
        let asked = effects
            .iter()
            .filter(|e| matches!(e, Effect::AnswerRequired))
            .count();
        assert_eq!((attempts(&p), asked), (0, 1), "no answer: asked for once");
        for press in 1..=2 {
            p.handle(&Input::SelectChoice { choice: "b".into() });
            p.handle(&Input::Submit);
            assert_eq!(attempts(&p), press);
        }
        assert_eq!(
            n(&p),
            if has_more { 2.0 } else { 0.0 },
            "submit still fires"
        );
    }
}

#[test]
fn two_submit_triggers_that_grade_use_one_attempt() {
    let grade = json!({ "when": { "event": "submit" }, "action": { "action": "submit_question" } });
    let question = |attempts: u32, more: Json| {
        let mut question = json!({
            "kind": "multiple_choice", "prompt": "Q?", "points": 10, "attempts": attempts,
            "choices": [
                { "id": "a", "text": "A", "correct": true },
                { "id": "b", "text": "B" }
            ]
        });
        for (key, value) in more.as_object().expect("an object") {
            question[key.as_str()] = value.clone();
        }
        question
    };
    let c = course(
        json!({ "show_submit": true }),
        json!({ "question": question(0, json!({})), "triggers": [grade.clone(), grade] }),
    );
    let mut p = at_second(&c);
    for press in 1..=2 {
        p.handle(&Input::SelectChoice { choice: "b".into() });
        p.handle(&Input::Submit);
        assert_eq!(attempts(&p), press);
    }

    // Feedback in a dialog does not hold back the event of the press that opened it.
    let c = course(
        json!({ "show_submit": true }),
        json!({
            "question": question(1, json!({ "correct_layer": "yes" })),
            "layers": [{
                "id": "yes", "name": "Yes", "duration_ms": 5000, "presentation": "dialog"
            }],
            "triggers": [
                on("submit", false, json!({ "action": "submit_question" })),
                { "when": { "event": "submit" }, "action": add() }
            ]
        }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    assert!(p.dialog_layer_open());
    assert_eq!((attempts(&p), n(&p)), (1, 1.0));
    p.handle(&Input::Submit);
    assert_eq!(
        (attempts(&p), n(&p)),
        (1, 1.0),
        "the dialog holds the next press"
    );
}

#[test]
fn a_press_without_an_answer_leaves_later_grades_alone() {
    let grade = json!({ "action": "submit_question" });
    let c = course(
        json!({ "show_submit": true }),
        json!({
            "question": {
                "kind": "multiple_choice", "prompt": "Q?", "points": 10, "attempts": 0,
                "choices": [
                    { "id": "a", "text": "A", "correct": true },
                    { "id": "b", "text": "B" }
                ]
            },
            "objects": [{
                "id": "check", "kind": { "type": "button", "label": "Check" },
                "frame": { "x": 0, "y": 0, "w": 100, "h": 40 }
            }],
            "triggers": [
                on("submit", false, grade.clone()),
                { "when": { "event": "click", "object": "check" }, "action": grade }
            ]
        }),
    );
    let mut p = at_second(&c);
    p.handle(&Input::Submit);
    assert_eq!(attempts(&p), 0);
    for press in 1..=3 {
        p.handle(&Input::SelectChoice { choice: "b".into() });
        p.handle(&Input::Click {
            object: "check".into(),
        });
        assert_eq!(attempts(&p), press);
    }
}
