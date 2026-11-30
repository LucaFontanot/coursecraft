//! Headless UI tests for the Preview "LMS" test panel (`F6`).

use crate::test_harness::TestHarness;
use coursecraft_course::{Course, Value};
use coursecraft_engine::pretend_lms::LmsTestStandard;
use coursecraft_logic::{Input, Player};
use egui::{Key, Modifiers};

fn hello_course() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    Course::from_json(json).expect("valid hello-course")
}

fn hello_pass_inputs() -> Vec<Input> {
    vec![
        Input::Tick { ms: 1000 },
        Input::Click {
            object: "btn-start".to_owned(),
        },
        Input::Click {
            object: "tab1".to_owned(),
        },
        Input::Click {
            object: "tab2".to_owned(),
        },
        Input::Click {
            object: "tab3".to_owned(),
        },
        Input::Click {
            object: "btn-next".to_owned(),
        },
        Input::SelectChoice {
            choice: "b".to_owned(),
        },
        Input::Click {
            object: "btn-submit".to_owned(),
        },
        Input::Click {
            object: "btn-continue-ok".to_owned(),
        },
    ]
}

fn resume_test_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-lms-resume-test",
        "title": "LMS Resume Test",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "Score", "value": 0 }
        ],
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
                                "id": "btn-go",
                                "name": "Next",
                                "kind": { "type": "button", "label": "Next" },
                                "frame": { "x": 100, "y": 100, "w": 200, "h": 60 }
                            }
                        ],
                        "triggers": [
                            {
                                "when": { "event": "click", "object": "btn-go" },
                                "action": { "action": "set_variable", "variable": "Score", "value": 42 }
                            },
                            {
                                "when": { "event": "click", "object": "btn-go" },
                                "action": { "action": "jump_to_slide", "target": { "id": "s-2" } }
                            }
                        ]
                    },
                    {
                        "id": "s-2",
                        "title": "Slide 2",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    }
                ]
            }
        ]
    }"##;
    Course::from_json(json).expect("valid resume course")
}

fn oversized_suspend_course() -> Course {
    let long_text = "x".repeat(5000);
    let json = format!(
        r##"{{
        "schema_version": 1,
        "id": "m51-lms-overflow-test",
        "title": "LMS Overflow Test",
        "slide_size": {{ "w": 1280, "h": 720 }},
        "variables": [
            {{ "name": "BigPayload", "value": "" }}
        ],
        "scenes": [
            {{
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {{
                        "id": "s-1",
                        "title": "Slide 1",
                        "duration_ms": 5000,
                        "objects": [
                            {{
                                "id": "btn-big",
                                "name": "Fill",
                                "kind": {{ "type": "button", "label": "Fill" }},
                                "frame": {{ "x": 100, "y": 100, "w": 200, "h": 60 }}
                            }}
                        ],
                        "triggers": [
                            {{
                                "when": {{ "event": "click", "object": "btn-big" }},
                                "action": {{ "action": "set_variable", "variable": "BigPayload", "value": "{long_text}" }}
                            }}
                        ]
                    }}
                ]
            }}
        ]
    }}"##
    );
    Course::from_json(&json).expect("valid overflow course")
}

fn open_preview(harness: &mut TestHarness) {
    harness.editor.open_preview_at(None);
    for _ in 0..3 {
        harness.idle_frame();
    }
}

fn painted_texts(harness: &mut TestHarness) -> Vec<String> {
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<String>) {
        match shape {
            egui::epaint::Shape::Text(t) => out.push(t.galley.text().to_owned()),
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            _ => {}
        }
    }
    let shapes = harness.frame_shapes(Vec::new());
    let mut out = Vec::new();
    for cs in &shapes {
        walk(&cs.shape, &mut out);
    }
    out
}

#[test]
fn m51_s6_lms_panel_closed_by_default_and_creates_no_bridge() {
    let mut harness = TestHarness::new_with_size(hello_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert!(!preview.show_lms);
    assert!(!preview.has_lms_bridge());
    assert!(harness.find_text("Close and reopen").is_none());
}

#[test]
fn m51_s6_closed_lms_panel_leaves_preview_unchanged() {
    let course = hello_course();
    let inputs = hello_pass_inputs();

    let mut baseline = Player::new(&course).expect("baseline player");
    let _ = baseline.handle(&Input::Start);
    let mut baseline_effects = Vec::new();
    for input in &inputs {
        baseline_effects.extend(baseline.handle(input));
    }

    let mut harness = TestHarness::new_with_size(course, (1280.0, 800.0));
    open_preview(&mut harness);

    let mut preview_effects = Vec::new();
    for input in &inputs {
        let preview = harness.editor.preview.as_mut().expect("preview open");
        preview_effects.extend(preview.handle(input, None));
        assert!(!preview.show_lms);
        assert!(!preview.has_lms_bridge());
    }
    harness.idle_frame();

    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert!(!preview.has_lms_bridge());
    assert_eq!(preview_effects, baseline_effects);
}

#[test]
fn m51_s6_passing_quiz_shows_passed_and_score() {
    let mut harness = TestHarness::new_with_size(hello_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();
    assert!(
        harness
            .editor
            .preview
            .as_ref()
            .expect("preview")
            .has_lms_bridge()
    );

    for input in &hello_pass_inputs() {
        let preview = harness.editor.preview.as_mut().expect("preview open");
        let _ = preview.handle(input, None);
    }
    for _ in 0..2 {
        harness.idle_frame();
    }

    assert!(harness.find_text("passed").is_some());
    assert!(harness.find_text("100%").is_some());
}

#[test]
fn m51_s6_close_and_reopen_resumes_same_slide_and_restores_variables() {
    let course = resume_test_course();
    let mut harness = TestHarness::new_with_size(course.clone(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();

    {
        let preview = harness.editor.preview.as_mut().expect("preview open");
        let _ = preview.handle(
            &Input::Click {
                object: "btn-go".to_owned(),
            },
            None,
        );
    }
    harness.idle_frame();

    let btn_pos = harness
        .find_text("Close and reopen")
        .expect("Close and reopen button");
    harness.click_at(btn_pos);
    harness.idle_frame();

    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert!(
        preview.lms_last_resume.as_ref().is_some_and(|r| r.ok),
        "expected ok resume check, got {:?}",
        preview.lms_last_resume
    );

    let state = preview.state.as_ref().expect("resumed state").clone();
    let player = Player::resume(&course, state).expect("resumed player");
    assert_eq!(player.current_slide().map(|s| s.id.as_str()), Some("s-2"));
    assert_eq!(player.variable("Score"), Some(&Value::Number(42.0)));
}

#[test]
fn m51_s6_oversized_resume_payload_shows_warning() {
    let mut harness = TestHarness::new_with_size(oversized_suspend_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();

    {
        let preview = harness.editor.preview.as_mut().expect("preview open");
        let _ = preview.handle(
            &Input::Click {
                object: "btn-big".to_owned(),
            },
            None,
        );
    }
    harness.idle_frame();

    assert!(
        harness
            .find_text("Resume data exceeds the limit and will not save cleanly.")
            .is_some()
    );
    let texts = painted_texts(&mut harness);
    let has_oversized_caption = texts.iter().any(|t| {
        t.contains("of 4,096 chars (SCORM 1.2 limit)")
            && t.split_whitespace()
                .next()
                .and_then(|n| n.replace(',', "").parse::<usize>().ok())
                .is_some_and(|len| len > 4096)
    });
    assert!(
        has_oversized_caption,
        "expected oversized count in resume-data caption, got {texts:?}"
    );
}

#[test]
fn m51_s6_each_format_shows_its_own_status_words() {
    let mut harness = TestHarness::new_with_size(hello_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();

    let cases = [
        (LmsTestStandard::Scorm12, "SCORM 1.2", "not decided"),
        (LmsTestStandard::Scorm2004, "SCORM 2004", "unknown"),
        (LmsTestStandard::Cmi5, "cmi5", "in progress"),
        (LmsTestStandard::Xapi, "xAPI", "not reported"),
    ];

    for (std_kind, label, expected_status) in cases {
        {
            let preview = harness.editor.preview.as_mut().expect("preview open");
            preview.lms_standard = std_kind;
            preview.restart();
        }
        harness.idle_frame();
        assert!(
            harness.find_text(label).is_some(),
            "missing format label {label}"
        );
        assert!(
            harness.find_text(expected_status).is_some(),
            "missing status word {expected_status} for {label}"
        );
    }
}

#[test]
fn m51_s6_close_and_reopen_after_exit_clears_ended_state() {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-lms-exit-resume-test",
        "title": "LMS Exit Resume Test",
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
                                "id": "btn-go",
                                "name": "Go",
                                "kind": { "type": "button", "label": "Go" },
                                "frame": { "x": 100, "y": 100, "w": 200, "h": 60 }
                            }
                        ],
                        "triggers": [
                            {
                                "when": { "event": "click", "object": "btn-go" },
                                "action": { "action": "jump_to_slide", "target": { "id": "s-2" } }
                            }
                        ]
                    },
                    {
                        "id": "s-2",
                        "title": "Slide 2",
                        "duration_ms": 5000,
                        "objects": [
                            {
                                "id": "btn-exit",
                                "name": "Exit",
                                "kind": { "type": "button", "label": "Exit" },
                                "frame": { "x": 100, "y": 100, "w": 200, "h": 60 }
                            }
                        ],
                        "triggers": [
                            {
                                "when": { "event": "click", "object": "btn-exit" },
                                "action": { "action": "exit_course" }
                            }
                        ]
                    }
                ]
            }
        ]
    }"##;
    let course = Course::from_json(json).expect("valid exit resume course");
    let mut harness = TestHarness::new_with_size(course, (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();

    {
        let preview = harness.editor.preview.as_mut().expect("preview open");
        let _ = preview.handle(
            &Input::Click {
                object: "btn-go".to_owned(),
            },
            None,
        );
        let _ = preview.handle(
            &Input::Click {
                object: "btn-exit".to_owned(),
            },
            None,
        );
        assert!(preview.ended);
    }
    harness.idle_frame();

    let btn_pos = harness
        .find_text("Close and reopen")
        .expect("Close and reopen button");
    harness.click_at(btn_pos);
    harness.idle_frame();

    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert!(
        !preview.ended,
        "Close and reopen must clear ended state for the reopened session"
    );
    assert!(
        preview.lms_last_resume.as_ref().is_some_and(|r| r.ok),
        "expected ok resume check, got {:?}",
        preview.lms_last_resume
    );
}

#[test]
fn m51_s6_restart_forwards_start_effects_and_f6_off_drops_bridge() {
    let json = r##"{
        "schema_version": 1,
        "id": "m51-lms-start-effects-test",
        "title": "LMS Start Effects Test",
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
                        "objects": [],
                        "triggers": [
                            {
                                "when": { "event": "timeline_starts" },
                                "action": { "action": "complete_course", "status": "completed" }
                            }
                        ]
                    }
                ]
            }
        ]
    }"##;
    let course = Course::from_json(json).expect("valid start-effects course");
    let mut harness = TestHarness::new_with_size(course, (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();
    {
        let preview = harness.editor.preview.as_mut().expect("preview open");
        preview.restart();
    }
    harness.idle_frame();

    assert!(
        harness.find_text("completed").is_some(),
        "expected restart start-effects completion in LMS panel"
    );

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();
    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert!(!preview.show_lms);
    assert!(!preview.has_lms_bridge());
}

#[test]
fn m51_s6_format_picker_combobox_switches_standard() {
    let mut harness = TestHarness::new_with_size(hello_course(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();

    let combo_pos = harness
        .find_text("SCORM 1.2")
        .expect("SCORM 1.2 format picker");
    harness.click_at(combo_pos);
    harness.idle_frame();

    let opt_pos = harness
        .find_text("SCORM 2004")
        .expect("SCORM 2004 dropdown option");
    harness.click_at(opt_pos);
    harness.idle_frame();

    let preview = harness.editor.preview.as_ref().expect("preview open");
    assert_eq!(preview.lms_standard, LmsTestStandard::Scorm2004);
    assert!(harness.find_text("unknown").is_some());
}

#[test]
fn m54_i12_preview_close_and_reopen_dispatches_start_and_fires_entry_effects() {
    let json = r##"{
        "schema_version": 1,
        "id": "m54-i12-preview-reopen-start",
        "title": "Reopen Start Effects",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "EntryCount", "value": 0 }
        ],
        "scenes": [
            {
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {
                        "id": "s-1",
                        "title": "Slide 1",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": [
                            {
                                "when": { "event": "timeline_starts" },
                                "action": { "action": "set_variable", "variable": "EntryCount", "op": "add", "value": 1 }
                            }
                        ]
                    }
                ]
            }
        ]
    }"##;
    let course = Course::from_json(json).expect("valid reopen-start course");
    let mut harness = TestHarness::new_with_size(course.clone(), (1280.0, 800.0));
    open_preview(&mut harness);

    harness.press(Key::F6, Modifiers::NONE);
    harness.idle_frame();

    let btn_pos = harness
        .find_text("Close and reopen")
        .expect("Close and reopen button");
    harness.click_at(btn_pos);
    harness.idle_frame();

    let preview = harness.editor.preview.as_ref().expect("preview open");
    let state = preview.state.as_ref().expect("resumed state").clone();
    assert!(
        state.started,
        "Preview close_and_reopen must dispatch Input::Start on the reopened player"
    );
    let player = Player::resume(&course, state).expect("resumed player");
    assert_eq!(
        player.variable("EntryCount"),
        Some(&Value::Number(2.0)),
        "expected timeline_starts trigger to fire again when reopened"
    );
}
