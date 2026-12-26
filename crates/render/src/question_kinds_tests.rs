//! How the later question kinds are drawn, reached by keyboard and read aloud.

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use serde_json::{Value as Json, json};

use crate::PlayerFrame;
use crate::access::{AccessRole, build_access_tree};
use crate::compose::{Visual, compose};
use crate::focus::FocusTarget;

fn course(question: Json) -> Course {
    serde_json::from_value(json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "q", "title": "Q", "objects": [], "question": question }] }] }))
    .expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

#[test]
fn a_ranking_is_drawn_and_read_as_one_list_per_item() {
    let c = course(
        json!({ "kind": "sequence", "prompt": "P", "drop_downs": true, "choices": [
        { "id": "a", "text": "A" }, { "id": "b", "text": "B" }, { "id": "c", "text": "C" }] }),
    );
    let mut player = started(&c);
    player.handle(&Input::MatchSelected {
        left: "a".into(),
        right: Some("b".into()),
    });
    let items = compose(&player);
    let rows: Vec<(String, String)> = items
        .iter()
        .filter_map(|item| match &item.visual {
            Visual::MatchRow { id, value, .. } => Some((id.clone(), value.clone())),
            _ => None,
        })
        .collect();
    let order: Vec<String> = rows.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(order, player.sequence_order(), "in the player's order");
    assert!(rows.contains(&("a".into(), "2".into())));
    assert!(
        !items
            .iter()
            .any(|item| matches!(item.visual, Visual::SequenceButton { .. }))
    );

    let mut frame = PlayerFrame::new();
    frame.focus_mut().rebuild(&player, false, false, false);
    let tree = build_access_tree(&player, &frame, &items, false, false);
    let node = tree
        .nodes
        .iter()
        .find(|node| node.target == Some(FocusTarget::MatchRow("a".into())))
        .expect("the item's list");
    assert_eq!(node.role, AccessRole::Select);
    assert_eq!(node.label, "A");
    assert_eq!(node.value.as_deref(), Some("b"));
    let labels: Vec<&str> = node
        .options
        .iter()
        .skip(1)
        .map(|(_, l)| l.as_str())
        .collect();
    assert_eq!(labels, ["1", "2", "3"]);
}

#[test]
fn an_answer_picked_on_the_slide_has_no_mark_and_the_top_object_wins() {
    let shape = |id: &str, x: u32| {
        json!({ "id": id, "frame": { "x": x, "y": 200, "w": 200, "h": 200 },
            "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" } })
    };
    let mut c = course(
        json!({ "kind": "multiple_choice", "prompt": "", "pick_on_slide": true, "choices": [
        { "id": "a", "text": "Left", "object": "top", "correct": true },
        { "id": "b", "text": "Right", "object": "under" }] }),
    );
    c.scenes[0].slides[0].objects =
        serde_json::from_value(json!([shape("under", 100), shape("top", 200)])).expect("objects");
    let mut player = started(&c);
    player.handle(&Input::SelectChoice { choice: "a".into() });
    let items = compose(&player);
    let rows: Vec<(Option<bool>, bool)> = items
        .iter()
        .filter_map(|item| match &item.visual {
            Visual::ChoiceRow { ring, selected, .. } => Some((*ring, *selected)),
            _ => None,
        })
        .collect();
    assert_eq!(
        rows,
        [(Some(true), false), (Some(true), true)],
        "drawn from the bottom object to the top one"
    );

    let mut frame = PlayerFrame::new();
    frame.focus_mut().rebuild(&player, false, false, false);
    let tree = build_access_tree(&player, &frame, &items, false, false);
    let node = tree
        .nodes
        .iter()
        .find(|node| node.target == Some(FocusTarget::Choice("a".into())))
        .expect("the answer");
    assert_eq!(node.role, AccessRole::Radio);
    assert_eq!(node.label, "Left");
    assert_eq!(node.checked, Some(true));
}

#[test]
fn a_count_steps_between_its_ends() {
    use crate::count_field::step;
    assert_eq!(step("", true).as_deref(), Some("1"));
    assert_eq!(step("", false).as_deref(), Some("0"));
    assert_eq!(step("9", true).as_deref(), Some("10"));
    assert_eq!(step("0", false), None);
    assert_eq!(step("999999", true), None);
}

#[test]
fn a_count_field_says_how_to_change_it_and_takes_the_arrow_keys() {
    let c = course(
        json!({ "kind": "numeric", "prompt": "Count", "choices": [], "how_many": true,
        "numeric_answers": [{ "condition": "equal_to", "value": 3 }] }),
    );
    let player = started(&c);
    let items = compose(&player);
    let mut frame = PlayerFrame::new();
    frame.focus_mut().rebuild(&player, false, false, false);
    let tree = build_access_tree(&player, &frame, &items, false, false);
    let node = tree
        .nodes
        .iter()
        .find(|node| node.target == Some(FocusTarget::FillIn))
        .expect("the field");
    assert_eq!(node.role, AccessRole::TextBox);
    assert_eq!(node.hint.as_deref(), Some(c.chrome_string("countHint")));
    let action = |key: &str| {
        crate::access::dom_key_action(
            AccessRole::TextBox,
            key,
            &FocusTarget::FillIn,
            egui::Key::ArrowUp,
            false,
            false,
            false,
        )
    };
    assert_eq!(action(&node.key), crate::access::DomKeyAction::Forward);
    assert_eq!(action("fill-in:q"), crate::access::DomKeyAction::Ignore);
}

#[test]
fn the_time_of_a_question_and_of_its_quiz_show_and_are_spoken_together() {
    let mut c = course(
        json!({ "kind": "multiple_choice", "prompt": "P", "time_limit_s": 60, "choices": [
        { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] }),
    );
    c.quiz = Some(
        serde_json::from_value(json!({ "passing_percent": 50, "time_limit_s": 600 }))
            .expect("settings"),
    );
    let mut player = started(&c);
    let tree = |player: &Player<'_>| {
        let mut frame = PlayerFrame::new();
        frame.focus_mut().rebuild(player, false, false, false);
        build_access_tree(player, &frame, &compose(player), false, false)
    };
    let first = tree(&player);
    let timers: Vec<Option<&str>> = first
        .nodes
        .iter()
        .filter(|node| node.role == AccessRole::Timer)
        .map(|node| node.value.as_deref())
        .collect();
    assert_eq!(timers, [Some("1:00"), Some("10:00")]);
    let speak = crate::quiz_time::announcement;
    assert_eq!(
        speak(None, &first).as_deref(),
        Some("Time for this question: 1:00. Time left: 10:00")
    );
    player.handle(&Input::TimeAway { ms: 5_000 });
    let second = tree(&player);
    assert_eq!(speak(Some(&first), &second), None, "not each second");
    player.handle(&Input::TimeAway { ms: 55_000 });
    let third = tree(&player);
    assert_eq!(
        speak(Some(&second), &third).as_deref(),
        Some("Time is up for this question.")
    );
}
