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
