//! Commands for quiz options: draws, quizzes with their own results slide, settings and
//! defaults for new questions.

use serde_json::{Value as Json, json};

use crate::Session;

fn session() -> Session {
    let question = |id: &str| {
        json!({ "id": id, "title": id, "objects": [],
            "question": { "kind": "multiple_choice", "prompt": "P", "points": 10,
                "choices": [{ "id": "a", "text": "A", "correct": true },
                    { "id": "b", "text": "B" }] } })
    };
    let course = json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc",
            "slides": [question("a1"), question("a2"), question("a3")] }],
        "banks": [
            { "id": "bank", "title": "Bank",
              "slides": [question("q1"), question("q2"), question("q3")] },
            { "id": "other", "title": "Other", "slides": [question("o1")] }] });
    let mut session = Session::blank("C");
    session.course = serde_json::from_value(course).expect("course");
    session
}

#[track_caller]
fn ok(s: &mut Session, id: &str, params: Json) -> Json {
    s.execute(id, &params)
        .unwrap_or_else(|error| panic!("{id}: {error}"))
}

#[track_caller]
fn refused(s: &mut Session, id: &str, params: Json) {
    let before = s.course.clone();
    assert!(s.execute(id, &params).is_err(), "{id} {params}");
    assert_eq!(s.course, before, "{id} left a change behind");
}

#[test]
fn a_draw_takes_and_forgets_its_lists() {
    let mut s = session();
    let id = ok(
        &mut s,
        "draw.insert",
        json!({ "bank": "bank", "count": 2, "always": ["q1"] }),
    )["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let draw = |s: &Session| {
        s.course
            .slide(&id)
            .and_then(|sl| sl.draw.clone())
            .expect("draw")
    };
    ok(
        &mut s,
        "draw.update",
        json!({ "slide": id, "never": ["q2"] }),
    );
    assert_eq!(draw(&s).always, ["q1"]);
    assert_eq!(draw(&s).never, ["q2"]);
    s.undo().expect("undo");
    assert!(draw(&s).never.is_empty());
    s.redo().expect("redo");
    // A bank slide that goes is forgotten by the draw.
    ok(&mut s, "draw.update", json!({ "slide": id, "count": 1 }));
    ok(&mut s, "bank.remove_slide", json!({ "slide": "q2" }));
    assert!(draw(&s).never.is_empty());
    // Another bank has other questions.
    ok(
        &mut s,
        "draw.update",
        json!({ "slide": id, "bank": "other" }),
    );
    assert!(draw(&s).always.is_empty());
    refused(
        &mut s,
        "draw.insert",
        json!({ "bank": "bank", "count": 1, "always": ["nope"] }),
    );
}

#[test]
fn quiz_settings_change_one_at_a_time() {
    let mut s = session();
    refused(&mut s, "course.set_quiz", json!({ "time_limit_s": 60 }));
    ok(
        &mut s,
        "course.set_quiz",
        json!({ "passing_percent": 70, "time_limit_s": 600, "review_hide_correct": true }),
    );
    ok(&mut s, "course.set_quiz", json!({ "passing_percent": 60 }));
    let quiz = s.course.quiz.expect("quiz");
    assert_eq!(quiz.passing_percent, 60);
    assert_eq!(quiz.time_limit_s, Some(600));
    assert!(quiz.review_hide_correct);
    ok(&mut s, "course.set_quiz", json!({ "time_limit_s": null }));
    assert_eq!(s.course.quiz.expect("quiz").time_limit_s, None);
    refused(&mut s, "course.set_quiz", json!({ "time_limit_s": 5 }));
    refused(&mut s, "course.set_quiz", json!({ "passing_percent": 101 }));
}

#[test]
fn a_results_slide_gets_its_own_quiz() {
    let mut s = session();
    let made = ok(
        &mut s,
        "results.insert",
        json!({ "after": "a2", "questions": ["a1", "a2"], "title": "First",
            "passing_percent": 50 }),
    );
    let quiz = made["quiz"].as_str().expect("quiz").to_owned();
    let slide = made["slide"].as_str().expect("slide").to_owned();
    assert_eq!(s.course.quiz, None, "the course-wide quiz is not touched");
    let set = s.course.quiz_set(&quiz).expect("set").clone();
    assert_eq!(set.slide, slide);
    assert_eq!(set.settings.passing_percent, 50);
    let text = serde_json::to_string(s.course.slide(&slide).expect("slide")).expect("json");
    assert!(text.contains("%Quiz.ScorePercent%"), "{text}");
    assert!(!text.contains("%Course.Score"), "{text}");

    refused(
        &mut s,
        "quiz.insert",
        json!({ "slide": slide, "questions": ["a3"] }),
    );
    ok(
        &mut s,
        "quiz.update",
        json!({ "quiz": quiz, "questions": ["a1"], "review_only_wrong": true }),
    );
    refused(
        &mut s,
        "quiz.update",
        json!({ "quiz": quiz, "questions": [] }),
    );
    refused(
        &mut s,
        "quiz.update",
        json!({ "quiz": quiz, "questions": [slide] }),
    );
    let set = s.course.quiz_set(&quiz).expect("set").clone();
    assert_eq!(set.questions, ["a1"]);
    assert_eq!(set.settings.passing_percent, 50);
    assert!(set.settings.review_only_wrong);
    // Deleting its results slide deletes the quiz, and undo brings both back.
    ok(&mut s, "slide.delete", json!({ "slide": slide }));
    assert!(s.course.quizzes.is_empty());
    s.undo().expect("undo");
    assert_eq!(s.course.quizzes.len(), 1);
    ok(&mut s, "quiz.delete", json!({ "quiz": quiz }));
    assert!(s.course.quizzes.is_empty());
    refused(&mut s, "quiz.delete", json!({ "quiz": quiz }));
}

#[test]
fn new_questions_start_with_the_course_defaults() {
    let mut s = session();
    ok(
        &mut s,
        "course.set_question_defaults",
        json!({ "points": 4, "penalty": 1, "attempts": 3, "shuffle": true }),
    );
    let id = ok(&mut s, "bank.add_question", json!({ "bank": "bank" }))["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let q = s
        .course
        .slide(&id)
        .and_then(|sl| sl.question.clone())
        .expect("question");
    assert_eq!(
        (q.points, q.penalty, q.attempts, q.shuffle),
        (4, 1, 3, true)
    );
    // A survey has no score and no choices to shuffle.
    let id = ok(
        &mut s,
        "bank.add_question",
        json!({ "bank": "bank", "kind": "essay" }),
    )["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let q = s
        .course
        .slide(&id)
        .and_then(|sl| sl.question.clone())
        .expect("question");
    assert_eq!((q.penalty, q.shuffle), (0, false));
    ok(
        &mut s,
        "course.set_question_defaults",
        json!({ "points": null, "penalty": null, "attempts": null, "shuffle": null }),
    );
    assert!(s.course.question_defaults.is_default());
    refused(
        &mut s,
        "course.set_question_defaults",
        json!({ "penalty": 1001 }),
    );
}

#[test]
fn converted_and_outlined_questions_take_the_course_defaults() {
    let mut s = Session::blank("C");
    ok(
        &mut s,
        "course.set_question_defaults",
        json!({ "points": 4, "penalty": 1, "attempts": 3, "shuffle": true }),
    );
    ok(
        &mut s,
        "question.convert_slide",
        json!({ "slide": "slide1", "type": "custom" }),
    );
    let q = s
        .course
        .slide("slide1")
        .and_then(|sl| sl.question.clone())
        .expect("question");
    // A custom question has no choices to shuffle.
    assert_eq!(
        (q.points, q.penalty, q.attempts, q.shuffle),
        (4, 1, 3, false)
    );

    ok(
        &mut s,
        "course.import_outline",
        json!({ "outline": { "scenes": [{ "title": "S", "slides": [{ "title": "Quiz",
            "question": { "prompt": "P", "choices": [
                { "text": "A", "correct": true }, { "text": "B" }] } }] }] } }),
    );
    let q = s
        .course
        .slides()
        .filter_map(|sl| sl.question.as_ref())
        .find(|q| q.prompt == "P")
        .expect("question");
    assert_eq!(
        (q.points, q.penalty, q.attempts, q.shuffle),
        (4, 1, 3, true)
    );
}
