//! Regression tests for timed quizzes, freeform grading at time limits,
//! choice-object focus/clicks, shared-question quiz retries, results reports,
//! and answer review on resetting slides.

use coursecraft_course::{CompletionStatus, Course, Value};
use coursecraft_logic::{Effect, Input, Player};
use serde_json::{Value as Json, json};

fn make_course(v: Json) -> Course {
    let course: Course = serde_json::from_value(v).expect("valid test course JSON");
    course.for_play().into_owned()
}

fn mc_question(points: u32, attempts: u32) -> Json {
    json!({
        "kind": "multiple_choice",
        "prompt": "Pick A",
        "points": points,
        "attempts": attempts,
        "choices": [
            { "id": "a", "text": "A", "correct": true },
            { "id": "b", "text": "B", "correct": false }
        ]
    })
}

/// Two timed quizzes expiring on the same tick must grade the unsent answer on
/// screen before jumping to the first ended quiz's results slide.
#[test]
fn two_quizzes_expiring_same_tick_grade_unsent_answer_before_jumping() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "two-timed",
        "title": "Two Timed Quizzes",
        "quizzes": [
            {
                "id": "qa",
                "title": "Quiz A",
                "slide": "res_a",
                "questions": ["q1"],
                "settings": { "passing_percent": 50, "time_limit_s": 30 }
            },
            {
                "id": "qb",
                "title": "Quiz B",
                "slide": "res_b",
                "questions": ["q2"],
                "settings": { "passing_percent": 50, "time_limit_s": 20 }
            }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                { "id": "q1", "title": "Q1", "objects": [], "question": mc_question(10, 1) },
                { "id": "q2", "title": "Q2", "objects": [], "question": mc_question(10, 1) },
                {
                    "id": "res_a", "title": "Results A", "objects": [],
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                },
                {
                    "id": "res_b", "title": "Results B", "objects": [],
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                }
            ]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 10_000 });
    p.handle(&Input::Next);
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("q2"));
    p.handle(&Input::SelectChoice { choice: "a".into() });
    let effects = p.handle(&Input::Tick { ms: 20_000 });

    let qb_result = effects.iter().find_map(|e| match e {
        Effect::QuizResult {
            quiz: Some(id),
            raw,
            passed,
            ..
        } if id == "qb" => Some((*raw, *passed)),
        _ => None,
    });
    assert_eq!(qb_result, Some((10, true)));
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("res_a"));
}

/// When a quiz expires on the same tick as a standalone timed question on
/// screen, the standalone question's unsent answer is still graded before
/// jumping to the quiz's results slide.
#[test]
fn quiz_and_unrelated_question_expiring_same_tick_grade_question_before_jump() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "quiz-and-q-time",
        "title": "Quiz And Question Time",
        "quizzes": [
            {
                "id": "qa",
                "title": "Quiz A",
                "slide": "res_a",
                "questions": ["q1"],
                "settings": { "passing_percent": 50, "time_limit_s": 30 }
            }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                { "id": "q1", "title": "Q1", "objects": [], "question": mc_question(10, 1) },
                {
                    "id": "q2",
                    "title": "Q2",
                    "objects": [],
                    "question": {
                        "kind": "multiple_choice",
                        "prompt": "Pick A",
                        "points": 10,
                        "attempts": 1,
                        "time_limit_s": 20,
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B", "correct": false }
                        ]
                    }
                },
                {
                    "id": "res_a", "title": "Results A", "objects": [],
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                }
            ]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Tick { ms: 10_000 });
    p.handle(&Input::Next);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Tick { ms: 20_000 });

    assert_eq!(
        p.state().answers.get("q2").map(|a| (a.correct, a.points)),
        Some((true, 10))
    );
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("res_a"));
}

/// A freeform question whose `correct_when` changes result via a variable is
/// graded at time limit, an unchanged wrong result is not re-graded, and a
/// right answer already sent is never reversed when time runs out.
#[test]
fn freeform_time_limit_grades_changed_verdict_and_never_reverses_right_answer() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "ff-var-time",
        "title": "Freeform Var Time",
        "variables": [{ "name": "score_var", "value": 0 }],
        "quiz": { "passing_percent": 50, "time_limit_s": 20 },
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Q1",
                    "player": { "show_submit": true },
                    "objects": [{
                        "id": "opt",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                        "frame": { "x": 10, "y": 10, "w": 50, "h": 50 },
                        "states": [{ "name": "selected" }]
                    }],
                    "question": {
                        "kind": "freeform",
                        "prompt": "Select opt and set score_var = 10",
                        "choices": [],
                        "points": 10,
                        "attempts": 2,
                        "correct_when": {
                            "all": [
                                { "object_state": { "object": "opt", "state": "selected", "is": true } },
                                { "compare": { "variable": "score_var", "op": "eq", "value": 10 } }
                            ]
                        }
                    }
                },
                {
                    "id": "res", "title": "Results", "objects": [],
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                }
            ]
        }]
    }));

    // Case 1: wrong submit -> variable flips correct_when to true -> graded at time limit.
    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Click {
        object: "opt".into(),
    });
    let e1 = p.handle(&Input::Submit);
    assert!(e1.iter().any(|e| matches!(
        e,
        Effect::QuestionAnswered {
            correct: false,
            points: 0,
            attempts_left: Some(1),
            ..
        }
    )));
    p.handle(&Input::SetVariable {
        variable: "score_var".into(),
        value: Value::Number(10.0),
    });
    let e2 = p.handle(&Input::Tick { ms: 20_000 });
    assert!(e2.iter().any(|e| matches!(
        e,
        Effect::QuestionAnswered {
            correct: true,
            points: 10,
            ..
        }
    )));

    // Case 2: wrong submit -> variable changes without changing correct_when -> NOT re-graded.
    let mut p2 = Player::new(&course).expect("player");
    p2.handle(&Input::Start);
    p2.handle(&Input::Click {
        object: "opt".into(),
    });
    p2.handle(&Input::Submit);
    p2.handle(&Input::SetVariable {
        variable: "score_var".into(),
        value: Value::Number(5.0),
    });
    let e_same = p2.handle(&Input::Tick { ms: 20_000 });
    assert!(
        !e_same
            .iter()
            .any(|e| matches!(e, Effect::QuestionAnswered { .. })),
        "unchanged wrong verdict must not consume another attempt at time limit"
    );
    assert_eq!(p2.state().answers.get("q1").map(|a| a.attempts), Some(1));

    // Case 3: right answer already sent -> variable later flips correct_when to false -> stays right.
    let mut p3 = Player::new(&course).expect("player");
    p3.handle(&Input::Start);
    p3.handle(&Input::Click {
        object: "opt".into(),
    });
    p3.handle(&Input::SetVariable {
        variable: "score_var".into(),
        value: Value::Number(10.0),
    });
    p3.handle(&Input::Submit);
    p3.handle(&Input::SetVariable {
        variable: "score_var".into(),
        value: Value::Number(0.0),
    });
    let e_keep = p3.handle(&Input::Tick { ms: 20_000 });
    assert!(
        !e_keep
            .iter()
            .any(|e| matches!(e, Effect::QuestionAnswered { .. }))
    );
    assert_eq!(
        p3.state().answers.get("q1").map(|a| (a.correct, a.points)),
        Some((true, 10))
    );
}

/// Choice objects (`pick_on_slide` shapes with a `selected` state and regular
/// button choice objects) do not emit duplicate keyboard stops and ignore direct
/// click toggles of their built-in state.
#[test]
fn choice_objects_omit_duplicate_keyboard_stops_and_ignore_click_state_toggles() {
    let pick_course = make_course(json!({
        "schema_version": 1,
        "id": "pick-on-slide",
        "title": "Pick On Slide",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "q1",
                "title": "Q1",
                "player": { "show_submit": true },
                "objects": [
                    {
                        "id": "card_a",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                        "frame": { "x": 10, "y": 10, "w": 80, "h": 50 },
                        "states": [{ "name": "selected" }]
                    },
                    {
                        "id": "card_b",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#224488" },
                        "frame": { "x": 110, "y": 10, "w": 80, "h": 50 },
                        "states": [{ "name": "selected" }]
                    }
                ],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "",
                    "pick_on_slide": true,
                    "points": 10,
                    "attempts": 1,
                    "choices": [
                        { "id": "a", "text": "A", "object": "card_a", "correct": true },
                        { "id": "b", "text": "B", "object": "card_b", "correct": false }
                    ]
                }
            }]
        }]
    }));

    let mut p = Player::new(&pick_course).expect("player");
    p.handle(&Input::Start);
    assert!(!p.keyboard_objects().contains(&"card_a".to_owned()));
    assert!(!p.keyboard_objects().contains(&"card_b".to_owned()));
    // Direct Click must not toggle built-in `selected` before or after locking.
    p.handle(&Input::Click {
        object: "card_b".into(),
    });
    assert_ne!(p.object_state("card_b"), Some("selected"));
    p.handle(&Input::SelectChoice { choice: "a".into() });
    assert_eq!(p.object_state("card_a"), Some("selected"));
    p.handle(&Input::Submit);
    assert!(p.question_locked());
    p.handle(&Input::Click {
        object: "card_b".into(),
    });
    assert_ne!(p.object_state("card_b"), Some("selected"));

    // Sibling: button choice object without pick_on_slide is also omitted from keyboard_objects.
    let btn_course = make_course(json!({
        "schema_version": 1,
        "id": "choice-btn",
        "title": "Choice Button",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "q1",
                "title": "Q1",
                "player": { "show_submit": true },
                "objects": [
                    {
                        "id": "btn_a",
                        "kind": { "type": "button", "label": "A" },
                        "frame": { "x": 10, "y": 10, "w": 80, "h": 40 },
                        "states": [{ "name": "selected" }]
                    },
                    {
                        "id": "btn_b",
                        "kind": { "type": "button", "label": "B" },
                        "frame": { "x": 110, "y": 10, "w": 80, "h": 40 },
                        "states": [{ "name": "selected" }]
                    }
                ],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Pick",
                    "points": 10,
                    "attempts": 1,
                    "choices": [
                        { "id": "a", "text": "A", "object": "btn_a", "correct": true },
                        { "id": "b", "text": "B", "object": "btn_b", "correct": false }
                    ]
                }
            }]
        }]
    }));
    let mut pb = Player::new(&btn_course).expect("player");
    pb.handle(&Input::Start);
    assert!(!pb.keyboard_objects().contains(&"btn_a".to_owned()));
    assert!(!pb.keyboard_objects().contains(&"btn_b".to_owned()));
}

/// `results_report` reads `prompt_object` text (with variable expansion) and
/// `choice.object` text before falling back to `question.prompt` or slide title.
#[test]
fn results_report_uses_prompt_object_and_choice_object_text() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "prompt-obj-report",
        "title": "Prompt Object Report",
        "variables": [{ "name": "rhs", "value": "2" }],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "q1",
                "title": "Generic Slide Title",
                "player": { "show_submit": true },
                "objects": [
                    {
                        "id": "prompt_txt",
                        "kind": { "type": "text", "text": "What is 2 + %rhs%?" },
                        "frame": { "x": 20, "y": 20, "w": 400, "h": 40 }
                    },
                    {
                        "id": "ans_a",
                        "kind": { "type": "text", "text": "Four" },
                        "frame": { "x": 20, "y": 80, "w": 120, "h": 40 }
                    },
                    {
                        "id": "ans_b",
                        "kind": { "type": "text", "text": "Five" },
                        "frame": { "x": 160, "y": 80, "w": 120, "h": 40 }
                    }
                ],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "",
                    "prompt_object": "prompt_txt",
                    "pick_on_slide": true,
                    "points": 10,
                    "attempts": 1,
                    "choices": [
                        { "id": "a", "text": "", "object": "ans_a", "correct": true },
                        { "id": "b", "text": "", "object": "ans_b", "correct": false }
                    ]
                }
            }]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::SelectChoice { choice: "b".into() });
    p.handle(&Input::Submit);

    let report = p.results_report(None);
    assert_eq!(report.questions.len(), 1);
    assert_eq!(report.questions[0].prompt, "What is 2 + 2?");
    assert!(!report.questions[0].prompt_is_title);
    assert_eq!(report.questions[0].answer.as_deref(), Some("Five"));
    assert_eq!(report.questions[0].right_answer.as_deref(), Some("Four"));
}

/// Entering a `revisit: reset` question slide during `review_quiz` preserves
/// its durable `visited_objects` state.
#[test]
fn review_quiz_on_revisit_reset_slide_preserves_visited_objects() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "review-reset-visited",
        "title": "Review Reset Visited",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                {
                    "id": "q1",
                    "title": "Q1",
                    "revisit": "reset",
                    "player": { "show_submit": true },
                    "objects": [{
                        "id": "hint_btn",
                        "kind": { "type": "button", "label": "Hint" },
                        "frame": { "x": 20, "y": 20, "w": 100, "h": 40 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "hint_btn" },
                        "condition": { "object_visited": { "object": "hint_btn", "is": true } },
                        "action": { "action": "show_layer", "layer": "unused" }
                    }],
                    "layers": [{ "id": "unused", "name": "Unused", "objects": [] }],
                    "question": mc_question(10, 1)
                },
                {
                    "id": "res",
                    "title": "Results",
                    "objects": [{
                        "id": "rev",
                        "kind": { "type": "button", "label": "Review" },
                        "frame": { "x": 20, "y": 20, "w": 100, "h": 40 }
                    }],
                    "triggers": [{
                        "when": { "event": "click", "object": "rev" },
                        "action": { "action": "review_quiz" }
                    }]
                }
            ]
        }]
    }));

    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::Click {
        object: "hint_btn".into(),
    });
    assert!(
        p.state()
            .visited_objects
            .get("q1")
            .is_some_and(|s| s.contains("hint_btn"))
    );
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    p.handle(&Input::Next);
    p.handle(&Input::Click {
        object: "rev".into(),
    });
    assert!(p.is_reviewing());
    assert!(
        p.state()
            .visited_objects
            .get("q1")
            .is_some_and(|s| s.contains("hint_btn"))
    );
}

/// Retrying a quiz that shares a question with the reporting quiz clears a
/// stale `Failed` `held_quiz` (and reopens a failed report), while preserving a
/// held or already-reported `Passed` result.
#[test]
fn retry_quiz_sharing_question_with_reporting_quiz_reopens_failed_and_keeps_passed() {
    let course = make_course(json!({
        "schema_version": 1,
        "id": "shared-retry-held",
        "title": "Shared Retry Held",
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
            "quiz": { "slide": "res_b" }
        },
        "quizzes": [
            {
                "id": "qa",
                "title": "Quiz A",
                "slide": "res_a",
                "questions": ["q_shared"],
                "settings": { "passing_percent": 80 }
            },
            {
                "id": "qb",
                "title": "Quiz B",
                "slide": "res_b",
                "questions": ["q_shared"],
                "settings": { "passing_percent": 80 }
            }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                { "id": "q_shared", "title": "Shared Q", "player": { "show_submit": true }, "objects": [], "question": mc_question(10, 1) },
                {
                    "id": "res_b", "title": "Results B", "objects": [],
                    "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                },
                {
                    "id": "res_a", "title": "Results A",
                    "objects": [{ "id": "retry_a", "kind": { "type": "button", "label": "Retry A" }, "frame": { "x": 10, "y": 10, "w": 80, "h": 40 } }],
                    "triggers": [{ "when": { "event": "click", "object": "retry_a" }, "action": { "action": "retry_quiz" } }]
                },
                { "id": "end", "title": "End", "objects": [] }
            ]
        }]
    }));

    // Case 1: Failed held_quiz is cleared when retry_a clears q_shared.
    let mut p = Player::new(&course).expect("player");
    p.handle(&Input::Start);
    p.handle(&Input::SelectChoice { choice: "b".into() });
    p.handle(&Input::Submit);
    p.handle(&Input::Next); // res_b -> holds Failed
    assert_eq!(
        p.state().held_quiz.map(|h| h.status),
        Some(CompletionStatus::Failed)
    );
    p.handle(&Input::Next); // res_a
    p.handle(&Input::Click {
        object: "retry_a".into(),
    });
    assert!(!p.state().answers.contains_key("q_shared"));
    assert_eq!(p.state().held_quiz, None);

    // Case 2: Passed held_quiz and already-reported Passed result are never taken back.
    let mut p2 = Player::new(&course).expect("player");
    p2.handle(&Input::Start);
    p2.handle(&Input::SelectChoice { choice: "a".into() });
    p2.handle(&Input::Submit);
    p2.handle(&Input::Next); // res_b -> holds Passed
    assert_eq!(
        p2.state().held_quiz.map(|h| h.status),
        Some(CompletionStatus::Passed)
    );
    p2.handle(&Input::Next); // res_a
    p2.handle(&Input::Next); // end -> releases Passed and marks all_tracking_reported
    assert!(p2.state().all_tracking_reported);
    p2.handle(&Input::Previous); // res_a
    p2.handle(&Input::Click {
        object: "retry_a".into(),
    });
    assert!(
        p2.state().all_tracking_reported,
        "an already-reported Passed result must never be taken back by retrying a shared quiz"
    );
}
