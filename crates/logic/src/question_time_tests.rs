//! The time limit of one question: when it runs, what its end does, and how it is saved.

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player, decode_suspend, encode_suspend};

fn ask(id: &str, change: impl FnOnce(&mut Json)) -> Json {
    let mut question = json!({ "kind": "multiple_choice", "prompt": "P", "points": 10,
        "attempts": 3, "time_limit_s": 30, "incorrect_layer": "no",
        "choices": [{ "id": "right", "text": "A", "correct": true },
                    { "id": "wrong", "text": "B" }] });
    change(&mut question);
    json!({ "id": id, "title": id, "objects": [], "question": question,
        "layers": [{ "id": "no", "name": "No", "objects": [], "triggers": [] }] })
}

fn course(slides: &[Json], quiz: &Json) -> Course {
    serde_json::from_value(
        json!({ "schema_version": 1, "id": "c", "title": "C", "quiz": quiz,
        "scenes": [{ "id": "sc", "title": "Sc", "slides": slides }] }),
    )
    .expect("course")
}

fn two() -> Course {
    course(
        &[ask("q1", |_| {}), ask("q2", |_| {})],
        &json!({ "passing_percent": 50 }),
    )
}

/// `course` with a Submit button on every slide.
fn with_submit(course: &Course) -> Course {
    let mut value = serde_json::to_value(course).expect("json");
    for slide in value["scenes"][0]["slides"].as_array_mut().expect("slides") {
        slide["player"] = json!({ "show_submit": true });
    }
    serde_json::from_value(value).expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn wait(player: &mut Player<'_>, seconds: u32) -> Vec<Effect> {
    player.handle(&Input::TimeAway { ms: seconds * 1000 })
}

fn left(player: &Player<'_>) -> Option<(u64, bool)> {
    player
        .question_time_left()
        .map(|time| (time.remaining_s, time.up))
}

fn pick(player: &mut Player<'_>, choice: &str) {
    player.handle(&Input::SelectChoice {
        choice: choice.into(),
    });
}

#[test]
fn the_clock_runs_only_while_its_question_is_on_screen() {
    let c = two();
    let mut player = started(&c);
    wait(&mut player, 10);
    assert_eq!(left(&player), Some((20, false)));
    player.handle(&Input::Next);
    wait(&mut player, 15);
    assert_eq!(left(&player), Some((15, false)), "the clock of q2");
    player.handle(&Input::Previous);
    assert_eq!(left(&player), Some((20, false)));
}

#[test]
fn the_end_submits_the_answer_as_it_stands_and_closes_the_question() {
    let c = two();
    let mut player = started(&c);
    pick(&mut player, "wrong");
    let effects = wait(&mut player, 30);
    assert!(effects.iter().any(|effect| matches!(
        effect,
        Effect::QuestionAnswered {
            correct: false,
            attempts_left: Some(0),
            ..
        }
    )));
    assert!(player.state().visible_layers.contains(&"no".to_owned()));
    assert!(player.question_locked(), "two attempts left, but no time");
    assert_eq!(left(&player), Some((0, true)));
    assert_eq!(
        player.current_slide().map(|slide| slide.id.as_str()),
        Some("q1"),
        "the learner stays"
    );
}

#[test]
fn a_question_nobody_answered_closes_unanswered() {
    let c = two();
    let mut player = started(&c);
    let effects = wait(&mut player, 31);
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::QuestionAnswered { .. }))
    );
    assert!(player.state().answers.is_empty());
    pick(&mut player, "right");
    assert!(player.state().selected.is_empty());
}

#[test]
fn an_answer_stops_the_clock_and_a_pause_holds_it() {
    let c = with_submit(&two());
    let mut player = started(&c);
    player.handle(&Input::PlayerPause);
    wait(&mut player, 20);
    assert_eq!(left(&player), Some((30, false)));
    assert!(player.quiz_question_covered());
    player.handle(&Input::PlayerResume);
    pick(&mut player, "right");
    player.handle(&Input::Submit);
    wait(&mut player, 60);
    assert_eq!(left(&player), None);
    assert!(player.state().answers.get("q1").is_some_and(|a| a.correct));
}

#[test]
fn a_quiz_that_ends_first_wins() {
    let c = course(
        &[ask("q1", |_| {}), ask("q2", |_| {})],
        &json!({ "passing_percent": 50, "time_limit_s": 20 }),
    );
    let mut player = started(&c);
    wait(&mut player, 20);
    assert_eq!(left(&player), None);
    assert!(player.quiz_time_left().is_some_and(|time| time.up));
}

#[test]
fn the_time_left_is_saved_and_an_ended_question_stays_ended() {
    let c = two();
    let mut player = started(&c);
    let untouched = {
        let mut plain = c.clone();
        for slide in &mut plain.scenes[0].slides {
            if let Some(question) = &mut slide.question {
                question.time_limit_s = None;
            }
        }
        encode_suspend(&plain, started(&plain).state())
    };
    wait(&mut player, 12);
    player.handle(&Input::Next);
    wait(&mut player, 30);
    let text = encode_suspend(&c, player.state());
    assert!(text.len() < untouched.len() + 40, "a few bytes a question");
    let state = decode_suspend(&c, &text).expect("decode");
    assert_eq!(encode_suspend(&c, &state), text);
    let mut again = Player::resume(&c, state).expect("resume");
    again.handle(&Input::Start);
    assert!(again.question_locked());
    again.handle(&Input::Previous);
    assert_eq!(left(&again), Some((18, false)));
}

#[test]
fn data_cut_short_fails_or_reads_as_what_it_says() {
    let c = two();
    let mut player = started(&c);
    wait(&mut player, 12);
    let text = encode_suspend(&c, player.state());
    for end in 0..text.len() {
        let Some(cut) = text.get(..end) else { continue };
        if let Ok(state) = decode_suspend(&c, cut) {
            assert!(state.question_clocks.is_empty(), "cut at {end}");
        }
    }
}

#[test]
fn a_changed_number_is_graded_when_the_time_of_the_question_ends() {
    let c = course(
        &[ask("q1", |question| {
            *question = json!({ "kind": "numeric", "prompt": "P", "points": 10,
                "attempts": 3, "time_limit_s": 30, "choices": [],
                "numeric_answers": [{ "condition": "equal_to", "value": 7 }] });
        })],
        &json!({ "passing_percent": 50 }),
    );
    let c = with_submit(&c);
    for (then, attempts, correct) in [("7", 2, true), ("5", 1, false)] {
        let mut player = started(&c);
        player.handle(&Input::TextEntered { text: "5".into() });
        player.handle(&Input::Submit);
        player.handle(&Input::TextEntered { text: then.into() });
        wait(&mut player, 30);
        let answer = player.state().answers["q1"];
        assert_eq!((answer.attempts, answer.correct), (attempts, correct));
        assert_eq!(left(&player), Some((0, true)));
    }
}

#[test]
fn a_question_out_of_time_does_not_hold_the_learner() {
    let mut c = two();
    c.variables =
        serde_json::from_value(json!([{ "name": "done", "value": false }])).expect("variables");
    c.player.show_bar = false;
    c.player.next_requires =
        serde_json::from_value(json!({ "kind": "variable", "name": "done" })).expect("rule");
    let mut player = started(&c);
    assert!(!player.can_next() && !player.effective_player().nav_available());
    wait(&mut player, 30);
    let saved = encode_suspend(&c, player.state());
    let state = decode_suspend(&c, &saved).expect("state");
    let mut resumed = Player::resume(&c, state).expect("resume");
    resumed.handle(&Input::Start);
    for mut player in [player, resumed] {
        assert!(player.question_locked() && player.state().answers.is_empty());
        assert!(player.can_next());
        assert!(player.effective_player().nav_available());
        player.handle(&Input::Next);
        assert_eq!(player.current_slide().map(|s| s.id.as_str()), Some("q2"));
    }
}

#[test]
fn a_button_that_leaves_the_course_is_no_way_on() {
    let mut c = two();
    c.player.show_bar = false;
    let slide = &mut c.scenes[0].slides[0];
    slide.objects = serde_json::from_value(json!([{ "id": "exit",
        "kind": { "type": "button", "label": "Exit" },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 40 } }]))
    .expect("objects");
    slide.triggers = serde_json::from_value(json!([{
        "when": { "event": "click", "object": "exit" },
        "action": { "action": "exit_course" } }]))
    .expect("triggers");
    let mut player = started(&c);
    wait(&mut player, 30);
    assert!(player.question_locked());
    assert!(player.effective_player().nav_available());
}

#[test]
fn a_slide_with_its_own_way_on_stays_as_the_author_made_it() {
    let mut c = two();
    c.player.show_bar = false;
    let slide = &mut c.scenes[0].slides[0];
    slide.objects = serde_json::from_value(json!([{ "id": "on",
        "kind": { "type": "button", "label": "On" },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 40 } }]))
    .expect("objects");
    slide.triggers = serde_json::from_value(json!([{
        "when": { "event": "click", "object": "on" },
        "action": { "action": "jump_to_slide", "target": "next" } }]))
    .expect("triggers");
    let mut player = started(&c);
    wait(&mut player, 30);
    assert!(!player.effective_player().show_bar);
    // The last slide leads nowhere.
    player.handle(&Input::Click {
        object: "on".into(),
    });
    wait(&mut player, 30);
    assert!(player.question_locked());
    assert!(!player.effective_player().show_bar);
}
