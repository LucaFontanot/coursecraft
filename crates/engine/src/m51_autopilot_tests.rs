use coursecraft_course::Course;
use serde_json::json;

use crate::Session;
use crate::autopilot::{
    AutopilotOptions, AutopilotRunner, DEFAULT_BANK_SEEDS, LearnerOutcome, MAX_BANK_SEEDS,
    prove_course,
};
use crate::pretend_lms::LmsTestStandard;

fn hello_course() -> Course {
    let raw = include_str!("../../../examples/hello-course/course.json");
    serde_json::from_str(raw).expect("parse hello-course")
}

#[test]
fn m51_s7_sample_course_passes_all_three_learners() {
    let course = hello_course();
    let report = prove_course(&course, AutopilotOptions::default()).expect("prove hello-course");
    assert!(
        report.passed,
        "expected pass: {} | stuck: {:?}",
        report.plain_summary(),
        report.stuck_slides
    );
    assert_eq!(report.pass_outcome, LearnerOutcome::Passed);
    assert_eq!(report.fail_outcome, LearnerOutcome::Passed);
    assert_eq!(report.resume_outcome, LearnerOutcome::Passed);
    assert!(report.lms_violations.is_empty());
    assert!(report.stuck_slides.is_empty());
    assert!(report.resume_slide_number.is_some());
    assert!(report.resume_slide_title.is_some());
    assert!(!report.suspend_overflow);
}

#[test]
fn m51_s7_unreachable_results_slide_reports_stuck_with_slide() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "stuck-course",
        "title": "Stuck Course",
        "slide_size": { "w": 1280, "h": 720 },
        "player": { "show_nav": false },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "s1",
                    "title": "Dead End Slide",
                    "objects": [{
                        "id": "btn-blocked",
                        "kind": { "type": "button", "label": "Next" },
                        "frame": { "x": 80, "y": 80, "w": 160, "h": 48 },
                        "states": [{ "name": "disabled", "fill": "#B0B0B0" }],
                        "initial_state": "disabled"
                    }],
                    "triggers": [{
                        "action": { "action": "jump_to_slide", "target": "next" },
                        "when": { "event": "click", "object": "btn-blocked" }
                    }]
                },
                {
                    "id": "s2",
                    "title": "Results"
                }
            ]
        }]
    }))
    .expect("parse stuck course");

    let report = prove_course(&course, AutopilotOptions::default()).expect("prove stuck course");
    assert!(!report.passed);
    assert!(
        report
            .stuck_slides
            .iter()
            .any(|s| s.slide_id == "s1" && s.slide_title == "Dead End Slide"),
        "expected s1 in stuck_slides: {:?}",
        report.stuck_slides
    );
}

#[test]
fn m51_s7_resume_overflow_is_reported() {
    let big_a = "a".repeat(2_600);
    let big_b = "b".repeat(2_600);
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "overflow-course",
        "title": "Overflow Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "payload1", "value": "x" },
            { "name": "payload2", "value": "y" }
        ],
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "s1",
                    "title": "Intro",
                    "triggers": [{
                        "action": { "action": "set_variable", "variable": "payload1", "op": "assign", "value": big_a },
                        "when": { "event": "timeline_starts" }
                    }]
                },
                {
                    "id": "s2",
                    "title": "End",
                    "triggers": [{
                        "action": { "action": "set_variable", "variable": "payload2", "op": "assign", "value": big_b },
                        "when": { "event": "timeline_starts" }
                    }]
                }
            ]
        }]
    }))
    .expect("parse overflow course");

    let report = prove_course(
        &course,
        AutopilotOptions {
            standard: LmsTestStandard::Scorm12,
            ..AutopilotOptions::default()
        },
    )
    .expect("prove overflow course");

    assert!(report.suspend_overflow, "expected suspend_overflow");
    assert!(!report.passed, "overflow must fail report");
    assert!(report.peak_suspend_bytes > report.suspend_limit);
}

#[test]
fn m51_s7_freeform_and_js_marked_manual_test_not_failure() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "manual-course",
        "title": "Manual Test Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "done", "value": true }
        ],
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "s1",
                    "title": "Freeform Slide",
                    "question": {
                        "kind": "freeform",
                        "prompt": "Click the right shape",
                        "choices": [],
                        "correct_when": { "compare": { "variable": "done", "op": "eq", "value": true } }
                    },
                    "triggers": [{
                        "action": { "action": "run_javascript", "code": "console.log('hi');" },
                        "when": { "event": "timeline_starts" }
                    }]
                },
                {
                    "id": "s2",
                    "title": "Done"
                }
            ]
        }]
    }))
    .expect("parse manual course");

    let report = prove_course(&course, AutopilotOptions::default()).expect("prove manual course");
    assert!(
        report.passed,
        "manual tests should not fail autopilot: {}",
        report.plain_summary()
    );
    assert!(
        report
            .manual_tests
            .iter()
            .any(|n| n.reason.contains("Freeform"))
    );
    assert!(
        report
            .manual_tests
            .iter()
            .any(|n| n.reason.contains("JavaScript"))
    );
}

#[test]
fn m51_s7_question_bank_runs_multiple_seeds_with_cap() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "bank-course",
        "title": "Bank Course",
        "slide_size": { "w": 1280, "h": 720 },
        "banks": [{
            "id": "bank1",
            "title": "Bank 1",
            "slides": [
                {
                    "id": "bq1",
                    "title": "Bank Q1",
                    "question": {
                        "kind": "multiple_choice",
                        "prompt": "Pick A",
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B" }
                        ]
                    }
                },
                {
                    "id": "bq2",
                    "title": "Bank Q2",
                    "question": {
                        "kind": "multiple_choice",
                        "prompt": "Pick A",
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B" }
                        ]
                    }
                }
            ]
        }],
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "draw1",
                    "title": "Draw",
                    "draw": { "bank": "bank1", "count": 1 }
                },
                {
                    "id": "res",
                    "title": "Results"
                }
            ]
        }]
    }))
    .expect("parse bank course");

    let default_report =
        prove_course(&course, AutopilotOptions::default()).expect("prove bank default");
    assert!(default_report.passed);
    assert_eq!(default_report.bank_seeds_run, DEFAULT_BANK_SEEDS);
    assert_eq!(default_report.bank_seeds_passed, DEFAULT_BANK_SEEDS);

    let capped_report = prove_course(
        &course,
        AutopilotOptions {
            seeds: 999,
            ..AutopilotOptions::default()
        },
    )
    .expect("prove bank capped");
    assert!(capped_report.passed);
    assert_eq!(capped_report.bank_seeds_run, MAX_BANK_SEEDS);
    assert_eq!(capped_report.bank_seeds_passed, MAX_BANK_SEEDS);
}

#[test]
fn m51_s7_chunked_runner_matches_blocking_prove() {
    let course = hello_course();
    let blocking = prove_course(&course, AutopilotOptions::default()).expect("blocking prove");

    let mut runner = AutopilotRunner::new(course, AutopilotOptions::default()).expect("runner new");
    while !runner.step_chunk(5) {}
    let chunked = runner.into_report();

    assert_eq!(chunked, blocking);
}

#[test]
fn m51_s7_blank_session_course_is_provable() {
    let course = Session::blank("Blank").course;
    let report = prove_course(&course, AutopilotOptions::default()).expect("prove blank");
    assert!(report.passed, "blank report: {report:?}");
}

#[test]
fn m51_s7_delayed_submit_back_button_retry_and_exit_work_cleanly() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "review-regressions",
        "title": "Review Regressions",
        "slide_size": { "w": 1280, "h": 720 },
        "quiz": { "passing_percent": 80 },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "s1",
                    "title": "Intro",
                    "duration_ms": 2000,
                    "objects": [
                        { "id": "btn-go", "kind": { "type": "button", "label": "Start" }, "frame": { "x": 80, "y": 80, "w": 160, "h": 48 } }
                    ],
                    "triggers": [
                        { "action": { "action": "jump_to_slide", "target": "next" }, "when": { "event": "click", "object": "btn-go" } }
                    ]
                },
                {
                    "id": "s2",
                    "title": "Content With Back Button",
                    "duration_ms": 2000,
                    "objects": [
                        { "id": "btn-back", "kind": { "type": "button", "label": "Back" }, "frame": { "x": 80, "y": 600, "w": 160, "h": 48 } },
                        { "id": "btn-next", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 1000, "y": 600, "w": 160, "h": 48 } }
                    ],
                    "triggers": [
                        { "action": { "action": "jump_to_slide", "target": "previous" }, "when": { "event": "click", "object": "btn-back" } },
                        { "action": { "action": "jump_to_slide", "target": "next" }, "when": { "event": "click", "object": "btn-next" } }
                    ]
                },
                {
                    "id": "s3",
                    "title": "Delayed Submit Quiz",
                    "duration_ms": 2000,
                    "question": {
                        "kind": "multiple_response",
                        "prompt": "Pick both",
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B", "correct": true },
                            { "id": "c", "text": "C" }
                        ],
                        "points": 10,
                        "attempts": 2,
                        "correct_layer": "ok",
                        "incorrect_layer": "no"
                    },
                    "objects": [
                        {
                            "id": "btn-submit",
                            "kind": { "type": "button", "label": "Submit" },
                            "frame": { "x": 80, "y": 600, "w": 160, "h": 48 },
                            "timing": { "start_ms": 800 }
                        }
                    ],
                    "layers": [
                        {
                            "id": "ok",
                            "name": "Correct",
                            "objects": [{ "id": "ok-next", "kind": { "type": "button", "label": "Next" }, "frame": { "x": 80, "y": 400, "w": 160, "h": 48 } }],
                            "triggers": [{ "action": { "action": "jump_to_slide", "target": "next" }, "when": { "event": "click", "object": "ok-next" } }]
                        },
                        {
                            "id": "no",
                            "name": "Incorrect",
                            "objects": [{ "id": "no-hide", "kind": { "type": "button", "label": "Try again" }, "frame": { "x": 80, "y": 400, "w": 160, "h": 48 } }],
                            "triggers": [{ "action": { "action": "hide_layer" }, "when": { "event": "click", "object": "no-hide" } }]
                        }
                    ],
                    "triggers": [
                        { "action": { "action": "submit_question" }, "when": { "event": "click", "object": "btn-submit" } }
                    ]
                },
                {
                    "id": "s4",
                    "title": "Results",
                    "duration_ms": 2000,
                    "objects": [
                        { "id": "btn-retry", "kind": { "type": "button", "label": "Retry" }, "frame": { "x": 80, "y": 400, "w": 160, "h": 48 }, "timing": { "start_ms": 500 } },
                        { "id": "btn-exit", "kind": { "type": "button", "label": "Exit" }, "frame": { "x": 280, "y": 400, "w": 160, "h": 48 } }
                    ],
                    "triggers": [
                        { "action": { "action": "submit_results" }, "when": { "event": "timeline_starts" } },
                        { "action": { "action": "retry_quiz" }, "when": { "event": "click", "object": "btn-retry" } },
                        { "action": { "action": "exit_course" }, "when": { "event": "click", "object": "btn-exit" } }
                    ]
                }
            ]
        }]
    }))
    .expect("parse regression course");

    let report = prove_course(&course, AutopilotOptions::default()).expect("prove regression");
    assert!(
        report.passed,
        "expected pass: {} | violations: {:?} | stuck: {:?}",
        report.plain_summary(),
        report.lms_violations,
        report.stuck_slides
    );
    assert_eq!(report.pass_outcome, LearnerOutcome::Passed);
    assert_eq!(report.fail_outcome, LearnerOutcome::Passed);
    assert!(
        report.fail_retried,
        "expected fail learner to exercise RetryQuiz"
    );
    assert!(report.lms_violations.is_empty());
}

#[test]
fn m51_s7_run_javascript_manual_note_is_not_duplicated() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "js-dedup",
        "title": "JS Dedup",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [{
                "id": "s1",
                "title": "Intro",
                "triggers": [{
                    "action": { "action": "run_javascript", "code": "void 0;" },
                    "when": { "event": "timeline_starts" }
                }]
            }]
        }]
    }))
    .expect("parse js-dedup");

    let report = prove_course(&course, AutopilotOptions::default()).expect("prove js-dedup");
    assert!(report.passed);
    assert_eq!(
        report.manual_tests.len(),
        1,
        "expected single deduplicated JS manual note, got {:?}",
        report.manual_tests
    );
    assert_eq!(report.manual_tests[0].slide_id.as_deref(), Some("s1"));
}

#[test]
fn m54_i09_autopilot_reports_bank_slide_title_and_manual_notes() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "bank-title-notes",
        "title": "Bank Title & Manual Notes",
        "slide_size": { "w": 1280, "h": 720 },
        "player": { "show_nav": false },
        "variables": [{ "name": "done", "value": false }],
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [
                {
                    "id": "draw1",
                    "title": "Draw",
                    "draw": { "bank": "bank1", "count": 1 }
                },
                {
                    "id": "res",
                    "title": "Results"
                }
            ]
        }],
        "banks": [
            {
                "id": "bank1",
                "title": "Bank 1",
                "slides": [{
                    "id": "bq1",
                    "title": "Bank Q1",
                    "question": {
                        "kind": "multiple_choice",
                        "prompt": "Pick A",
                        "choices": [
                            { "id": "a", "text": "A", "correct": true },
                            { "id": "b", "text": "B" }
                        ]
                    },
                    "objects": [{
                        "id": "btn-blocked",
                        "kind": { "type": "button", "label": "Next" },
                        "frame": { "x": 80, "y": 80, "w": 160, "h": 48 },
                        "states": [{ "name": "disabled", "fill": "#B0B0B0" }],
                        "initial_state": "disabled"
                    }],
                    "triggers": [
                        {
                            "action": { "action": "run_javascript", "code": "void 0;" },
                            "when": { "event": "click", "object": "btn-blocked" }
                        },
                        {
                            "action": { "action": "jump_to_slide", "target": "next" },
                            "when": { "event": "click", "object": "btn-blocked" }
                        }
                    ]
                }]
            },
            {
                "id": "bank2",
                "title": "Undrawn Bank",
                "slides": [{
                    "id": "bq2",
                    "title": "Bank Freeform",
                    "question": {
                        "kind": "freeform",
                        "prompt": "Custom interaction",
                        "choices": [],
                        "correct_when": { "compare": { "variable": "done", "op": "eq", "value": true } }
                    }
                }]
            }
        ]
    }))
    .expect("parse bank-title-notes");

    // Cap steps at 1 so `step_active_learner` hits the step-cap path (`current_slide_id_title`)
    // while sitting on drawn bank slide `bq1` (instead of `Decision::Stuck`).
    let opts = AutopilotOptions {
        max_steps_per_learner: 1,
        ..AutopilotOptions::default()
    };
    let report = prove_course(&course, opts).expect("prove bank-title-notes");
    assert!(!report.passed);
    assert!(
        report.stuck_slides.iter().any(|s| s.slide_id == "bq1"
            && s.slide_title == "Bank Q1"
            && s.reason.contains("step cap")),
        "expected bq1 step-cap stuck slide with title 'Bank Q1': {:?}",
        report.stuck_slides
    );
    // Neither trigger on bq1 (disabled button) nor undrawn bank2 runs at runtime, so both notes
    // must come from `scan_course_manual_tests` scanning `course.banks`.
    assert!(
        report
            .manual_tests
            .iter()
            .any(|n| n.slide_id.as_deref() == Some("bq1")
                && n.slide_title.as_deref() == Some("Bank Q1")
                && n.reason.contains("Run JavaScript")),
        "expected bq1 RunJavaScript manual note with title 'Bank Q1': {:?}",
        report.manual_tests
    );
    assert!(
        report
            .manual_tests
            .iter()
            .any(|n| n.slide_id.as_deref() == Some("bq2")
                && n.slide_title.as_deref() == Some("Bank Freeform")
                && n.reason.contains("Freeform")),
        "expected bq2 Freeform manual note with title 'Bank Freeform': {:?}",
        report.manual_tests
    );
}
