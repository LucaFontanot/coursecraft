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

/// The ring of the picked answer and the row it is drawn on, for a slide with one shape as
/// an answer.
fn picked(object: Json, triggers: Json) -> (Option<bool>, egui::Rect, f32) {
    let mut c = course(
        json!({ "kind": "multiple_choice", "prompt": "", "pick_on_slide": true, "choices": [
        { "id": "a", "text": "Left", "object": "shape", "correct": true },
        { "id": "b", "text": "Right" }] }),
    );
    let slide = &mut c.scenes[0].slides[0];
    slide.objects = vec![serde_json::from_value(object).expect("object")];
    slide.triggers = serde_json::from_value(triggers).expect("triggers");
    let mut player = started(&c);
    player.handle(&Input::SelectChoice { choice: "a".into() });
    let items = compose(&player);
    items
        .iter()
        .find_map(|item| match item.visual {
            Visual::ChoiceRow {
                ring,
                object_backed: true,
                ..
            } => Some((ring, item.rect, item.rotation)),
            _ => None,
        })
        .expect("the answer")
}

fn shape_with(more: Json) -> Json {
    let mut shape = json!({ "id": "shape", "frame": { "x": 100, "y": 200, "w": 200, "h": 100 },
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" } });
    let Json::Object(more) = more else {
        panic!("an object: {more}");
    };
    shape.as_object_mut().expect("map").extend(more);
    shape
}

#[test]
fn a_picked_object_has_a_ring_unless_it_shows_its_selected_state() {
    let states = json!({ "states": [{ "name": "selected", "fill": "#FF0000" },
        { "name": "lit", "fill": "#FFFF00" }] });
    let put = |state: &str| {
        json!([{ "when": { "event": "timeline_starts" },
            "action": { "action": "change_state", "object": "shape", "state": state } }])
    };
    let ring = |triggers: Json| picked(shape_with(states.clone()), triggers).0;
    assert_eq!(ring(json!([])), Some(false), "its own look shows the pick");
    assert_eq!(
        ring(put("lit")),
        Some(true),
        "another state hides that look"
    );
    assert_eq!(ring(put("hidden")), Some(false), "nothing to ring");
    assert_eq!(picked(shape_with(json!({})), json!([])).0, Some(true));
}

#[test]
fn the_ring_of_a_picked_object_turns_with_it() {
    let (_, rect, rotation) = picked(shape_with(json!({ "rotation": 30 })), json!([]));
    assert_eq!(rotation, 30.0);
    assert_eq!(
        rect,
        egui::Rect::from_min_size(egui::pos2(100.0, 200.0), egui::vec2(200.0, 100.0))
    );
}

#[test]
fn the_buttons_of_a_count_are_there_for_a_screen_reader() {
    let c = course(
        json!({ "kind": "numeric", "prompt": "Count", "choices": [], "how_many": true,
        "numeric_answers": [{ "condition": "equal_to", "value": 3 }] }),
    );
    let mut player = started(&c);
    let mut frame = PlayerFrame::new();
    let button = |player: &Player<'_>, frame: &mut PlayerFrame, up: bool| {
        let items = compose(player);
        frame.focus_mut().rebuild(player, false, false, false);
        let tree = build_access_tree(player, frame, &items, false, false);
        let node = tree
            .nodes
            .iter()
            .find(|node| node.target == Some(FocusTarget::CountStep { up }))
            .expect("the button");
        assert_eq!(node.role, AccessRole::Button);
        assert!(node.rect.is_positive());
        (node.label.clone(), node.disabled)
    };
    let label = |key: &str| c.chrome_string(key).to_owned();
    assert_eq!(
        button(&player, &mut frame, true),
        (label("countMore"), false)
    );
    player.handle(&Input::TextEntered { text: "0".into() });
    assert_eq!(
        button(&player, &mut frame, false),
        (label("countFewer"), true),
        "0 is the end"
    );

    frame
        .focus_mut()
        .external(crate::focus::ExternalFocus::Activated(
            FocusTarget::CountStep { up: true },
        ));
    let mut inputs = Vec::new();
    frame
        .focus_mut()
        .process_external(&player, &mut false, &mut inputs);
    assert_eq!(inputs, [Input::TextEntered { text: "1".into() }]);

    // A field too narrow for the buttons has no stops for them either.
    let mut narrow = c.clone();
    narrow.scenes[0].slides[0]
        .question
        .as_mut()
        .expect("question")
        .frame = Some(
        serde_json::from_value(json!({ "x": 100, "y": 100, "w": 60, "h": 400 })).expect("frame"),
    );
    let player = started(&narrow);
    let mut frame = PlayerFrame::new();
    frame.focus_mut().rebuild(&player, false, false, false);
    let list = frame.focus_mut().list();
    assert!(list.contains(&FocusTarget::FillIn));
    assert!(
        !list
            .iter()
            .any(|target| matches!(target, FocusTarget::CountStep { .. }))
    );
}

#[test]
fn a_paused_question_outside_a_timed_quiz_does_not_speak_of_a_quiz() {
    for (quiz_limit, key) in [(None, "questionPaused"), (Some(600), "quizPaused")] {
        let mut c = course(
            json!({ "kind": "multiple_choice", "prompt": "P", "time_limit_s": 60, "choices": [
            { "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] }),
        );
        c.quiz = Some(
            serde_json::from_value(json!({ "passing_percent": 50, "time_limit_s": quiz_limit }))
                .expect("settings"),
        );
        let mut player = started(&c);
        player.handle(&Input::PlayerPause);
        assert!(player.quiz_question_covered());
        let node = crate::quiz_time::paused_node(&player, None);
        assert_eq!(node.label, c.chrome_string(key));
    }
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
