//! Tests for turning effects into LTI score reports.

use coursecraft_course::CompletionStatus;
use coursecraft_logic::Effect;

use crate::lti::{LtiReporter, ScoreReport};

fn score(percent: u8, status: CompletionStatus) -> Effect {
    Effect::Score {
        raw: u32::from(percent),
        max: 100,
        percent,
        status,
    }
}

fn completion(status: CompletionStatus) -> Effect {
    Effect::Completion { status }
}

#[test]
fn a_score_effect_becomes_a_reported_percentage() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(87, CompletionStatus::Passed)]);

    assert_eq!(
        reporter.take_pending(),
        Some(ScoreReport {
            percent: Some(87),
            status: "passed",
        })
    );
    assert!(!reporter.has_pending());
}

#[test]
fn a_completion_without_a_score_reports_progress_only() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[completion(CompletionStatus::Completed)]);

    assert_eq!(
        reporter.take_pending(),
        Some(ScoreReport {
            percent: None,
            status: "completed",
        })
    );
}

#[test]
fn score_and_completion_in_one_batch_are_one_score_report() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[
        score(55, CompletionStatus::Failed),
        completion(CompletionStatus::Failed),
    ]);

    assert_eq!(
        reporter.take_pending(),
        Some(ScoreReport {
            percent: Some(55),
            status: "failed",
        })
    );
    assert!(!reporter.has_pending());
}

#[test]
fn only_the_latest_unsent_report_is_kept() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[completion(CompletionStatus::Incomplete)]);
    reporter.record(&[completion(CompletionStatus::Completed)]);

    assert_eq!(
        reporter.take_pending(),
        Some(ScoreReport {
            percent: None,
            status: "completed",
        })
    );
    assert!(!reporter.has_pending());
}

#[test]
fn an_identical_report_after_one_was_sent_is_deduplicated() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(70, CompletionStatus::Passed)]);
    assert!(reporter.take_pending().is_some());
    reporter.mark_sent();

    reporter.record(&[score(70, CompletionStatus::Passed)]);
    assert_eq!(reporter.take_pending(), None);
}

#[test]
fn a_bare_completion_cannot_replace_a_sent_final_score() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(70, CompletionStatus::Passed)]);
    assert!(reporter.take_pending().is_some());
    reporter.mark_sent();

    reporter.record(&[completion(CompletionStatus::Completed)]);
    assert_eq!(reporter.take_pending(), None);
}

#[test]
fn a_failure_is_retried_once_then_given_up_as_lost() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(42, CompletionStatus::Failed)]);

    let first = reporter.take_pending().expect("first attempt");
    reporter.mark_failed();
    assert!(!reporter.lost());
    assert_eq!(
        reporter.take_pending(),
        Some(first),
        "the report is retried"
    );

    reporter.mark_failed();
    assert!(reporter.lost());
    assert_eq!(reporter.take_pending(), None);
}

#[test]
fn a_lost_reporter_ignores_later_effects() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[completion(CompletionStatus::Completed)]);
    assert!(reporter.take_pending().is_some());
    reporter.mark_failed();
    assert!(reporter.take_pending().is_some());
    reporter.mark_failed();
    assert!(reporter.lost());

    reporter.record(&[score(100, CompletionStatus::Passed)]);
    assert_eq!(reporter.take_pending(), None);
}

#[test]
fn report_json_uses_a_null_percentage_for_progress_only() {
    assert_eq!(
        ScoreReport {
            percent: Some(12),
            status: "passed",
        }
        .json_body(),
        r#"{"percent":12,"status":"passed"}"#
    );
    assert_eq!(
        ScoreReport {
            percent: None,
            status: "completed",
        }
        .json_body(),
        r#"{"percent":null,"status":"completed"}"#
    );
}

#[test]
fn a_sent_pass_cannot_be_overwritten_by_a_later_fail_or_lower_score() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(85, CompletionStatus::Passed)]);
    assert!(reporter.take_pending().is_some());
    reporter.mark_sent();

    reporter.record(&[score(40, CompletionStatus::Failed)]);
    assert_eq!(reporter.take_pending(), None);

    reporter.record(&[score(70, CompletionStatus::Passed)]);
    assert_eq!(reporter.take_pending(), None);

    reporter.record(&[score(95, CompletionStatus::Passed)]);
    assert_eq!(
        reporter.take_pending(),
        Some(ScoreReport {
            percent: Some(95),
            status: "passed",
        })
    );
}

#[test]
fn tr_11_lti_reporter_monotonic_and_batch_combination() {
    // 1. Slides-viewed alone -> {percent: None, status: "completed"}.
    let mut r = LtiReporter::new();
    r.record(&[completion(CompletionStatus::Completed)]);
    assert_eq!(
        r.take_pending(),
        Some(ScoreReport {
            percent: None,
            status: "completed",
        })
    );
    r.mark_sent();

    // View-all-slides-then-fail: never downgrades "completed" to "failed".
    r.record(&[
        score(40, CompletionStatus::Failed),
        completion(CompletionStatus::Failed),
    ]);
    assert_eq!(r.take_pending(), None);

    // View-all-slides-then-pass: upgrades to {Some(90), "passed"}.
    r.record(&[
        score(90, CompletionStatus::Passed),
        completion(CompletionStatus::Passed),
    ]);
    assert_eq!(
        r.take_pending(),
        Some(ScoreReport {
            percent: Some(90),
            status: "passed",
        })
    );
    r.mark_sent();

    // Pass -> fail: never downgrades.
    r.record(&[score(20, CompletionStatus::Failed)]);
    assert_eq!(r.take_pending(), None);

    // 2. Fail-then-view-all-slides across batches: upgrades to {Some(40), "completed"}.
    let mut r2 = LtiReporter::new();
    r2.record(&[
        score(40, CompletionStatus::Failed),
        completion(CompletionStatus::Failed),
    ]);
    assert_eq!(
        r2.take_pending(),
        Some(ScoreReport {
            percent: Some(40),
            status: "failed",
        })
    );
    r2.mark_sent();

    r2.record(&[completion(CompletionStatus::Completed)]);
    assert_eq!(
        r2.take_pending(),
        Some(ScoreReport {
            percent: Some(40),
            status: "completed",
        })
    );

    // 3. Same-batch [Score(40, Failed), Completion(Completed)] -> {Some(40), "completed"}.
    let mut r3 = LtiReporter::new();
    r3.record(&[
        score(40, CompletionStatus::Failed),
        completion(CompletionStatus::Failed),
        completion(CompletionStatus::Completed),
    ]);
    assert_eq!(
        r3.take_pending(),
        Some(ScoreReport {
            percent: Some(40),
            status: "completed",
        })
    );

    // 4. Failed cannot downgrade to Incomplete, bare Failed cannot wipe a score,
    //    and bare Failed can still upgrade to bare Completed.
    let mut r4 = LtiReporter::new();
    r4.record(&[score(40, CompletionStatus::Failed)]);
    assert_eq!(
        r4.take_pending(),
        Some(ScoreReport {
            percent: Some(40),
            status: "failed",
        })
    );
    r4.mark_sent();
    r4.record(&[completion(CompletionStatus::Incomplete)]);
    assert_eq!(r4.take_pending(), None);
    r4.record(&[completion(CompletionStatus::Failed)]);
    assert_eq!(r4.take_pending(), None);

    let mut r5 = LtiReporter::new();
    r5.record(&[completion(CompletionStatus::Failed)]);
    assert_eq!(
        r5.take_pending(),
        Some(ScoreReport {
            percent: None,
            status: "failed",
        })
    );
    r5.mark_sent();
    r5.record(&[completion(CompletionStatus::Completed)]);
    assert_eq!(
        r5.take_pending(),
        Some(ScoreReport {
            percent: None,
            status: "completed",
        })
    );

    // 5. Same-batch duplicate Passed scores keep the higher percentage.
    let mut r6 = LtiReporter::new();
    r6.record(&[
        score(90, CompletionStatus::Passed),
        score(70, CompletionStatus::Passed),
    ]);
    assert_eq!(
        r6.take_pending(),
        Some(ScoreReport {
            percent: Some(90),
            status: "passed",
        })
    );
}

#[test]
fn m52_b08_keepalive_returns_in_flight_report_and_prefers_newer_pending() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(60, CompletionStatus::Failed)]);
    let a = reporter.take_pending().expect("report A");
    assert_eq!(a.percent, Some(60));
    assert_eq!(reporter.take_pending(), None);
    assert_eq!(reporter.report_for_keepalive(), Some(a));

    reporter.record(&[score(85, CompletionStatus::Passed)]);
    let expected_b = ScoreReport {
        percent: Some(85),
        status: "passed",
    };
    assert_eq!(reporter.report_for_keepalive(), Some(expected_b));

    // Confirm A, then take and confirm B.
    reporter.mark_sent();
    let b = reporter.take_pending().expect("report B");
    assert_eq!(b, expected_b);
    assert_eq!(reporter.report_for_keepalive(), Some(b));
    reporter.mark_sent();
    assert_eq!(reporter.report_for_keepalive(), None);
}

#[test]
fn m52_b08_superseded_failed_retry_resets_retried_for_newer_report() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[score(50, CompletionStatus::Failed)]);
    let a = reporter.take_pending().expect("report A");
    assert_eq!(a.percent, Some(50));

    // First failure re-queues A with retried = true.
    reporter.mark_failed();
    assert!(!reporter.lost());
    assert_eq!(reporter.take_pending(), Some(a));

    // While A's retry is in flight, a newer report B arrives.
    reporter.record(&[score(90, CompletionStatus::Passed)]);
    // A's retry fails and is dropped because B is pending; retried must reset.
    reporter.mark_failed();
    assert!(!reporter.lost());

    let b = reporter.take_pending().expect("report B");
    assert_eq!(
        b,
        ScoreReport {
            percent: Some(90),
            status: "passed",
        }
    );

    // B's first failure should re-queue B rather than marking lost.
    reporter.mark_failed();
    assert!(!reporter.lost());
    assert_eq!(reporter.take_pending(), Some(b));
}

#[test]
fn m112_s2_lti_reporter_updates_held_score_and_upgrades_on_release() {
    use coursecraft_course::Course;
    use coursecraft_logic::{Input, Player};

    let course = Course::from_json(
        r#"{
            "schema_version": 1,
            "id": "lti-all",
            "title": "LTI ALL",
            "slide_size": { "w": 1280, "h": 720 },
            "quiz": { "passing_percent": 80 },
            "tracking": {
                "mode": "all",
                "slides_viewed": { "mode": "all" },
                "quiz": {}
            },
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [
                    {
                        "id": "q1",
                        "title": "Q1",
                        "duration_ms": 5000,
                        "question": {
                            "kind": "multiple_choice",
                            "prompt": "Pick a",
                            "choices": [
                                { "id": "a", "text": "A", "correct": true },
                                { "id": "b", "text": "B" }
                            ],
                            "points": 10,
                            "attempts": 2
                        },
                        "objects": [{
                            "id": "sub",
                            "kind": { "type": "button", "label": "Submit" },
                            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
                        }],
                        "triggers": [{
                            "when": { "event": "click", "object": "sub" },
                            "action": { "action": "submit_question" }
                        }]
                    },
                    {
                        "id": "outro",
                        "title": "Outro",
                        "duration_ms": 5000,
                        "objects": [{
                            "id": "btn-res",
                            "kind": { "type": "button", "label": "Submit Results" },
                            "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
                        }],
                        "triggers": [{
                            "when": { "event": "click", "object": "btn-res" },
                            "action": { "action": "submit_results" }
                        }]
                    },
                    {
                        "id": "end",
                        "title": "End",
                        "duration_ms": 5000
                    }
                ]
            }]
        }"#,
    )
    .expect("course");

    let mut player = Player::new(&course).expect("player");
    let mut reporter = LtiReporter::new();
    reporter.record(&player.handle(&Input::Start));
    assert!(reporter.take_pending().is_none());

    // Fail first attempt on q1 and submit results on outro while end is unvisited -> held 0% incomplete.
    player.handle(&Input::SelectChoice { choice: "b".into() });
    player.handle(&Input::Click {
        object: "sub".into(),
    });
    player.handle(&Input::Next);
    let fx_hold1 = player.handle(&Input::Click {
        object: "btn-res".into(),
    });
    reporter.record(&fx_hold1);
    let r1 = reporter.take_pending().expect("0 incomplete");
    assert_eq!(r1.json_body(), r#"{"percent":0,"status":"incomplete"}"#);
    reporter.mark_sent();

    // Identical held score is deduplicated.
    reporter.record(&fx_hold1);
    assert!(reporter.take_pending().is_none());

    // Retry q1 correctly and submit results again while end is unvisited -> updated 100% incomplete.
    player.handle(&Input::Previous);
    player.handle(&Input::SelectChoice { choice: "a".into() });
    player.handle(&Input::Click {
        object: "sub".into(),
    });
    player.handle(&Input::Next);
    let fx_hold2 = player.handle(&Input::Click {
        object: "btn-res".into(),
    });
    reporter.record(&fx_hold2);
    let r2 = reporter.take_pending().expect("100 incomplete");
    assert_eq!(r2.json_body(), r#"{"percent":100,"status":"incomplete"}"#);
    reporter.mark_sent();

    // Visit end -> releases Passed(100%).
    let fx_rel = player.handle(&Input::Next);
    reporter.record(&fx_rel);
    let r3 = reporter.take_pending().expect("100 passed");
    assert_eq!(r3.json_body(), r#"{"percent":100,"status":"passed"}"#);
    reporter.mark_sent();
}

#[test]
fn m112_f1_3_lti_no_duplicate_or_lower_status() {
    let mut reporter = LtiReporter::new();
    reporter.record(&[completion(CompletionStatus::Completed)]);
    let first = reporter.take_pending().expect("completed");
    assert_eq!(
        first.json_body(),
        r#"{"percent":null,"status":"completed"}"#
    );
    reporter.mark_sent();

    // Duplicate Completed or lower Incomplete / Failed must not queue again.
    reporter.record(&[completion(CompletionStatus::Completed)]);
    assert!(reporter.take_pending().is_none());
    reporter.record(&[completion(CompletionStatus::Incomplete)]);
    assert!(reporter.take_pending().is_none());
    reporter.record(&[score(20, CompletionStatus::Failed)]);
    assert!(reporter.take_pending().is_none());
}
