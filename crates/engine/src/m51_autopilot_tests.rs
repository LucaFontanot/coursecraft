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
