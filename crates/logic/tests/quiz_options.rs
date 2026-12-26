//! Points off for wrong answers, quizzes with their own results slide, the time limit
//! and the review options.

use coursecraft_course::{CompletionStatus, Course, Severity, Value};
use coursecraft_logic::{
    Effect, Input, Player, PlayerState, QuizClock, decode_suspend, encode_suspend,
};
use serde_json::{Value as Json, json};

fn button(id: &str) -> Json {
    json!({ "id": id, "kind": { "type": "button", "label": id },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 40 } })
}

fn on_click(object: &str, action: Json) -> Json {
    json!({ "when": { "event": "click", "object": object }, "action": action })
}

/// Go to any slide with the button named after it.
fn jumps(slides: &[&str]) -> (Vec<Json>, Vec<Json>) {
    slides
        .iter()
        .map(|slide| {
            let id = format!("to-{slide}");
            let action = json!({ "action": "jump_to_slide", "target": { "id": slide } });
            (button(&id), on_click(&id, action))
        })
        .unzip()
}

const SLIDES: [&str; 6] = ["intro", "q1", "q2", "r1", "q3", "r2"];

fn question(id: &str) -> Json {
    let (mut objects, mut triggers) = jumps(&SLIDES);
    objects.push(button("send"));
    triggers.push(on_click("send", json!({ "action": "submit_question" })));
    json!({ "id": id, "title": id, "objects": objects, "triggers": triggers,
        "layers": [{ "id": "no", "name": "No", "objects": [], "triggers": [] }],
        "question": { "kind": "multiple_choice", "prompt": "P", "points": 10,
            "incorrect_layer": "no",
            "choices": [{ "id": "right", "text": "A", "correct": true },
                        { "id": "wrong", "text": "B" }] } })
}

fn plain(id: &str, results: bool) -> Json {
    let (mut objects, mut triggers) = jumps(&SLIDES);
    if results {
        triggers.push(json!({ "when": { "event": "timeline_starts" },
            "action": { "action": "submit_results" } }));
        for action in ["retry_quiz", "review_quiz"] {
            objects.push(button(action));
            triggers.push(on_click(action, json!({ "action": action })));
        }
    }
    json!({ "id": id, "title": id, "objects": objects, "triggers": triggers })
}

/// intro, q1, q2, r1 (results), q3, r2 (results). Each question gives 10 points.
fn course(change: impl FnOnce(&mut Json)) -> Course {
    let mut value = json!({ "schema_version": 1, "id": "c", "title": "C",
        "quiz": { "passing_percent": 50 },
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            plain("intro", false), question("q1"), question("q2"), plain("r1", true),
            question("q3"), plain("r2", true) ] }] });
    change(&mut value);
    let course: Course = serde_json::from_value(value).expect("course");
    let errors: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .collect();
    assert!(errors.is_empty(), "{errors:#?}");
    course
}

/// Two quizzes: q1 and q2 on r1 (pass mark 100), q3 on r2 (pass mark 50).
fn two_quizzes(value: &mut Json) {
    value["quizzes"] = json!([
        { "id": "first", "title": "First", "slide": "r1", "questions": ["q1", "q2"],
          "settings": { "passing_percent": 100 } },
        { "id": "second", "title": "Second", "slide": "r2", "questions": ["q3"],
          "settings": { "passing_percent": 50 } }
    ]);
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::with_draw_seed(course, 0).expect("player");
    player.handle(&Input::Start);
    player
}

fn click(player: &mut Player<'_>, object: &str) -> Vec<Effect> {
    player.handle(&Input::Click {
        object: object.to_owned(),
    })
}

fn go(player: &mut Player<'_>, slide: &str) -> Vec<Effect> {
    let effects = click(player, &format!("to-{slide}"));
    assert_eq!(current(player), slide);
    effects
}

fn pick(player: &mut Player<'_>, choice: &str) {
    player.handle(&Input::SelectChoice {
        choice: choice.to_owned(),
    });
}

fn answer(player: &mut Player<'_>, slide: &str, choice: &str) {
    go(player, slide);
    pick(player, choice);
    click(player, "send");
}

fn tick(player: &mut Player<'_>, ms: u32) -> Vec<Effect> {
    player.handle(&Input::Tick { ms })
}

fn current(player: &Player<'_>) -> String {
    player.current_slide().expect("slide").id.clone()
}

fn number(player: &Player<'_>, name: &str) -> f64 {
    match player.value(name) {
        Some(Value::Number(n)) => n,
        other => panic!("{name}: {other:?}"),
    }
}

fn scores(effects: &[Effect]) -> Vec<(u32, u32, u8, CompletionStatus)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Score {
                raw,
                max,
                percent,
                status,
            } => Some((*raw, *max, *percent, *status)),
            _ => None,
        })
        .collect()
}

fn quiz_results(effects: &[Effect]) -> Vec<(Option<&str>, u32, u32, bool)> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::QuizResult {
                quiz,
                raw,
                max,
                passed,
                ..
            } => Some((quiz.as_deref(), *raw, *max, *passed)),
            _ => None,
        })
        .collect()
}

fn times(effects: &[Effect]) -> Vec<u64> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::QuizTime { remaining_s, .. } => Some(*remaining_s),
            _ => None,
        })
        .collect()
}

// ---------------------------------------------------------------- penalty

fn with_penalty(points: u32) -> Course {
    course(|value| {
        for slide in [1usize, 2, 4] {
            value["scenes"][0]["slides"][slide]["question"]["penalty"] = json!(points);
        }
    })
}

#[test]
fn a_wrong_answer_takes_its_penalty_off_the_total() {
    let course = with_penalty(4);
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    answer(&mut player, "q2", "wrong");
    let effects = go(&mut player, "r2");
    // 10 points less 4, of 30; q3 is not answered and takes nothing off.
    assert_eq!(scores(&effects), [(6, 30, 20, CompletionStatus::Failed)]);
    assert_eq!(number(&player, "Course.ScorePoints"), 6.0);
}

#[test]
fn penalties_never_take_the_total_below_zero() {
    let course = with_penalty(1000);
    let mut player = started(&course);
    answer(&mut player, "q1", "wrong");
    answer(&mut player, "q2", "wrong");
    assert_eq!(number(&player, "Course.ScorePoints"), 0.0);
    answer(&mut player, "q3", "right");
    let effects = go(&mut player, "r2");
    assert_eq!(scores(&effects), [(0, 30, 0, CompletionStatus::Failed)]);
}

// ------------------------------------------------- several results slides

#[test]
fn each_results_slide_scores_its_own_questions_and_the_last_one_reports() {
    let course = course(two_quizzes);
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    answer(&mut player, "q2", "wrong");
    let effects = go(&mut player, "r1");
    assert_eq!(quiz_results(&effects), [(Some("first"), 10, 20, false)]);
    assert!(scores(&effects).is_empty());
    assert!(
        !effects
            .iter()
            .any(|e| matches!(e, Effect::Completion { .. }))
    );
    assert_eq!(number(&player, "Quiz.ScorePoints"), 10.0);
    assert_eq!(number(&player, "Quiz.ScorePercent"), 50.0);
    assert_eq!(number(&player, "Quiz.PassingPercent"), 100.0);
    assert_eq!(player.value("Quiz.Passed"), Some(Value::Bool(false)));

    answer(&mut player, "q3", "right");
    let effects = go(&mut player, "r2");
    assert_eq!(quiz_results(&effects), [(Some("second"), 10, 10, true)]);
    assert_eq!(scores(&effects), [(10, 10, 100, CompletionStatus::Passed)]);
    assert_eq!(number(&player, "Quiz.MaxPoints"), 10.0);
}

#[test]
fn tracking_names_the_quiz_that_reports() {
    let course = course(|value| {
        two_quizzes(value);
        value["tracking"] = json!({ "quiz": { "slide": "r1" } });
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    answer(&mut player, "q2", "right");
    let effects = go(&mut player, "r1");
    assert_eq!(scores(&effects), [(20, 20, 100, CompletionStatus::Passed)]);
    let effects = go(&mut player, "r2");
    assert_eq!(quiz_results(&effects).len(), 1);
    assert!(scores(&effects).is_empty());
}

#[test]
fn a_results_slide_of_no_quiz_reports_the_whole_course() {
    let course = course(|value| {
        two_quizzes(value);
        value["quizzes"].as_array_mut().expect("quizzes").pop();
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    let effects = go(&mut player, "r1");
    assert_eq!(quiz_results(&effects), [(Some("first"), 10, 20, false)]);
    assert!(scores(&effects).is_empty());
    let effects = go(&mut player, "r2");
    assert_eq!(quiz_results(&effects), [(None, 10, 30, false)]);
    assert_eq!(scores(&effects), [(10, 30, 33, CompletionStatus::Failed)]);
}

#[test]
fn a_course_without_quizzes_sends_no_quiz_result() {
    let course = course(|_| {});
    let mut player = started(&course);
    let effects = go(&mut player, "r1");
    assert!(quiz_results(&effects).is_empty());
    assert_eq!(scores(&effects), [(0, 30, 0, CompletionStatus::Failed)]);
}

#[test]
fn retry_on_a_results_slide_clears_only_its_quiz() {
    let course = course(two_quizzes);
    let mut player = started(&course);
    answer(&mut player, "q1", "wrong");
    answer(&mut player, "q3", "right");
    go(&mut player, "r1");
    click(&mut player, "retry_quiz");
    assert_eq!(current(&player), "q1");
    let answered: Vec<&str> = player.state().answers.keys().map(String::as_str).collect();
    assert_eq!(answered, ["q3"]);
}

// ---------------------------------------------------------------- review

#[test]
fn review_of_a_quiz_visits_its_questions_only() {
    let course = course(two_quizzes);
    let mut player = started(&course);
    for slide in ["q1", "q2", "q3"] {
        answer(&mut player, slide, "right");
    }
    go(&mut player, "r2");
    click(&mut player, "review_quiz");
    assert_eq!(current(&player), "q3");
    assert_eq!(player.reviewed_slides(), [4]);
    player.handle(&Input::Next);
    assert_eq!(current(&player), "r2");
}

#[test]
fn review_can_visit_only_the_wrong_answers() {
    let course = course(|value| {
        value["quiz"]["review_only_wrong"] = json!(true);
        value["quiz"]["review_hide_correct"] = json!(true);
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    answer(&mut player, "q2", "wrong");
    answer(&mut player, "q3", "wrong");
    go(&mut player, "r2");
    assert!(player.review_shows_correct());
    click(&mut player, "review_quiz");
    assert_eq!(current(&player), "q2");
    assert!(!player.review_shows_correct());
    player.handle(&Input::Next);
    assert_eq!(current(&player), "q3");
    player.handle(&Input::Next);
    assert_eq!(current(&player), "r2");
}

#[test]
fn a_review_with_nothing_wrong_does_not_open() {
    let course = course(|value| value["quiz"]["review_only_wrong"] = json!(true));
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "r2");
    let effects = click(&mut player, "review_quiz");
    assert_eq!(current(&player), "r2");
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::Warning { .. }))
    );
}

// ------------------------------------------------------------ time limit

fn timed(seconds: u32) -> Course {
    course(|value| value["quiz"]["time_limit_s"] = json!(seconds))
}

#[test]
fn the_clock_starts_at_the_first_question_and_runs_on_every_slide() {
    let course = timed(120);
    let mut player = started(&course);
    tick(&mut player, 30_000);
    assert_eq!(player.quiz_time_left(), None);
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 120.0);
    assert_eq!(times(&go(&mut player, "q1")), [120]);
    tick(&mut player, 10_500);
    let time = player.quiz_time_left().expect("time");
    assert_eq!((time.remaining_s, time.limit_s, time.up), (110, 120, false));
    assert_eq!(player.next_wake_ms().map(|ms| ms <= 500), Some(true));
    go(&mut player, "intro");
    // 109.5 s to 49.5 s passes one whole minute.
    assert_eq!(times(&tick(&mut player, 60_000)).len(), 1);
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 50.0);
}

#[test]
fn the_clock_stands_still_while_the_player_is_paused_and_after_the_quiz() {
    let course = timed(60);
    let mut player = started(&course);
    go(&mut player, "q1");
    player.handle(&Input::PlayerPause);
    tick(&mut player, 30_000);
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 60.0);
    player.handle(&Input::PlayerResume);
    tick(&mut player, 10_000);
    go(&mut player, "r2");
    tick(&mut player, 30_000);
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 50.0);
    assert_eq!(player.quiz_time_left(), None);
    // An open question goes on with the time that was left.
    assert_eq!(times(&go(&mut player, "q2")), [50]);
}

#[test]
fn at_the_end_the_answer_on_screen_counts_and_the_quiz_is_submitted_once() {
    let course = timed(60);
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "q2");
    pick(&mut player, "right");
    let effects = tick(&mut player, 60_000);
    assert_eq!(times(&effects), [0]);
    // The first results slide of the course: q1 and q2 of three questions.
    assert_eq!(current(&player), "r1");
    assert_eq!(scores(&effects), [(20, 30, 66, CompletionStatus::Passed)]);
    assert_eq!(player.state().quiz_attempts, 1);
    assert!(player.quiz_time_left().is_some_and(|time| time.up));
    assert!(scores(&tick(&mut player, 5_000)).is_empty());

    // The questions are closed.
    go(&mut player, "q3");
    assert!(player.quiz_time_over());
    pick(&mut player, "right");
    click(&mut player, "send");
    assert!(!player.state().answers.contains_key("q3"));
}

#[test]
fn at_the_end_an_empty_answer_stays_unanswered_and_shows_no_layer() {
    let course = timed(60);
    let mut player = started(&course);
    go(&mut player, "q1");
    let effects = tick(&mut player, 90_000);
    assert!(player.state().answers.is_empty());
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::AnswerRequired | Effect::LayerShown { .. }))
    );
    assert_eq!(scores(&effects), [(0, 30, 0, CompletionStatus::Failed)]);
}

#[test]
fn without_a_results_slide_the_quiz_is_submitted_in_place() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        for (slide, id) in [(3usize, "r1"), (5, "r2")] {
            value["scenes"][0]["slides"][slide] = plain(id, false);
        }
    });
    let mut player = started(&course);
    go(&mut player, "q1");
    let effects = tick(&mut player, 60_000);
    assert_eq!(current(&player), "q1");
    assert_eq!(scores(&effects), [(0, 30, 0, CompletionStatus::Failed)]);
}

#[test]
fn a_quiz_with_a_limit_ends_alone() {
    let course = course(|value| {
        two_quizzes(value);
        value["quizzes"][1]["settings"]["time_limit_s"] = json!(60);
    });
    let mut player = started(&course);
    assert!(times(&go(&mut player, "q1")).is_empty());
    go(&mut player, "q3");
    let effects = tick(&mut player, 60_000);
    assert_eq!(current(&player), "r2");
    assert_eq!(quiz_results(&effects), [(Some("second"), 0, 10, false)]);
    answer(&mut player, "q1", "right");
    assert!(player.state().answers.contains_key("q1"));
}

#[test]
fn retry_gives_the_whole_time_back() {
    let course = timed(60);
    let mut player = started(&course);
    go(&mut player, "q1");
    tick(&mut player, 60_000);
    let effects = click(&mut player, "retry_quiz");
    assert_eq!(current(&player), "q1");
    assert_eq!(times(&effects), [60]);
    assert!(!player.quiz_time_over());
}

fn saved_and_resumed<'c>(course: &'c Course, state: &PlayerState) -> Player<'c> {
    let text = encode_suspend(course, state);
    let state = decode_suspend(course, &text).expect("decode");
    let mut player = Player::resume(course, state).expect("resume");
    player.handle(&Input::Start);
    player
}

#[test]
fn the_time_left_survives_suspend_and_resume() {
    let course = timed(60);
    let mut player = started(&course);
    go(&mut player, "q1");
    tick(&mut player, 25_000);
    let mut player = saved_and_resumed(&course, player.state());
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 35.0);
    tick(&mut player, 35_000);
    assert_eq!(current(&player), "r1");

    let mut player = saved_and_resumed(&course, player.state());
    go(&mut player, "q1");
    assert!(player.quiz_time_over());
}

#[test]
fn a_course_without_a_limit_saves_the_same_data() {
    let without = course(|_| {});
    let mut player = started(&without);
    answer(&mut player, "q1", "right");
    let text = encode_suspend(&without, player.state());
    let mut state = decode_suspend(&without, &text).expect("decode");
    assert!(state.quiz_clocks.is_empty());
    // The clocks come last, so without one the data is what it was before.
    state
        .quiz_clocks
        .insert(String::new(), QuizClock::default());
    assert!(encode_suspend(&without, &state).len() > text.len());
}

#[test]
fn an_update_that_drops_the_limit_drops_the_clock() {
    let before = timed(60);
    let mut player = started(&before);
    go(&mut player, "q1");
    tick(&mut player, 10_000);
    let mut old = before.clone();
    old.build_id = Some("a".into());
    let text = encode_suspend(&old, player.state());
    let mut after = course(|_| {});
    after.build_id = Some("b".into());
    let state = decode_suspend(&after, &text).expect("decode");
    assert!(state.quiz_clocks.is_empty());
}
