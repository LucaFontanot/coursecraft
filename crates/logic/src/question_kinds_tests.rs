//! How the later question kinds and their options play and are graded.

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player};

fn course(question: Json) -> Course {
    serde_json::from_value(json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "q", "title": "Q", "objects": [], "question": question,
              "player": { "show_submit": true } }] }] }))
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

fn ranking(more: Json) -> Course {
    let mut question = json!({ "kind": "sequence", "prompt": "P", "drop_downs": true,
        "points": 9, "attempts": 0, "choices": [
            { "id": "a", "text": "A" }, { "id": "b", "text": "B" }, { "id": "c", "text": "C" }] });
    if let (Some(question), Some(more)) = (question.as_object_mut(), more.as_object()) {
        question.extend(more.clone());
    }
    course(question)
}

/// The item given the place that belongs to `place`.
fn placed(player: &mut Player<'_>, item: &str, place: &str) -> Vec<Effect> {
    player.handle(&Input::MatchSelected {
        left: item.into(),
        right: Some(place.into()),
    })
}

#[test]
fn a_ranking_waits_for_every_place_and_is_graded_by_them() {
    let c = ranking(json!({}));
    let mut player = started(&c);
    assert_eq!(player.matching_options(), ["a", "b", "c"], "first to last");
    placed(&mut player, "a", "a");
    placed(&mut player, "b", "b");
    let effects = player.handle(&Input::Submit);
    assert_eq!(graded(&effects), None);
    assert!(effects.contains(&Effect::AnswerRequired));
    placed(&mut player, "c", "c");
    assert_eq!(
        graded(&player.handle(&Input::Submit)),
        Some((true, 9)),
        "every item in its place"
    );
}

#[test]
fn a_place_holds_one_item() {
    let c = ranking(json!({}));
    let mut player = started(&c);
    placed(&mut player, "a", "b");
    let effects = placed(&mut player, "b", "b");
    assert!(effects.contains(&Effect::MatchChanged {
        left: "a".into(),
        right: None
    }));
    assert_eq!(player.match_for("a"), None);
    assert_eq!(player.match_for("b"), Some("b"));
}

#[test]
fn a_wrong_ranking_keeps_its_rows_and_gives_points_by_place() {
    let c = ranking(json!({ "scoring": "partial" }));
    let mut player = started(&c);
    let rows = player.sequence_order().to_vec();
    assert_ne!(
        rows,
        ["a", "b", "c"],
        "the rows never stand in the right order"
    );
    placed(&mut player, "a", "a");
    placed(&mut player, "b", "c");
    placed(&mut player, "c", "b");
    assert_eq!(graded(&player.handle(&Input::Submit)), Some((false, 3)));
    assert_eq!(player.sequence_order(), rows);
    assert_eq!(
        player.state().last_response.as_ref(),
        Some(&crate::LearnerResponse::Sequence(vec![
            "a".into(),
            "c".into(),
            "b".into()
        ]))
    );
    // The items are not moved, and an unknown place is refused.
    let moved = player.handle(&Input::SequenceMoved {
        choice: "a".into(),
        to: 2,
    });
    assert!(
        !moved
            .iter()
            .any(|e| matches!(e, Effect::SequenceChanged { .. }))
    );
    placed(&mut player, "a", "nowhere");
    assert_eq!(player.match_for("a"), Some("a"));
}

/// Three objects are the answers; `one` has a `selected` state of its own.
fn picks() -> Course {
    let shape = |id: &str, states: Json| {
        json!({ "id": id, "frame": { "x": 0, "y": 0, "w": 50, "h": 50 }, "states": states,
            "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" } })
    };
    serde_json::from_value(json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [{ "id": "q", "title": "Q",
            "player": { "show_submit": true },
            "objects": [
                shape("one", json!([{ "name": "selected" }])),
                shape("two", json!([])),
                shape("three", json!([]))],
            "question": { "kind": "multiple_response", "prompt": "", "pick_on_slide": true,
                "points": 10, "choices": [
                    { "id": "a", "text": "A", "object": "one", "correct": true },
                    { "id": "b", "text": "B", "object": "two" },
                    { "id": "c", "text": "C", "object": "three", "correct": true }] } }] }] }))
    .expect("course")
}

#[test]
fn a_picked_object_shows_its_selected_state_and_grades_like_a_choice() {
    let c = picks();
    let mut player = started(&c);
    let pick = |player: &mut Player<'_>, choice: &str| {
        player.handle(&Input::SelectChoice {
            choice: choice.into(),
        });
    };
    pick(&mut player, "a");
    pick(&mut player, "b");
    assert_eq!(player.object_state("one"), Some("selected"));
    assert_ne!(player.object_state("two"), Some("selected"), "it has none");
    pick(&mut player, "b");
    pick(&mut player, "c");
    assert_eq!(graded(&player.handle(&Input::Submit)), Some((true, 10)));
    assert_eq!(
        player.state().last_response,
        Some(crate::LearnerResponse::Choices(vec![
            "a".into(),
            "c".into()
        ]))
    );
}

#[test]
fn a_count_keeps_the_digits_it_starts_with_and_is_graded_as_a_number() {
    let c = course(
        json!({ "kind": "numeric", "prompt": "P", "choices": [], "how_many": true,
        "attempts": 0, "numeric_answers": [{ "condition": "equal_to", "value": 7 }] }),
    );
    let mut player = started(&c);
    for (typed, kept) in [
        ("-7", ""),
        ("7.5", "7"),
        (" 12 boxes 3", "12"),
        ("1234567", "123456"),
        ("999999", "999999"),
        ("007", "7"),
        ("0", "0"),
        ("many", ""),
        ("99999999999999999999", "999999"),
    ] {
        player.handle(&Input::TextEntered { text: typed.into() });
        assert_eq!(player.text_entry(), kept, "{typed}");
    }
    player.handle(&Input::TextEntered { text: "7".into() });
    assert_eq!(
        graded(&player.handle(&Input::Submit)).map(|(right, _)| right),
        Some(true)
    );
}
