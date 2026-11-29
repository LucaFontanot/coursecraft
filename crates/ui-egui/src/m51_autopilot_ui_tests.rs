//! Headless UI tests for the Publish dialog "Test course" (Course Autopilot) flow.

use std::time::{Duration, Instant};

use crate::test_harness::TestHarness;
use coursecraft_course::Course;

fn hello_course() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    Course::from_json(json).expect("valid hello-course")
}

fn stuck_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-s8-stuck",
        "title": "Stuck Course",
        "slide_size": { "w": 1280, "h": 720 },
        "player": { "show_nav": false },
        "scenes": [
            {
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {
                        "id": "s-stuck",
                        "title": "Dead End Slide",
                        "duration_ms": 5000,
                        "objects": [
                            {
                                "id": "txt-1",
                                "name": "Note",
                                "kind": { "type": "text", "text": "No triggers here" },
                                "frame": { "x": 100, "y": 100, "w": 400, "h": 60 }
                            }
                        ],
                        "triggers": []
                    },
                    {
                        "id": "s-res",
                        "title": "Results",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": [
                            {
                                "when": { "event": "timeline_starts" },
                                "action": { "action": "submit_results" }
                            }
                        ]
                    }
                ]
            }
        ],
        "quiz": { "passing_percent": 80 }
    }"##;
    Course::from_json(json).expect("valid stuck course")
}

fn manual_test_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-s8-manual",
        "title": "Manual Test Course",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [
            {
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {
                        "id": "s-1",
                        "title": "Slide 1",
                        "duration_ms": 5000,
                        "objects": [
                            {
                                "id": "btn-next",
                                "name": "Next",
                                "kind": { "type": "button", "label": "Next" },
                                "frame": { "x": 100, "y": 100, "w": 200, "h": 60 }
                            }
                        ],
                        "triggers": [
                            {
                                "when": { "event": "click", "object": "btn-next" },
                                "action": { "action": "run_javascript", "code": "console.log('hi')" }
                            },
                            {
                                "when": { "event": "click", "object": "btn-next" },
                                "action": { "action": "jump_to_slide", "target": { "id": "s-2" } }
                            }
                        ]
                    },
                    {
                        "id": "s-2",
                        "title": "End",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    }
                ]
            }
        ]
    }"##;
    Course::from_json(json).expect("valid manual test course")
}

fn invalid_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-s8-invalid",
        "title": "Invalid Course",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [
            {
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {
                        "id": "s-1",
                        "title": "Broken",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": [
                            {
                                "when": { "event": "timeline_starts" },
                                "action": { "action": "jump_to_slide", "target": { "id": "missing-slide" } }
                            }
                        ]
                    }
                ]
            }
        ]
    }"##;
    Course::from_json(json).expect("parses with validation error")
}

fn wait_for_autopilot(h: &mut TestHarness) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while h.editor.ui.publish.autopilot_running && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
        h.idle_frame();
    }
    assert!(
        !h.editor.ui.publish.autopilot_running,
        "Course Autopilot did not finish within 5 seconds"
    );
    h.idle_frame();
}

#[test]
fn m51_s8_test_course_button_runs_and_shows_pass_fail_resume() {
    let mut h = TestHarness::new_with_size(hello_course(), (1280.0, 1400.0));
    h.editor.open_publish_dialog();
    h.idle_frame();

    let btn = h
        .find_text("Test course")
        .expect("Test course button should be visible");
    h.click_at(btn);
    wait_for_autopilot(&mut h);

    assert!(
        h.find_text_containing("Pass works").is_some(),
        "expected 'Pass works' in Publish dialog"
    );
    assert!(
        h.find_text_containing("Fail works").is_some(),
        "expected 'Fail works' in Publish dialog"
    );
    assert!(
        h.find_text_containing("Resume").is_some(),
        "expected 'Resume' in Publish dialog"
    );
}

#[test]
fn m51_s8_stuck_course_shows_stuck_slide_link_and_navigates() {
    let mut h = TestHarness::new_with_size(stuck_course(), (1280.0, 1400.0));
    h.editor.selection.slide = "s-res".to_owned();
    h.editor.open_publish_dialog();
    h.idle_frame();

    let btn = h
        .find_text("Test course")
        .expect("Test course button should be visible");
    h.click_at(btn);
    wait_for_autopilot(&mut h);

    let stuck_btn = h
        .find_text_containing("Go to slide \"Dead End Slide\"")
        .expect("stuck slide navigation button should be painted");
    h.click_at(stuck_btn);
    h.idle_frame();

    assert_eq!(
        h.editor.selection.slide, "s-stuck",
        "clicking stuck slide link should navigate editor selection to s-stuck"
    );
}

#[test]
fn m51_s8_manual_test_items_shown_without_failing() {
    let mut h = TestHarness::new_with_size(manual_test_course(), (1280.0, 1400.0));
    h.editor.open_publish_dialog();
    h.idle_frame();

    let btn = h
        .find_text("Test course")
        .expect("Test course button should be visible");
    h.click_at(btn);
    wait_for_autopilot(&mut h);

    assert!(
        h.find_text_containing("needs a manual test").is_some(),
        "expected 'needs a manual test' note in Publish dialog"
    );
    let report = h
        .editor
        .ui
        .publish
        .autopilot_report
        .as_ref()
        .expect("autopilot report present");
    assert!(
        report.passed,
        "manual test notes should not fail the report"
    );
}

#[test]
fn m51_s8_test_course_disabled_when_validation_errors_exist() {
    let mut h = TestHarness::new_with_size(invalid_course(), (1280.0, 1400.0));
    h.editor.open_publish_dialog();
    h.idle_frame();

    assert!(
        h.editor.ui.validation_errors > 0,
        "invalid course must have validation errors"
    );
    let btn = h
        .find_text_last("Test course")
        .expect("Test course button should be painted even when disabled");
    let tip = h
        .probe_tooltip(btn)
        .expect("disabled Test course button should have hover reason");
    assert!(
        tip.contains("Fix validation problems before testing"),
        "unexpected disabled tooltip: {tip}"
    );
    h.click_at(btn);
    h.idle_frame();

    assert!(
        !h.editor.ui.publish.autopilot_running && h.editor.ui.publish.autopilot_report.is_none(),
        "clicking disabled Test course button must not start Autopilot"
    );
}
