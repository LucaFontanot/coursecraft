//! Points off for wrong answers, quizzes with their own results slide, the time limit
//! and the review options.

use coursecraft_course::{CompletionStatus, Course, Severity, Value};
use coursecraft_logic::{
    Effect, Input, Player, PlayerState, QuizClock, QuizRuleStatus, decode_suspend, encode_suspend,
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
fn a_covered_question_does_not_come_out_on_paper() {
    let mut course = timed(60);
    course.player.buttons = serde_json::from_value(json!([
        { "id": "p", "label": "Print", "steps": [{ "action": { "action": "print_slide" } }] }
    ]))
    .expect("buttons");
    let mut player = started(&course);
    go(&mut player, "q1");
    let prints = |player: &mut Player<'_>| {
        let press = Input::CustomButton { button: "p".into() };
        let effects = player.handle(&press);
        effects.iter().any(|e| matches!(e, Effect::Print { .. }))
    };
    assert!(prints(&mut player));
    player.handle(&Input::PlayerPause);
    assert!(player.quiz_question_covered());
    assert!(!prints(&mut player));
    player.handle(&Input::PlayerResume);
    assert!(prints(&mut player));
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

// ------------------------------------------ the attempts are a real limit

/// Buttons on the intro: start the course over, and take the course-wide quiz again.
fn again_buttons(value: &mut Json) {
    let slide = &mut value["scenes"][0]["slides"][0];
    for action in ["restart_course", "retry_quiz"] {
        slide["objects"]
            .as_array_mut()
            .expect("objects")
            .push(button(action));
        slide["triggers"]
            .as_array_mut()
            .expect("triggers")
            .push(on_click(action, json!({ "action": action })));
    }
}

/// Two quizzes that can be taken `first` and `second` times (0 is no limit). The first
/// passes at half and reports.
fn limited(first: u32, second: u32) -> Course {
    course(|value| {
        two_quizzes(value);
        again_buttons(value);
        value["quizzes"][0]["settings"] = json!({ "passing_percent": 50, "attempts": first });
        value["quizzes"][1]["settings"] = json!({ "passing_percent": 50, "attempts": second });
        value["tracking"] = json!({ "quiz": { "slide": "r1" } });
    })
}

fn answered<'p>(player: &'p Player<'_>) -> Vec<&'p str> {
    player.state().answers.keys().map(String::as_str).collect()
}

fn tries(player: &Player<'_>, quiz: &str) -> Option<(u32, bool)> {
    let tries = player.state().quiz_tries.get(quiz)?;
    Some((tries.used, tries.taken))
}

/// Take both quizzes: 10 of 20 points in the first, 10 of 10 in the second.
fn take_both(player: &mut Player<'_>) {
    answer(player, "q1", "right");
    answer(player, "q2", "wrong");
    go(player, "r1");
    answer(player, "q3", "right");
    go(player, "r2");
    go(player, "intro");
}

/// The first quiz of `limited(1, _)` is as it was taken and can not be taken again.
fn assert_first_is_kept(player: &mut Player<'_>) {
    go(player, "q2");
    pick(player, "right");
    click(player, "send");
    assert!(!player.state().answers["q2"].correct, "q2 is closed");
    let effects = go(player, "r1");
    assert_eq!(quiz_results(&effects), [(Some("first"), 10, 20, true)]);
    assert_eq!(scores(&effects), [(10, 20, 50, CompletionStatus::Passed)]);
    assert_eq!(player.value("Quiz.Passed"), Some(Value::Bool(true)));
    assert!(player.retry_unavailable("retry_quiz"));
    click(player, "retry_quiz");
    assert!(player.retry_refused());
    assert_eq!(tries(player, "first"), Some((1, true)));
    go(player, "intro");
}

#[test]
fn starting_over_keeps_a_quiz_with_no_attempts_left_and_its_result() {
    let course = limited(1, 0);
    let mut player = started(&course);
    take_both(&mut player);
    click(&mut player, "restart_course");
    assert_eq!(current(&player), "intro");
    assert_eq!(player.state().visited.len(), 1);
    assert_eq!(answered(&player), ["q1", "q2"]);
    assert!(player.state().review_answers.contains_key("q1"));
    assert_eq!(number(&player, "Course.ScorePoints"), 10.0);
    let mut resumed = saved_and_resumed(&course, player.state());
    assert_eq!(answered(&resumed), ["q1", "q2"]);
    assert_first_is_kept(&mut player);
    assert_first_is_kept(&mut resumed);
    // The quiz without a limit is open again.
    answer(&mut player, "q3", "wrong");
    assert_eq!(
        quiz_results(&go(&mut player, "r2")),
        [(Some("second"), 0, 10, false)]
    );
    // A second start over changes nothing more.
    go(&mut player, "intro");
    click(&mut player, "restart_course");
    assert_first_is_kept(&mut player);
}

#[test]
fn starting_over_uses_an_attempt_only_of_a_quiz_that_was_taken() {
    let course = limited(2, 1);
    let mut player = started(&course);
    // The second quiz is answered, but its result is not reached.
    answer(&mut player, "q3", "wrong");
    answer(&mut player, "q1", "wrong");
    go(&mut player, "r1");
    go(&mut player, "intro");
    click(&mut player, "restart_course");
    assert!(player.state().answers.is_empty());
    assert_eq!(tries(&player, "first"), Some((1, false)));
    assert_eq!(tries(&player, "second"), None);

    let mut player = saved_and_resumed(&course, player.state());
    assert_eq!(tries(&player, "first"), Some((1, false)));
    take_both(&mut player);
    assert_eq!(tries(&player, "first"), Some((2, true)));
    assert_eq!(tries(&player, "second"), Some((1, true)));
    click(&mut player, "restart_course");
    assert_eq!(answered(&player), ["q1", "q2", "q3"], "both are used up");
}

#[test]
fn the_course_wide_retry_clears_only_the_quizzes_with_attempts_left() {
    let course = limited(1, 3);
    let mut player = started(&course);
    take_both(&mut player);
    click(&mut player, "retry_quiz");
    assert!(!player.retry_refused());
    assert_eq!(
        current(&player),
        "q3",
        "the first question that is open again"
    );
    assert_eq!(answered(&player), ["q1", "q2"]);
    assert_eq!(tries(&player, "first"), Some((1, true)));
    assert_eq!(tries(&player, "second"), Some((1, false)));
    let mut resumed = saved_and_resumed(&course, player.state());
    assert_eq!(tries(&resumed, "second"), Some((1, false)));
    assert_first_is_kept(&mut player);
    assert_first_is_kept(&mut resumed);
    answer(&mut resumed, "q3", "right");
    go(&mut resumed, "r2");
    assert_eq!(tries(&resumed, "second"), Some((2, true)));
}

#[test]
fn a_used_up_course_wide_quiz_keeps_every_question() {
    let course = course(|value| {
        two_quizzes(value);
        again_buttons(value);
        value["quiz"]["attempts"] = json!(1);
        value["scenes"][0]["slides"][0]["objects"]
            .as_array_mut()
            .expect("objects")
            .push(button("finish"));
        value["scenes"][0]["slides"][0]["triggers"]
            .as_array_mut()
            .expect("triggers")
            .push(on_click("finish", json!({ "action": "submit_results" })));
    });
    let mut player = started(&course);
    take_both(&mut player);
    click(&mut player, "finish");
    click(&mut player, "retry_quiz");
    assert!(player.retry_refused());
    // The retry of a quiz without a limit would change the course-wide result.
    go(&mut player, "r1");
    assert!(player.retry_unavailable("retry_quiz"));
    click(&mut player, "retry_quiz");
    assert!(player.retry_refused() && player.no_quiz_attempts_left());
    go(&mut player, "intro");
    click(&mut player, "restart_course");
    assert_eq!(answered(&player), ["q1", "q2", "q3"]);
}

#[test]
fn a_quiz_that_shares_a_cleared_question_begins_its_next_attempt() {
    let course = course(|value| {
        two_quizzes(value);
        value["quizzes"][0]["settings"]["attempts"] = json!(3);
        value["quizzes"][1]["questions"] = json!(["q2", "q3"]);
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "wrong");
    answer(&mut player, "q2", "wrong");
    go(&mut player, "r1");
    go(&mut player, "r2");
    click(&mut player, "retry_quiz");
    assert_eq!(answered(&player), ["q1"]);
    assert_eq!(tries(&player, "first"), Some((1, false)));
    go(&mut player, "r1");
    assert_eq!(tries(&player, "first"), Some((2, true)));
}

#[test]
fn quizzes_without_a_limit_are_cleared_by_a_new_start_as_before() {
    let course = limited(0, 0);
    let mut player = started(&course);
    take_both(&mut player);
    assert!(player.state().quiz_tries.is_empty());
    click(&mut player, "restart_course");
    let state = player.state();
    assert!(state.answers.is_empty() && state.review_answers.is_empty());
    assert!(state.quiz_tries.is_empty());
    assert_eq!(state.quiz_attempts, 0);
    assert_eq!(
        encode_suspend(&course, state),
        encode_suspend(&course, started(&course).state())
    );
    take_both(&mut player);
    click(&mut player, "retry_quiz");
    assert!(player.state().answers.is_empty());
    assert_eq!(current(&player), "q1");
}

#[test]
fn a_new_player_that_starts_over_goes_on_with_the_attempts_used() {
    let course = limited(1, 2);
    let mut before = started(&course);
    take_both(&mut before);
    let mut player = Player::start_over_from(&course, 7, &before).expect("player");
    assert_eq!(player.state().draw_seed, 7);
    assert!(!player.has_progress(), "nothing is visited yet");
    player.handle(&Input::Start);
    assert_eq!(answered(&player), ["q1", "q2"]);
    assert_eq!(tries(&player, "second"), Some((1, false)));
    assert_first_is_kept(&mut player);
}

#[test]
fn a_kept_quiz_with_drawn_questions_keeps_the_draw() {
    let course = course(|value| {
        two_quizzes(value);
        again_buttons(value);
        value["scenes"][0]["slides"][1] = json!({ "id": "q1", "title": "Draw", "objects": [],
            "draw": { "bank": "bank", "count": 1 } });
        let bank: Vec<Json> = (0..12).map(|i| question(&format!("b{i}"))).collect();
        value["banks"] = json!([{ "id": "bank", "title": "Bank", "slides": bank }]);
        value["quizzes"][0]["settings"]["attempts"] = json!(1);
    });
    let mut player = started(&course);
    click(&mut player, "to-q1");
    let drawn = current(&player);
    pick(&mut player, "right");
    click(&mut player, "send");
    go(&mut player, "r1");
    let seed = player.state().draw_seed;
    for action in ["retry_quiz", "restart_course"] {
        go(&mut player, "intro");
        click(&mut player, action);
        assert_eq!(player.state().draw_seed, seed, "{action}");
        assert_eq!(answered(&player), [drawn.as_str()], "{action}");
    }
    let again = Player::start_over_from(&course, 7, &player).expect("player");
    assert_eq!(again.state().draw_seed, seed);
    assert_eq!(answered(&again), [drawn.as_str()]);
}

#[test]
fn a_kept_quiz_keeps_its_ended_time_its_typed_answer_and_its_waiting_result() {
    let course = course(|value| {
        two_quizzes(value);
        again_buttons(value);
        value["variables"] = json!([{ "name": "typed", "value": "" },
            { "name": "done", "value": false }]);
        value["tracking"] = json!({ "mode": "all", "quiz": { "slide": "r1" },
            "variable": { "compare": { "variable": "done", "op": "eq", "value": true } } });
        value["quizzes"][0]["settings"] =
            json!({ "passing_percent": 50, "attempts": 1, "time_limit_s": 60 });
        let slide = &mut value["scenes"][0]["slides"][1];
        slide["objects"]
            .as_array_mut()
            .expect("objects")
            .push(json!({
            "id": "entry", "kind": { "type": "text_entry", "variable": "typed" },
            "frame": { "x": 0, "y": 100, "w": 100, "h": 40 } }));
        slide["question"] = json!({ "kind": "fill_in", "prompt": "P", "points": 10,
            "choices": [], "input_object": "entry", "accepted": ["rust"] });
    });
    let mut player = started(&course);
    go(&mut player, "q1");
    player.handle(&Input::SetInputValue {
        object: "entry".into(),
        value: Value::Text("rust".into()),
    });
    let effects = tick(&mut player, 60_000);
    assert_eq!(current(&player), "r1");
    assert_eq!(
        scores(&effects),
        [(10, 20, 50, CompletionStatus::Incomplete)]
    );
    let waiting = player.state().held_quiz;
    assert!(waiting.is_some());
    go(&mut player, "intro");
    click(&mut player, "restart_course");
    for mut player in [saved_and_resumed(&course, player.state()), player] {
        assert_eq!(player.state().held_quiz, waiting);
        assert_eq!(player.value("typed"), Some(Value::Text("rust".into())));
        assert!(player.state().quiz_clocks["first"].expired);
        go(&mut player, "q2");
        assert!(player.quiz_time_over());
        pick(&mut player, "right");
        assert!(player.state().selected.is_empty());
    }
}

#[test]
fn a_changed_number_is_graded_when_the_time_of_the_quiz_ends() {
    let course = course(|value| {
        value["quiz"]["time_limit_s"] = json!(60);
        value["scenes"][0]["slides"][1]["question"] = json!({ "kind": "numeric",
            "prompt": "P", "points": 10, "attempts": 3, "choices": [],
            "numeric_answers": [{ "condition": "equal_to", "value": 7 }] });
    });
    for (then, attempts, correct) in [("7", 2, true), ("5", 1, false)] {
        let mut player = started(&course);
        go(&mut player, "q1");
        player.handle(&Input::TextEntered { text: "5".into() });
        click(&mut player, "send");
        player.handle(&Input::TextEntered { text: then.into() });
        tick(&mut player, 60_000);
        let answer = player.state().answers["q1"];
        assert_eq!((answer.attempts, answer.correct), (attempts, correct));
    }
}

// ----------------------------------- the questions of a used-up quiz are closed

fn jump(player: &mut Player<'_>, slide: &str) {
    player.handle(&Input::Jump {
        slide: slide.to_owned(),
    });
    assert_eq!(current(player), slide);
}

#[test]
fn a_question_skipped_or_with_tries_left_is_closed_by_the_last_result() {
    // No limit, a limit with an attempt left, and the last attempt.
    for (attempts, closed) in [(0, false), (2, false), (1, true)] {
        let course = course(|value| {
            two_quizzes(value);
            value["quizzes"][0]["settings"] =
                json!({ "passing_percent": 50, "attempts": attempts });
            value["tracking"] = json!({ "quiz": { "slide": "r1" } });
            value["scenes"][0]["slides"][1]["question"]["attempts"] = json!(0);
        });
        let mut player = started(&course);
        answer(&mut player, "q1", "wrong");
        assert!(!player.question_locked(), "any number of tries");
        let first = go(&mut player, "r1");
        assert_eq!(scores(&first), [(0, 20, 0, CompletionStatus::Failed)]);
        for mut player in [saved_and_resumed(&course, player.state()), player] {
            for slide in ["q1", "q2"] {
                go(&mut player, slide);
                assert_eq!(player.question_locked(), closed, "{attempts} {slide}");
                assert_eq!(player.quiz_attempts_over(), closed);
                assert_eq!(player.question_closed(), closed);
                pick(&mut player, "right");
                click(&mut player, "send");
            }
            assert_eq!(answered(&player).contains(&"q2"), !closed);
            let again = go(&mut player, "r1");
            if closed {
                assert_eq!(scores(&again), scores(&first));
                assert_eq!(quiz_results(&again), quiz_results(&first));
            } else {
                assert_eq!(scores(&again), [(20, 20, 100, CompletionStatus::Passed)]);
            }
            go(&mut player, "q3");
            assert!(!player.question_locked(), "a question of another quiz");
        }
    }
}

#[test]
fn a_last_result_that_closes_the_last_open_question_submits_the_course_wide_quiz() {
    let course = course(|value| {
        two_quizzes(value);
        value["quizzes"][0]["settings"]["attempts"] = json!(1);
        value["tracking"] = json!({ "quiz": {} });
    });
    let mut player = started(&course);
    answer(&mut player, "q3", "right");
    answer(&mut player, "q1", "right");
    let effects = go(&mut player, "r1");
    assert_eq!(scores(&effects), [(20, 30, 66, CompletionStatus::Passed)]);
    go(&mut player, "intro");
    assert!(scores(&go(&mut player, "r1")).is_empty(), "once");
}

/// One quiz of three questions that can be taken once. A right answer sets `done`, a
/// question has no other way on than the player's own, and `rules` are its slide's.
fn once_through(rules: &Json, player: &Json) -> Course {
    course(|value| {
        two_quizzes(value);
        again_buttons(value);
        value["variables"] = json!([{ "name": "done", "value": false }]);
        value["player"] = player.clone();
        value["quizzes"] = json!([{ "id": "first", "title": "First", "slide": "r1",
            "questions": ["q1", "q2", "q3"],
            "settings": { "passing_percent": 30, "attempts": 1 } }]);
        for at in [1, 2, 4] {
            let slide = &mut value["scenes"][0]["slides"][at];
            slide["objects"] = json!([button("send")]);
            slide["triggers"] = json!([
                on_click("send", json!({ "action": "submit_question" })),
                { "when": { "event": "click", "object": "send" },
                  "condition": { "compare": { "variable": "Quiz.ScorePoints", "op": "gt",
                      "value": 0 } },
                  "action": { "action": "set_variable", "variable": "done", "op": "assign",
                      "value": true } }
            ]);
            slide["player"] = rules.clone();
        }
    })
}

/// Answer q1 right and q2 wrong, leave q3 out, reach the result and start over.
fn once_and_over(course: &Course) -> Player<'_> {
    let mut player = started(course);
    for (slide, choice) in [("q1", "right"), ("q2", "wrong")] {
        jump(&mut player, slide);
        pick(&mut player, choice);
        click(&mut player, "send");
    }
    assert_eq!(player.value("done"), Some(Value::Bool(true)));
    jump(&mut player, "r1");
    jump(&mut player, "intro");
    click(&mut player, "restart_course");
    assert_eq!(player.value("done"), Some(Value::Bool(false)));
    assert_eq!(answered(&player), ["q1", "q2"]);
    player
}

#[test]
fn no_rule_holds_the_learner_on_a_question_of_a_used_up_quiz() {
    for rules in [
        json!({ "next_when": { "compare": { "variable": "done", "op": "eq", "value": true } },
            "previous_when": { "compare": { "variable": "done", "op": "eq", "value": true } } }),
        json!({ "next_requires": { "kind": "variable", "name": "done" } }),
        json!({ "next_requires": { "kind": "timeline_ends" } }),
        json!({ "show_submit": true }),
    ] {
        let course = once_through(&rules, &json!({}));
        let over = once_and_over(&course);
        for mut player in [saved_and_resumed(&course, over.state()), over] {
            for slide in ["q1", "q2", "q3"] {
                jump(&mut player, slide);
                assert!(player.quiz_attempts_over(), "{slide}");
                assert!(
                    player.can_next() && player.can_previous(),
                    "{rules} {slide}"
                );
                let mut there = saved_and_resumed(&course, player.state());
                assert!(there.can_next(), "{rules} {slide} loaded again");
                there.handle(&Input::Next);
                assert_ne!(current(&there), slide, "{rules}");
            }
            assert_eq!(answered(&player), ["q1", "q2"]);
            jump(&mut player, "r1");
            assert_eq!(number(&player, "Quiz.ScorePoints"), 10.0);
        }
    }
}

#[test]
fn an_open_question_keeps_its_rules() {
    let course = once_through(
        &json!({ "next_requires": { "kind": "variable", "name": "done" } }),
        &json!({ "show_bar": false }),
    );
    let mut player = started(&course);
    jump(&mut player, "q1");
    assert!(!player.can_next());
    assert!(!player.effective_player().nav_available());
}

#[test]
fn a_question_of_a_used_up_quiz_without_bar_buttons_has_a_way_on() {
    for bar in [
        json!({ "show_bar": false }),
        json!({ "show_nav": false, "show_menu": false }),
    ] {
        let mut course = once_through(&json!({}), &bar);
        // The feedback of a wrong answer brings its own way on.
        course.scenes[0].slides[2].layers[0] = serde_json::from_value(json!({
            "id": "no", "name": "No", "objects": [button("continue")],
            "triggers": [on_click("continue",
                json!({ "action": "jump_to_slide", "target": "next" }))] }))
        .expect("layer");
        let over = once_and_over(&course);
        for mut player in [saved_and_resumed(&course, over.state()), over] {
            for slide in ["q1", "q3"] {
                jump(&mut player, slide);
                let shown = player.effective_player();
                assert!(shown.nav_available(), "{bar} {slide}");
                assert!(!shown.menu_available());
                player.handle(&Input::Next);
                assert_ne!(current(&player), slide);
            }
            jump(&mut player, "q2");
            assert!(!player.effective_player().nav_available());
            click(&mut player, "continue");
            assert_eq!(current(&player), "r1");
        }
    }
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
    fn right(player: &Player<'_>, at: usize) -> Option<String> {
        player
            .results_report(None)
            .questions
            .get(at)
            .and_then(|question| question.right_answer.clone())
    }
    assert_eq!(right(&player, 0), None, "one attempt is left");
    assert_eq!(right(&player, 1), None, "the review leaves the slide out");
    answer(&mut player, "q1", "wrong");
    assert_eq!(right(&player, 0).as_deref(), Some("A"));
}

/// The completion rule `all`: the quiz of `slide`, and the variable `done`.
fn all_rules(value: &mut Json, slide: &str) {
    value["variables"] = json!([{ "name": "done", "value": false }]);
    value["tracking"] = json!({ "mode": "all", "quiz": { "slide": slide },
        "variable": { "compare": { "variable": "done", "op": "eq", "value": true } } });
}

fn done(player: &mut Player<'_>) -> Vec<Effect> {
    player.handle(&Input::SetVariable {
        variable: "done".into(),
        value: Value::Bool(true),
    })
}

fn completions(effects: &[Effect]) -> Vec<CompletionStatus> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Completion { status } => Some(*status),
            _ => None,
        })
        .collect()
}

#[test]
fn only_the_quiz_that_reports_is_held_under_all_rules() {
    let course = course(|value| {
        two_quizzes(value);
        all_rules(value, "r2");
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "wrong");
    let effects = go(&mut player, "r1");
    assert!(scores(&effects).is_empty() && completions(&effects).is_empty());
    assert!(player.state().held_quiz.is_none());
    answer(&mut player, "q3", "right");
    let effects = go(&mut player, "r2");
    assert_eq!(
        scores(&effects),
        [(10, 10, 100, CompletionStatus::Incomplete)]
    );
    assert!(completions(&effects).is_empty());
    // The first quiz submitted again leaves the held result of the second alone.
    go(&mut player, "r1");
    for mut player in [saved_and_resumed(&course, player.state()), player] {
        let effects = done(&mut player);
        assert_eq!(scores(&effects), [(10, 10, 100, CompletionStatus::Passed)]);
        assert_eq!(completions(&effects), [CompletionStatus::Passed]);
        let effects = go(&mut player, "r2");
        assert_eq!(completions(&effects), [CompletionStatus::Passed]);
    }
}

#[test]
fn a_quiz_out_of_time_completes_a_course_that_now_asks_for_all_rules() {
    let quizzes = |value: &mut Json| {
        two_quizzes(value);
        value["quizzes"][0]["settings"] = json!({ "passing_percent": 50, "time_limit_s": 60 });
    };
    let old = course(|value| {
        quizzes(value);
        value["variables"] = json!([{ "name": "done", "value": false }]);
    });
    let mut player = started(&old);
    answer(&mut player, "q1", "right");
    tick(&mut player, 60_000);
    assert_eq!(current(&player), "r1");
    let text = encode_suspend(&old, player.state());
    let new = course(|value| {
        quizzes(value);
        all_rules(value, "r1");
        value["scenes"][0]["slides"][3]["triggers"]
            .as_array_mut()
            .expect("triggers")
            .retain(|trigger| trigger["action"]["action"] != "submit_results");
    });
    let state = decode_suspend(&new, &text).expect("state");
    let mut player = Player::resume(&new, state).expect("resume");
    let mut effects = player.handle(&Input::Start);
    effects.extend(done(&mut player));
    // Whatever closed it, the learner is not left without a result.
    assert_eq!(completions(&effects), [CompletionStatus::Passed]);
    assert_eq!(scores(&effects), [(10, 20, 50, CompletionStatus::Passed)]);
    assert!(completions(&done(&mut player)).is_empty());
}

#[test]
fn the_last_attempt_that_failed_is_reported_once_the_other_rules_are_met() {
    let course = course(|value| {
        two_quizzes(value);
        all_rules(value, "r2");
        value["quizzes"][1]["settings"] = json!({ "passing_percent": 50, "attempts": 1 });
    });
    let mut player = started(&course);
    answer(&mut player, "q3", "wrong");
    go(&mut player, "r2");
    click(&mut player, "retry_quiz");
    let mut player = saved_and_resumed(&course, player.state());
    player.handle(&Input::Start);
    assert_eq!(completions(&done(&mut player)), [CompletionStatus::Failed]);
}

/// Two quizzes, the second one reports.
fn second_reports(value: &mut Json) {
    two_quizzes(value);
    value["tracking"] = json!({ "quiz": { "slide": "r2" } });
}

fn quiz_status(player: &Player<'_>) -> Option<QuizRuleStatus> {
    player.tracking_status().quiz
}

#[test]
fn a_quiz_that_was_not_submitted_is_not_reported_after_a_resume() {
    for attempts in [0, 2] {
        let course = course(|value| {
            second_reports(value);
            value["quizzes"][1]["settings"]["attempts"] = json!(attempts);
        });
        let mut player = started(&course);
        answer(&mut player, "q1", "right");
        go(&mut player, "r1");
        assert_eq!(player.state().quiz_attempts, 1);
        answer(&mut player, "q3", "wrong");
        assert_eq!(quiz_status(&player), Some(QuizRuleStatus::Pending));
        let mut player = saved_and_resumed(&course, player.state());
        assert_eq!(
            quiz_status(&player),
            Some(QuizRuleStatus::Pending),
            "{attempts}"
        );
        go(&mut player, "r2");
        let failed = Some(QuizRuleStatus::Reported(CompletionStatus::Failed));
        assert_eq!(quiz_status(&player), failed);
        // Coming back to the results slide would submit again.
        go(&mut player, "intro");
        let player = saved_and_resumed(&course, player.state());
        assert_eq!(quiz_status(&player), failed, "{attempts}");
    }
}

#[test]
fn the_attempts_of_a_quiz_tell_that_it_was_submitted_with_open_questions() {
    let course = course(|value| {
        second_reports(value);
        value["tracking"]["quiz"]["slide"] = json!("r1");
        value["quizzes"][0]["settings"]["attempts"] = json!(3);
    });
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "r1");
    go(&mut player, "intro");
    let player = saved_and_resumed(&course, player.state());
    assert_eq!(
        quiz_status(&player),
        Some(QuizRuleStatus::Reported(CompletionStatus::Failed))
    );
}

#[test]
fn a_passed_result_stays_and_a_failed_one_reopens_after_a_resume() {
    let course = course(|value| {
        second_reports(value);
        all_rules(value, "r2");
    });
    // Passed: another quiz that fails does not lower it.
    let mut player = started(&course);
    done(&mut player);
    answer(&mut player, "q3", "right");
    go(&mut player, "r2");
    go(&mut player, "intro");
    let mut player = saved_and_resumed(&course, player.state());
    let passed = Some(QuizRuleStatus::Reported(CompletionStatus::Passed));
    assert_eq!(quiz_status(&player), passed);
    answer(&mut player, "q1", "wrong");
    go(&mut player, "r1");
    assert_eq!(quiz_status(&player), passed);

    // Failed: taken again, it reports again; the other quiz taken again changes nothing.
    let mut player = started(&course);
    done(&mut player);
    answer(&mut player, "q3", "wrong");
    go(&mut player, "r2");
    go(&mut player, "intro");
    let mut player = saved_and_resumed(&course, player.state());
    assert!(player.state().all_tracking_reported);
    go(&mut player, "r1");
    click(&mut player, "retry_quiz");
    assert!(player.state().all_tracking_reported);
    go(&mut player, "r2");
    click(&mut player, "retry_quiz");
    assert!(!player.state().all_tracking_reported);
    answer(&mut player, "q3", "right");
    assert_eq!(
        completions(&go(&mut player, "r2")),
        [CompletionStatus::Passed]
    );
}

#[test]
fn a_reported_rule_tells_that_a_quiz_was_submitted_with_open_questions() {
    let course = course(|value| {
        second_reports(value);
        all_rules(value, "r1");
        again_buttons(value);
        value["build_id"] = json!("11111111-1111-4111-8111-111111111111");
    });
    let mut player = started(&course);
    done(&mut player);
    answer(&mut player, "q1", "wrong");
    assert_eq!(
        completions(&go(&mut player, "r1")),
        [CompletionStatus::Failed]
    );
    go(&mut player, "intro");
    let failed = Some(QuizRuleStatus::Reported(CompletionStatus::Failed));
    let mut restarted = saved_and_resumed(&course, player.state());
    assert_eq!(quiz_status(&restarted), failed);
    click(&mut restarted, "restart_course");
    assert!(!restarted.state().all_tracking_reported);
    let mut player = saved_and_resumed(&course, player.state());
    go(&mut player, "r2");
    click(&mut player, "retry_quiz");
    assert!(player.state().all_tracking_reported, "the other quiz");
    // The button on the intro takes every quiz again.
    go(&mut player, "intro");
    click(&mut player, "retry_quiz");
    assert!(!player.state().all_tracking_reported);
    let player = saved_and_resumed(&course, player.state());
    assert_eq!(quiz_status(&player), Some(QuizRuleStatus::Pending));

    // Progress of another build: the flag may be of other rules.
    let mut player = started(&course);
    done(&mut player);
    answer(&mut player, "q1", "wrong");
    go(&mut player, "r1");
    let mut new = course.clone();
    new.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    let text = encode_suspend(&course, player.state());
    let state = decode_suspend(&new, &text).expect("decode");
    let player = Player::resume(&new, state).expect("resume");
    assert_eq!(quiz_status(&player), Some(QuizRuleStatus::Pending));
}

/// Two quizzes; the second reports and is submitted only by a button on its results slide.
fn second_submits_by_button(attempts: u32) -> Course {
    course(|value| {
        second_reports(value);
        again_buttons(value);
        value["quizzes"][0]["settings"]["attempts"] = json!(attempts);
        let slide = &mut value["scenes"][0]["slides"][5];
        slide["triggers"]
            .as_array_mut()
            .expect("triggers")
            .retain(|trigger| trigger["action"]["action"] != "submit_results");
        slide["objects"]
            .as_array_mut()
            .expect("objects")
            .push(button("finish"));
        slide["triggers"]
            .as_array_mut()
            .expect("triggers")
            .push(on_click("finish", json!({ "action": "submit_results" })));
    })
}

/// Visit the results of the second quiz without submitting it, then close its questions.
fn close_second_unsubmitted(player: &mut Player<'_>) {
    go(player, "r2");
    answer(player, "q3", "right");
    assert_eq!(quiz_status(player), Some(QuizRuleStatus::Pending));
}

#[test]
fn a_locked_quiz_that_was_never_submitted_is_not_reported_after_a_resume() {
    let course = second_submits_by_button(0);
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "r1");
    close_second_unsubmitted(&mut player);
    let player = saved_and_resumed(&course, player.state());
    assert_eq!(quiz_status(&player), Some(QuizRuleStatus::Pending));
    let mut player = saved_and_resumed(&course, player.state());
    assert_eq!(quiz_status(&player), Some(QuizRuleStatus::Pending));
    // Once submitted, it stays so.
    go(&mut player, "r2");
    click(&mut player, "finish");
    go(&mut player, "intro");
    let player = saved_and_resumed(&course, player.state());
    let passed = Some(QuizRuleStatus::Reported(CompletionStatus::Passed));
    assert_eq!(quiz_status(&player), passed);
}

#[test]
fn a_quiz_stays_unsubmitted_after_a_new_start_that_keeps_another() {
    let course = second_submits_by_button(1);
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "r1");
    go(&mut player, "intro");
    click(&mut player, "restart_course");
    close_second_unsubmitted(&mut player);
    let player = saved_and_resumed(&course, player.state());
    assert_eq!(quiz_status(&player), Some(QuizRuleStatus::Pending));
}

#[test]
fn progress_that_does_not_say_what_was_submitted_is_judged_by_the_questions() {
    let course = second_submits_by_button(0);
    let mut player = started(&course);
    answer(&mut player, "q1", "right");
    go(&mut player, "r1");
    go(&mut player, "r2");
    answer(&mut player, "q3", "right");
    let mut state = player.state().clone();
    assert_eq!(state.quiz_submissions.len(), 3);
    state.quiz_submissions.clear();
    let player = saved_and_resumed(&course, &state);
    let passed = Some(QuizRuleStatus::Reported(CompletionStatus::Passed));
    assert_eq!(quiz_status(&player), passed);
}
