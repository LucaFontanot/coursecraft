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
    let c = two();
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
