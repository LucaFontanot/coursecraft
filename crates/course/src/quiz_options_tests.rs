//! Quiz options in the model: what is saved, what validation refuses, which quiz
//! reports, and what a deleted slide takes along.

use serde_json::{Value as Json, json};

use crate::{Course, Severity, best_draw_total, draw_units};

fn question(id: &str) -> Json {
    json!({ "id": id, "title": id, "objects": [],
        "question": { "kind": "multiple_choice", "prompt": "P", "points": 10,
            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] } })
}

fn results(id: &str) -> Json {
    json!({ "id": id, "title": id, "objects": [],
        "triggers": [{ "action": { "action": "submit_results" },
            "when": { "event": "timeline_starts" } }] })
}

fn base() -> Json {
    json!({ "schema_version": 1, "id": "c", "title": "C",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            question("a1"), question("a2"), results("ra"),
            { "id": "d1", "title": "Draw", "objects": [], "draw": { "bank": "bank", "count": 2 } },
            results("rb")] }],
        "banks": [{ "id": "bank", "title": "Bank",
            "slides": [question("q1"), question("q2"), question("q3")] }],
        "quizzes": [
            { "id": "qa", "title": "First", "slide": "ra", "questions": ["a1", "a2"],
              "settings": { "passing_percent": 50 } },
            { "id": "qb", "title": "Second", "slide": "rb", "questions": ["d1"],
              "settings": { "passing_percent": 90, "time_limit_s": 60 } }] })
}

fn load(json: &Json) -> Course {
    serde_json::from_value(json.clone()).expect("course")
}

fn problems(json: &Json, severity: Severity) -> Vec<String> {
    load(json)
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == severity)
        .map(|issue| format!("{} {}", issue.path, issue.message))
        .collect()
}

#[track_caller]
fn assert_error(json: &Json, path: &str) {
    let found = problems(json, Severity::Error);
    assert!(
        found.iter().any(|p| p.starts_with(path)),
        "{path}: {found:?}"
    );
}

#[test]
fn a_course_without_the_options_is_saved_without_them() {
    let mut json = base();
    json.as_object_mut().expect("map").remove("quizzes");
    let saved = serde_json::to_value(load(&json)).expect("json").to_string();
    for key in [
        "quizzes",
        "question_defaults",
        "time_limit_s",
        "review_",
        "penalty",
        "draw_group",
        "always",
        "never",
    ] {
        assert!(!saved.contains(key), "{key} in {saved}");
    }
}

#[test]
fn the_options_survive_a_round_trip() {
    let mut json = base();
    json["question_defaults"] = json!({ "points": 5, "penalty": 1, "shuffle": true });
    json["quiz"] = json!({ "passing_percent": 80, "time_limit_s": 600,
        "review_hide_correct": true, "review_only_wrong": true });
    json["scenes"][0]["slides"][0]["question"]["penalty"] = json!(3);
    json["banks"][0]["slides"][0]["question"]["draw_group"] = json!("pair");
    json["scenes"][0]["slides"][3]["draw"]["always"] = json!(["q3"]);
    json["scenes"][0]["slides"][3]["draw"]["never"] = json!(["q2"]);
    let course = load(&json);
    let again = load(&serde_json::to_value(&course).expect("json"));
    assert_eq!(course, again);
    assert_eq!(problems(&json, Severity::Error), Vec::<String>::new());
}

#[test]
fn validation_refuses_what_a_quiz_cannot_use() {
    assert_eq!(problems(&base(), Severity::Error), Vec::<String>::new());
    let with = |pointer: &str, value: Json| {
        let mut json = base();
        *json.pointer_mut(pointer).expect("pointer") = value;
        json
    };
    assert_error(&with("/quizzes/1/id", json!("qa")), "/quizzes/1/id");
    assert_error(&with("/quizzes/0/title", json!(" ")), "/quizzes/0/title");
    assert_error(&with("/quizzes/0/slide", json!("gone")), "/quizzes/0/slide");
    assert_error(&with("/quizzes/0/slide", json!("a1")), "/quizzes/0/slide");
    assert_error(&with("/quizzes/1/slide", json!("ra")), "/quizzes/1/slide");
    assert_error(
        &with("/quizzes/0/questions", json!([])),
        "/quizzes/0/questions",
    );
    assert_error(
        &with("/quizzes/0/questions", json!(["a1", "a1"])),
        "/quizzes/0/questions/1",
    );
    assert_error(
        &with("/quizzes/0/questions", json!(["q1"])),
        "/quizzes/0/questions/0",
    );
    for seconds in [0, 9, 86_401] {
        assert_error(
            &with("/quizzes/1/settings/time_limit_s", json!(seconds)),
            "/quizzes/1/settings/time_limit_s",
        );
    }
    let mut json = base();
    json["scenes"][0]["slides"][0]["question"]["penalty"] = json!(1001);
    assert_error(&json, "/scenes/0/slides/0/question/penalty");
}

#[test]
fn validation_checks_what_a_draw_always_and_never_includes() {
    let with = |draw: Json| {
        let mut json = base();
        json["scenes"][0]["slides"][3]["draw"] = draw;
        json
    };
    let at = "/scenes/0/slides/3/draw";
    assert_error(
        &with(json!({ "bank": "bank", "count": 2, "always": ["a1"] })),
        &format!("{at}/always"),
    );
    assert_error(
        &with(json!({ "bank": "bank", "count": 2, "always": ["q1"], "never": ["q1"] })),
        &format!("{at}/never"),
    );
    assert_error(
        &with(json!({ "bank": "bank", "count": 1, "always": ["q1", "q2"] })),
        &format!("{at}/always"),
    );
    assert_error(
        &with(json!({ "bank": "bank", "count": 2, "never": ["q1", "q2"] })),
        &format!("{at}/count"),
    );
    let mut json = with(json!({ "bank": "bank", "count": 1 }));
    for i in 0..3 {
        json["banks"][0]["slides"][i]["question"]["draw_group"] = json!("all");
    }
    assert_eq!(problems(&json, Severity::Error), Vec::<String>::new());
    assert!(
        problems(&json, Severity::Warning)
            .iter()
            .any(|p| p.starts_with(&format!("{at}/count"))),
        "a count the groups cannot make is a warning"
    );
}

#[test]
fn one_quiz_reports_to_the_lms() {
    let reporting = |json: &Json| {
        let course = load(json);
        let id = course.reporting_quiz_set().map(|quiz| quiz.id.clone());
        (id, course.reporting_quiz().map(|quiz| quiz.passing_percent))
    };
    // Every results slide has its quiz: the last one reports.
    let mut json = base();
    assert_eq!(reporting(&json), (Some("qb".to_owned()), Some(90)));
    // Tracking names another.
    json["tracking"] = json!({ "quiz": { "slide": "ra" } });
    assert_eq!(reporting(&json), (Some("qa".to_owned()), Some(50)));
    // A results slide of no quiz stands for the whole course.
    let mut json = base();
    json["quiz"] = json!({ "passing_percent": 70 });
    json["scenes"][0]["slides"]
        .as_array_mut()
        .expect("slides")
        .push(results("all"));
    assert_eq!(reporting(&json), (None, Some(70)));
    // No quiz with its own results slide: the course's quiz, as before.
    json.as_object_mut().expect("map").remove("quizzes");
    assert_eq!(reporting(&json), (None, Some(70)));
}

#[test]
fn a_slide_that_goes_leaves_no_reference() {
    let mut json = base();
    json["scenes"][0]["slides"][3]["draw"]["always"] = json!(["q3"]);
    let mut course = load(&json);
    course.drop_quiz_references(|id| ["a1", "rb", "q3"].contains(&id));
    assert_eq!(course.quizzes.len(), 1);
    assert_eq!(course.quizzes[0].questions, ["a2"]);
    let draw = course.slides().find_map(|s| s.draw.clone()).expect("draw");
    assert!(draw.always.is_empty());
    course.drop_quiz_references(|id| id == "a2");
    assert!(course.quizzes.is_empty(), "no question left");
}

#[test]
fn groups_and_totals() {
    let mut json = base();
    json["banks"][0]["slides"][0]["question"]["draw_group"] = json!("g");
    json["banks"][0]["slides"][2]["question"]["draw_group"] = json!("g");
    let course = load(&json);
    assert_eq!(draw_units(&course.banks[0].slides), [vec![0, 2], vec![1]]);
    assert_eq!(best_draw_total(&[2, 2], 3), 2);
    assert_eq!(best_draw_total(&[2, 3], 3), 3);
    assert_eq!(best_draw_total(&[], 3), 0);
    assert_eq!(best_draw_total(&[1, 1], usize::MAX), 2);
}

#[test]
fn the_most_points_of_a_quiz_count_the_best_draw() {
    let mut json = base();
    // The bank gives 3, 5 and 7 points; two are drawn.
    for (i, points) in [3, 5, 7].into_iter().enumerate() {
        json["banks"][0]["slides"][i]["question"]["points"] = json!(points);
    }
    let most = |json: &Json, quiz: Option<usize>| {
        let course = load(json);
        course.quiz_most_points(quiz.map(|at| &course.quizzes[at]))
    };
    assert_eq!(most(&json, Some(0)), 20);
    assert_eq!(most(&json, Some(1)), 12, "5 and 7");
    assert_eq!(most(&json, None), 32, "every question");

    let draw = "/scenes/0/slides/3/draw";
    let with = |field: &str, id: &str| {
        let mut json = json.clone();
        json.pointer_mut(draw).expect("draw")[field] = json!([id]);
        json
    };
    assert_eq!(most(&with("always", "q1"), Some(1)), 10, "3 and 7");
    assert_eq!(most(&with("never", "q3"), Some(1)), 8, "3 and 5");

    // Questions of a group come together: 3 and 7, or 5 alone.
    let mut grouped = json.clone();
    for i in [0, 2] {
        grouped["banks"][0]["slides"][i]["question"]["draw_group"] = json!("g");
    }
    assert_eq!(most(&grouped, Some(1)), 10);

    // Practice gives no points.
    json["scenes"][0]["slides"][0]["question"]["practice"] = json!(true);
    assert_eq!(most(&json, Some(0)), 10);
}

#[test]
fn a_pass_mark_out_of_reach_is_a_warning() {
    for (quiz, mark, reach) in [(0, 20, true), (0, 21, false), (1, 20, true), (1, 21, false)] {
        let mut json = base();
        json["quizzes"][quiz]["settings"]["passing_points"] = json!(mark);
        assert!(problems(&json, Severity::Error).is_empty());
        let path = format!("/quizzes/{quiz}/settings/passing_points");
        let warned = problems(&json, Severity::Warning)
            .iter()
            .any(|problem| problem.starts_with(&path));
        assert_eq!(warned, !reach, "quiz {quiz}, {mark} points");
    }
    let mut json = base();
    json["quiz"] = json!({ "passing_percent": 50, "passing_points": 41 });
    let warned = |json: &Json| {
        problems(json, Severity::Warning)
            .iter()
            .any(|problem| problem.starts_with("/quiz/passing_points"))
    };
    assert!(warned(&json));
    json["quiz"]["passing_points"] = json!(40);
    assert!(!warned(&json));
}
