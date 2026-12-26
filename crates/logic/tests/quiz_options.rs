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

/// Quiz "first" on q1 and q2 has a limit of 60 s; the course-wide quiz reports.
fn first_quiz_timed(value: &mut Json) {
    two_quizzes(value);
    value["quizzes"][0]["settings"]["time_limit_s"] = json!(60);
    value["tracking"] = json!({ "quiz": {} });
}

#[test]
fn another_quiz_submitting_does_not_hold_back_the_course_wide_one() {
    let course = course(|value| {
        two_quizzes(value);
        value["tracking"] = json!({ "quiz": {} });
        // Submit and go on with one button.
        value["scenes"][0]["slides"][4]["triggers"]
            .as_array_mut()
            .expect("triggers")
            .push(on_click(
                "send",
                json!({ "action": "jump_to_slide", "target": { "id": "r2" } }),
            ));
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    answer(&mut player, "q2", "right");
    go(&mut player, "q3");
    pick(&mut player, "right");
    let effects = click(&mut player, "send");
    assert_eq!(current(&player), "r2");
    assert_eq!(quiz_results(&effects).len(), 2);
    assert_eq!(scores(&effects), [(30, 30, 100, CompletionStatus::Passed)]);
}

#[test]
fn a_clock_that_closes_the_last_open_question_submits_the_course_wide_quiz_once() {
    let course = course(first_quiz_timed);
    let mut player = started(&course);
    answer(&mut player, "q3", "right");
    answer(&mut player, "q1", "right");
    go(&mut player, "q2");
    let effects = tick(&mut player, 60_000);
    assert_eq!(scores(&effects), [(20, 30, 66, CompletionStatus::Passed)]);

    // With every question answered before the time ends, the end closes nothing.
    let mut player = started(&course);
    for slide in ["q3", "q1", "q2"] {
        answer(&mut player, slide, "right");
    }
    assert!(scores(&tick(&mut player, 60_000)).is_empty());
}

#[test]
fn a_retry_that_would_stay_closed_is_refused_and_keeps_the_answers() {
    let course = course(|value| {
        two_quizzes(value);
        value["quiz"]["time_limit_s"] = json!(60);
        value["scenes"][0]["slides"][0] = plain("intro", true);
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "r1");
    assert!(!player.retry_unavailable("retry_quiz"));
    tick(&mut player, 60_000);
    go(&mut player, "r1");
    assert!(player.retry_unavailable("retry_quiz"));
    assert!(!player.retry_unavailable("review_quiz"));
    click(&mut player, "retry_quiz");
    assert_eq!(current(&player), "r1");
    assert!(player.retry_refused());
    assert!(player.state().answers.contains_key("q1"));

    // The course-wide retry gives the time back, so it is not refused.
    go(&mut player, "intro");
    assert!(!player.retry_refused());
    assert!(!player.retry_unavailable("retry_quiz"));
    click(&mut player, "retry_quiz");
    assert_eq!(current(&player), "q1");
    assert!(player.state().answers.is_empty());
}

#[test]
fn time_away_counts_for_the_limit_only_and_ends_the_quiz_once() {
    let course = timed(60);
    let mut player = started(&course);
    go(&mut player, "q1");
    let elapsed = player.slide_elapsed_ms();
    player.handle(&Input::TimeAway { ms: 20_000 });
    assert_eq!(player.slide_elapsed_ms(), elapsed);
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 40.0);
    pick(&mut player, "right");
    let effects = player.handle(&Input::TimeAway { ms: 600_000 });
    assert_eq!(current(&player), "r1");
    assert_eq!(scores(&effects), [(10, 30, 33, CompletionStatus::Failed)]);
    assert!(scores(&player.handle(&Input::TimeAway { ms: 600_000 })).is_empty());
}

#[test]
fn a_paused_question_of_a_timed_quiz_is_covered_and_takes_no_answer() {
    let course = timed(60);
    let mut player = started(&course);
    player.handle(&Input::PlayerPause);
    assert!(!player.quiz_question_covered());
    player.handle(&Input::PlayerResume);
    go(&mut player, "q1");
    player.handle(&Input::PlayerPause);
    assert!(player.quiz_question_covered());
    pick(&mut player, "right");
    click(&mut player, "send");
    player.handle(&Input::Submit);
    assert!(player.state().selected.is_empty());
    assert!(player.state().answers.is_empty());
    player.handle(&Input::TimeAway { ms: 600_000 });
    player.handle(&Input::PlayerResume);
    assert!(!player.quiz_question_covered());
    assert_eq!(number(&player, "Quiz.TimeRemaining"), 60.0);
    pick(&mut player, "right");
    click(&mut player, "send");
    assert!(player.state().answers.contains_key("q1"));
}

#[test]
fn a_paused_question_without_a_limit_stays_as_it_was() {
    let course = course(|_| {});
    let mut player = started(&course);
    go(&mut player, "q1");
    player.handle(&Input::PlayerPause);
    assert!(!player.quiz_question_covered());
    pick(&mut player, "right");
    assert!(player.state().selected.contains("right"));
}

#[test]
fn the_answer_under_a_lightbox_counts_when_the_time_ends() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        let slide = &mut value["scenes"][0]["slides"][1];
        slide["objects"]
            .as_array_mut()
            .expect("objects")
            .push(button("help"));
        slide["triggers"]
            .as_array_mut()
            .expect("triggers")
            .push(on_click(
                "help",
                json!({ "action": "lightbox_slide", "slide": "intro" }),
            ));
    });
    let mut player = started(&course);
    go(&mut player, "q1");
    pick(&mut player, "right");
    click(&mut player, "help");
    assert!(player.lightbox_open());
    let effects = tick(&mut player, 60_000);
    assert!(!player.lightbox_open());
    assert_eq!(current(&player), "r1");
    assert_eq!(scores(&effects), [(10, 30, 33, CompletionStatus::Failed)]);
}

#[test]
fn a_wrong_answer_already_submitted_is_not_graded_again_at_the_end() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        value["scenes"][0]["slides"][1]["question"]["attempts"] = json!(0);
    });
    for change in [false, true] {
        let mut player = started(&course);
        answer(&mut player, "q1", "wrong");
        // Pick the same answer again, or the other one.
        pick(&mut player, if change { "right" } else { "wrong" });
        let effects = tick(&mut player, 60_000);
        let graded = effects
            .iter()
            .filter(|effect| matches!(effect, Effect::QuestionAnswered { .. }))
            .count();
        assert_eq!(graded, usize::from(change));
        let answer = player.state().answers["q1"];
        assert_eq!(
            (answer.attempts, answer.correct),
            (1 + u32::from(change), change)
        );
    }
}

#[test]
fn a_typed_answer_sent_before_a_resume_is_graded_again_only_if_its_result_changed() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        value["variables"] = json!([{ "name": "typed", "value": "" }]);
        let slide = &mut value["scenes"][0]["slides"][1];
        slide["objects"]
            .as_array_mut()
            .expect("objects")
            .push(json!({
            "id": "entry", "kind": { "type": "text_entry", "variable": "typed" },
            "frame": { "x": 0, "y": 100, "w": 100, "h": 40 } }));
        slide["question"] = json!({ "kind": "fill_in", "prompt": "P", "points": 10,
            "attempts": 0, "choices": [], "input_object": "entry", "accepted": ["rust"] });
    });
    let enter = |player: &mut Player<'_>, text: &str| {
        player.handle(&Input::SetInputValue {
            object: "entry".into(),
            value: Value::Text(text.into()),
        });
    };
    for change in [false, true] {
        let mut player = started(&course);
        go(&mut player, "q1");
        enter(&mut player, "iron");
        click(&mut player, "send");
        assert_eq!(player.state().answers["q1"].attempts, 1);
        let mut player = saved_and_resumed(&course, player.state());
        if change {
            enter(&mut player, "rust");
        }
        tick(&mut player, 60_000);
        let answer = player.state().answers["q1"];
        assert_eq!(
            (answer.attempts, answer.correct),
            (1 + u32::from(change), change)
        );
    }
}

#[test]
fn a_later_submit_on_the_results_slide_does_not_submit_an_ended_quiz_again() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        value["tracking"] = json!({ "quiz": { "slide": "r1" } });
        let slide = &mut value["scenes"][0]["slides"][3];
        slide["objects"]
            .as_array_mut()
            .expect("objects")
            .push(button("finish"));
        slide["triggers"][SLIDES.len()] = on_click("finish", json!({ "action": "submit_results" }));
    });
    let mut player = started(&course);
    go(&mut player, "q1");
    let effects = tick(&mut player, 60_000);
    assert_eq!(current(&player), "r1");
    assert_eq!(scores(&effects).len(), 1);
    assert!(scores(&click(&mut player, "finish")).is_empty());
    assert_eq!(player.state().quiz_attempts, 1);

    // After a retry the author's submit counts again.
    click(&mut player, "retry_quiz");
    answer(&mut player, "q1", "right");
    go(&mut player, "r1");
    assert_eq!(scores(&click(&mut player, "finish")).len(), 1);
    assert_eq!(player.state().quiz_attempts, 2);
}

#[test]
fn the_end_of_the_time_never_leads_to_a_question() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        // A question that submits the results itself, before the results slide.
        value["scenes"][0]["slides"][2]["triggers"]
            .as_array_mut()
            .expect("triggers")
            .push(on_click("send", json!({ "action": "submit_results" })));
    });
    let mut player = started(&course);
    go(&mut player, "q1");
    tick(&mut player, 60_000);
    assert_eq!(current(&player), "r1");
}

#[test]
fn a_pass_mark_in_points_takes_the_place_of_the_percentage() {
    for (mark, passed) in [(10, true), (11, false)] {
        let course = course(|value| {
            value["quiz"]["passing_percent"] = json!(100);
            value["quiz"]["passing_points"] = json!(mark);
        });
        let mut player = started(&course);
        answer(&mut player, "q1", "right");
        assert_eq!(
            player.results_report(None).passed,
            Some(passed),
            "10 points against {mark}"
        );
        assert_eq!(number(&player, "Quiz.PassingPoints"), f64::from(mark));
    }
}

#[test]
fn a_quiz_is_taken_again_only_as_often_as_it_allows() {
    let course = course(|value| {
        value["quizzes"] = json!([{ "id": "first", "title": "First", "slide": "r1",
            "questions": ["q1", "q2"], "settings": { "passing_percent": 50, "attempts": 2 } }]);
    });
    let mut player = started(&course);
    let untouched = encode_suspend(&course, player.state());
    answer(&mut player, "q1", "wrong");
    go(&mut player, "r1");
    // Seeing the results again is no attempt.
    go(&mut player, "intro");
    go(&mut player, "r1");
    assert!(!player.retry_unavailable("retry_quiz"));
    click(&mut player, "retry_quiz");
    assert!(player.state().answers.is_empty());

    answer(&mut player, "q1", "wrong");
    go(&mut player, "r1");
    let mut player = saved_and_resumed(&course, player.state());
    assert!(player.retry_unavailable("retry_quiz"));
    click(&mut player, "retry_quiz");
    assert!(player.retry_refused());
    assert!(player.no_quiz_attempts_left());
    assert!(player.state().answers.contains_key("q1"));
    assert!(encode_suspend(&course, player.state()).len() < untouched.len() + 60);
}

#[test]
fn a_printed_result_lists_the_questions_and_keeps_hidden_answers_hidden() {
    for hide in [false, true] {
        let course = course(|value| value["quiz"]["review_hide_correct"] = json!(hide));
        let mut player = started(&course);
        answer(&mut player, "q1", "wrong");
        answer(&mut player, "q2", "right");
        let report = player.results_report(None);
        assert_eq!((report.points, report.max), (10, 30));
        let [first, second, third] = report.questions.as_slice() else {
            panic!("three questions: {report:?}");
        };
        assert_eq!(first.answer.as_deref(), Some("B"));
        assert_eq!(first.right_answer.as_deref(), (!hide).then_some("A"));
        assert_eq!((second.correct, &second.right_answer), (Some(true), &None));
        assert!(!third.answered);
        assert_eq!(third.right_answer, None, "it can still be answered");
    }
}

#[test]
fn a_printed_result_gives_no_answer_away_that_can_still_be_given() {
    let course = course(|value| {
        let slides = &mut value["scenes"][0]["slides"];
        slides[1]["question"]["attempts"] = json!(2);
        slides[2]["player"]["skip_in_review"] = json!(true);
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "wrong");
    answer(&mut player, "q2", "wrong");
    let right = |player: &Player<'_>, at: usize| {
        player.results_report(None).questions[at]
            .right_answer
            .clone()
    };
    assert_eq!(right(&player, 0), None, "one attempt is left");
    assert_eq!(right(&player, 1), None, "the review leaves the slide out");
    answer(&mut player, "q1", "wrong");
    assert_eq!(right(&player, 0).as_deref(), Some("A"));
}
