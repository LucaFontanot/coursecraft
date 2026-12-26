//! Combined completion options: any or all of slides viewed, quiz result and a variable.

use coursecraft_course::{CompletionStatus, Course};

use crate::{Effect, Input, Player};

fn click(object: &str) -> Input {
    Input::Click {
        object: object.into(),
    }
}

/// q1 (question) → info (a "Done" button sets `done`) → last. Each slide has `next` and
/// `back` inputs through the player; `tracking` is the course's completion rule.
fn course(tracking: serde_json::Value) -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "rule",
        "title": "Rule",
        "quiz": { "passing_percent": 50 },
        "variables": [{ "name": "done", "value": false }],
        "tracking": tracking,
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Question",
                    "duration_ms": 5000,
                    "question": {
                        "kind": "multiple_choice",
                        "prompt": "Pick a",
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B" }
                        ],
                        "points": 10
                    },
                    "objects": [{
                        "id": "submit",
                        "kind": { "type": "button", "label": "Submit" },
                        "frame": { "x": 0, "y": 0, "w": 100, "h": 40 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "submit" },
                        "action": { "action": "submit_question" }
                    }]
                },
                {
                    "id": "info",
                    "title": "Info",
                    "duration_ms": 5000,
                    "objects": [
                        {
                            "id": "set",
                            "kind": { "type": "button", "label": "Done" },
                            "frame": { "x": 0, "y": 0, "w": 100, "h": 40 }
                        },
                        {
                            "id": "complete",
                            "kind": { "type": "button", "label": "Complete" },
                            "frame": { "x": 0, "y": 60, "w": 100, "h": 40 }
                        }
                    ],
                    "triggers": [
                        {
                            "when": { "event": "click", "object": "set" },
                            "action": { "action": "set_variable", "variable": "done", "op": "assign", "value": true }
                        },
                        {
                            "when": { "event": "click", "object": "complete" },
                            "action": { "action": "complete_course", "status": "completed" }
                        }
                    ]
                },
                { "id": "last", "title": "Last", "duration_ms": 5000 }
            ]
        }]
    });
    Course::from_json(&json.to_string()).expect("course")
}

fn completions(effects: &[Effect]) -> Vec<CompletionStatus> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Completion { status } => Some(*status),
            _ => None,
        })
        .collect()
}

fn scores(effects: &[Effect]) -> Vec<(u8, CompletionStatus)> {
    effects
        .iter()
        .filter_map(|e| match e {
            Effect::Score {
                percent, status, ..
            } => Some((*percent, *status)),
            _ => None,
        })
        .collect()
}

fn answer(p: &mut Player<'_>, choice: &str) -> Vec<Effect> {
    p.handle(&Input::SelectChoice {
        choice: choice.into(),
    });
    p.handle(&click("submit"))
}

/// Rebuild the player from its state, as a host does every frame.
fn next_frame<'c>(course: &'c Course, p: Player<'c>) -> Player<'c> {
    Player::resume(course, p.into_state()).expect("same state")
}

/// Save, close and open again.
fn relaunch<'c>(course: &'c Course, p: &Player<'_>) -> Player<'c> {
    let saved = crate::encode_suspend(course, p.state());
    let state = crate::decode_suspend(course, &saved).expect("decode");
    Player::resume(course, state).expect("resume")
}

#[test]
fn any_reports_once_when_the_variable_becomes_true() {
    let c = course(serde_json::json!({ "variable": "done" }));
    let mut p = Player::new(&c).expect("player");
    assert!(completions(&p.handle(&Input::Start)).is_empty());
    p.handle(&Input::Next);
    p = next_frame(&c, p);
    assert_eq!(
        completions(&p.handle(&click("set"))),
        vec![CompletionStatus::Completed]
    );
    p = next_frame(&c, p);
    assert!(completions(&p.handle(&click("set"))).is_empty());
    let mut again = relaunch(&c, &p);
    assert!(
        completions(&again.handle(&Input::Start)).is_empty(),
        "a relaunch does not report twice"
    );
}

#[test]
fn a_variable_that_is_true_from_the_start_reports_on_start() {
    let mut c = course(serde_json::json!({ "variable": "done" }));
    for variable in &mut c.variables {
        variable.value = coursecraft_course::Value::Bool(true);
    }
    let p = Player::new(&c).expect("player");
    // The host rebuilds the player while its start screen is up.
    let mut p = next_frame(&c, p);
    assert_eq!(
        completions(&p.handle(&Input::Start)),
        vec![CompletionStatus::Completed]
    );
}

#[test]
fn all_waits_for_each_enabled_condition() {
    let c = course(serde_json::json!({
        "rule": "all",
        "slides_viewed": { "mode": "all" },
        "quiz": {},
        "variable": "done"
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    let fx = answer(&mut p, "a");
    assert!(completions(&fx).is_empty(), "the quiz alone is not enough");
    assert_eq!(
        scores(&fx),
        vec![(100, CompletionStatus::Incomplete)],
        "the score is sent at once, without a status"
    );
    p = next_frame(&c, p);
    p.handle(&Input::Next);
    p = next_frame(&c, p);
    assert!(completions(&p.handle(&click("set"))).is_empty());
    let fx = p.handle(&Input::Next);
    assert_eq!(completions(&fx), vec![CompletionStatus::Passed]);
    assert_eq!(scores(&fx), vec![(100, CompletionStatus::Passed)]);
    p = next_frame(&c, p);
    assert!(completions(&p.handle(&Input::Previous)).is_empty());
}

#[test]
fn all_reports_the_failed_quiz_once_the_rest_is_met() {
    let c = course(serde_json::json!({
        "rule": "all", "slides_viewed": { "mode": "all" }, "quiz": {}
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    assert!(completions(&answer(&mut p, "b")).is_empty());
    p.handle(&Input::Next);
    assert_eq!(
        completions(&p.handle(&Input::Next)),
        vec![CompletionStatus::Failed]
    );
}

#[test]
fn all_with_one_condition_behaves_like_any() {
    for rule in ["any", "all"] {
        let c = course(serde_json::json!({ "rule": rule, "quiz": {} }));
        let mut p = Player::new(&c).expect("player");
        p.handle(&Input::Start);
        let fx = answer(&mut p, "a");
        assert_eq!(completions(&fx), vec![CompletionStatus::Passed], "{rule}");
        assert_eq!(scores(&fx), vec![(100, CompletionStatus::Passed)], "{rule}");
    }
}

#[test]
fn all_without_any_condition_never_reports() {
    let c = course(serde_json::json!({ "rule": "all" }));
    let mut p = Player::new(&c).expect("player");
    let mut fx = p.handle(&Input::Start);
    fx.extend(p.handle(&Input::Next));
    fx.extend(p.handle(&Input::Next));
    assert!(completions(&fx).is_empty());
}

#[test]
fn a_complete_course_trigger_does_not_wait() {
    let c = course(serde_json::json!({
        "rule": "all", "slides_viewed": { "mode": "all" }, "variable": "done"
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Next);
    assert_eq!(
        completions(&p.handle(&click("complete"))),
        vec![CompletionStatus::Completed]
    );
}

#[test]
fn a_held_quiz_result_survives_a_relaunch() {
    let c = course(serde_json::json!({
        "rule": "all", "slides_viewed": { "mode": "all" }, "quiz": {}
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    answer(&mut p, "a");
    p.handle(&Input::Next);
    let mut p = relaunch(&c, &p);
    assert!(completions(&p.handle(&Input::Start)).is_empty());
    assert_eq!(
        completions(&p.handle(&Input::Next)),
        vec![CompletionStatus::Passed]
    );
    let mut p = relaunch(&c, &p);
    assert!(completions(&p.handle(&Input::Start)).is_empty());
}

#[test]
fn a_retry_with_partial_answers_does_not_come_back_as_a_result() {
    let c = course(serde_json::json!({
        "rule": "all", "slides_viewed": { "mode": "all" }, "quiz": {}
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    answer(&mut p, "b");
    // A failed result, then a retry and an answer that was not submitted as a result.
    p.st.tracking_reports.forget_unpassed_quiz();
    p.handle(&Input::Next);
    let mut p = relaunch(&c, &p);
    assert!(p.state().tracking_reports.quiz.is_none());
    p.handle(&Input::Start);
    assert!(
        completions(&p.handle(&Input::Next)).is_empty(),
        "nothing was submitted since the retry"
    );
}

#[test]
fn a_held_pass_survives_a_retry_and_a_relaunch() {
    let c = course(serde_json::json!({
        "rule": "all", "slides_viewed": { "mode": "all" }, "quiz": {}
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    answer(&mut p, "a");
    // What a retry leaves: the pass is kept, the answers are gone.
    p.st.tracking_reports.forget_unpassed_quiz();
    p.st.answers.clear();
    p.handle(&Input::Next);
    let mut p = relaunch(&c, &p);
    p.handle(&Input::Start);
    let fx = p.handle(&Input::Next);
    assert_eq!(completions(&fx), vec![CompletionStatus::Passed]);
    assert_eq!(scores(&fx), vec![(100, CompletionStatus::Passed)]);
}

#[test]
fn data_without_the_reports_is_read_as_before() {
    let c = course(serde_json::json!({
        "rule": "all", "slides_viewed": { "mode": "all" }, "quiz": {}
    }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    answer(&mut p, "a");
    let mut state = p.state().clone();
    state.tracking_reports = crate::TrackingReports::default();
    let saved = crate::encode_suspend(&c, &state);
    assert!(saved.len() < crate::encode_suspend(&c, p.state()).len());
    let state = crate::decode_suspend(&c, &saved).expect("decode");
    let p = Player::resume(&c, state).expect("resume");
    assert_eq!(
        p.state().tracking_reports.quiz.map(|held| held.status),
        Some(CompletionStatus::Passed)
    );
}

#[test]
fn an_option_met_before_the_reports_were_saved_still_reports_once() {
    let old = course(serde_json::json!({}));
    let mut p = Player::new(&old).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Next);
    p.handle(&click("set"));
    p.handle(&Input::Next);
    let mut state = p.state().clone();
    state.tracking_reports = crate::TrackingReports::default();
    let saved = crate::encode_suspend(&old, &state);
    for tracking in [
        serde_json::json!({ "variable": "done" }),
        serde_json::json!({ "rule": "all", "slides_viewed": { "mode": "all" }, "variable": "done" }),
    ] {
        let new = course(tracking);
        let state = crate::decode_suspend(&new, &saved).expect("decode");
        let p = Player::resume(&new, state).expect("resume");
        let mut p = next_frame(&new, p);
        assert_eq!(
            completions(&p.handle(&Input::Start)),
            vec![CompletionStatus::Completed]
        );
        let mut p = relaunch(&new, &p);
        assert!(completions(&p.handle(&Input::Start)).is_empty());
    }
}

#[test]
fn a_rule_the_learner_already_meets_reports_on_the_next_start() {
    let old = course(serde_json::json!({}));
    let mut p = Player::new(&old).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Next);
    p.handle(&click("set"));
    p.handle(&Input::Next);
    let saved = crate::encode_suspend(&old, p.state());
    for tracking in [
        serde_json::json!({ "slides_viewed": { "mode": "all" } }),
        serde_json::json!({ "variable": "done" }),
        serde_json::json!({ "rule": "all", "slides_viewed": { "mode": "all" }, "variable": "done" }),
    ] {
        let new = course(tracking);
        let state = crate::decode_suspend(&new, &saved).expect("decode");
        let mut p = Player::resume(&new, state).expect("resume");
        // The host rebuilds the player while its start screen is up.
        p = next_frame(&new, p);
        assert_eq!(
            completions(&p.handle(&Input::Start)),
            vec![CompletionStatus::Completed]
        );
        let mut p = relaunch(&new, &p);
        assert!(completions(&p.handle(&Input::Start)).is_empty());
    }
}

#[test]
fn a_variable_reported_and_false_at_close_does_not_report_twice() {
    let c = course(serde_json::json!({ "variable": "done" }));
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Next);
    assert_eq!(completions(&p.handle(&click("set"))).len(), 1);
    let set = |value| Input::SetVariable {
        variable: "done".into(),
        value: coursecraft_course::Value::Bool(value),
    };
    assert!(completions(&p.handle(&set(false))).is_empty());
    let mut p = relaunch(&c, &p);
    assert!(completions(&p.handle(&Input::Start)).is_empty());
    assert!(completions(&p.handle(&click("set"))).is_empty());
}
