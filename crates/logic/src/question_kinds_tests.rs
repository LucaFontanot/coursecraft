//! How the later question kinds and their options play and are graded.

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player};

fn course(question: Json) -> Course {
    serde_json::from_value(json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "q", "title": "Q", "objects": [], "question": question }] }] }))
    .expect("course")
}

/// The course's player on its first slide, started.
fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

/// Correct and points of the answer the effects report.
fn graded(effects: &[Effect]) -> Option<(bool, u32)> {
    effects.iter().find_map(|effect| match effect {
        Effect::QuestionAnswered {
            correct, points, ..
        } => Some((*correct, *points)),
        _ => None,
    })
}

#[test]
fn a_number_inside_the_tolerance_is_right() {
    for (language, typed, right) in [
        ("en", "5.1", true),
        ("en", "4.9", true),
        ("en", "5.2", false),
        ("it", "5,1", true),
    ] {
        let mut c = course(json!({ "kind": "numeric", "prompt": "P", "choices": [],
            "numeric_answers": [{ "condition": "equal_to", "value": 5, "tolerance": 0.1 }] }));
        c.language = Some(language.to_owned());
        let mut player = started(&c);
        player.handle(&Input::TextEntered { text: typed.into() });
        assert_eq!(
            graded(&player.handle(&Input::Submit)).map(|(correct, _)| correct),
            Some(right),
            "{language} {typed}"
        );
    }
}
