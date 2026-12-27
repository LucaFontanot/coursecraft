//! Strict SCORM 2004 bridge integration tests (`LmsBridge` -> `StrictScorm2004`).

use coursecraft_course::{CompletionStatus, Course, QuestionKind, Value, VariableDef};
use coursecraft_lms::LmsBridge;
use coursecraft_lms::strict_adapters::StrictScorm2004Adapter;
use coursecraft_logic::{Answer, Effect, Input, LearnerResponse, Player, PlayerState};
use coursecraft_scorm::Standard;
use coursecraft_strict_lms::{Scorm2004Config, Scorm2004Edition, StrictScorm2004};

fn hello_course() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    Course::from_json(json).expect("hello-course parses")
}

#[test]
fn a2_3_completion_and_success_independence() {
    let course = hello_course();
    let state = PlayerState::default();

    // Completion-only leaves success_status untouched ("unknown").
    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::Completion {
            status: CompletionStatus::Completed,
        }],
        100,
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        api.borrow_mut().get_value("cmi.completion_status"),
        "completed"
    );
    assert_eq!(api.borrow_mut().get_value("cmi.success_status"), "unknown");

    // Passed then Failed: Failed is ignored.
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[
            Effect::Score {
                raw: 90,
                max: 100,
                percent: 90,
                status: CompletionStatus::Passed,
            },
            Effect::Score {
                raw: 20,
                max: 100,
                percent: 20,
                status: CompletionStatus::Failed,
            },
        ],
        200,
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(api.borrow_mut().get_value("cmi.success_status"), "passed");
    assert_eq!(api.borrow_mut().get_value("cmi.score.raw"), "90");
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
}

#[test]
fn a2_5_iso_session_time_through_bridge() {
    let course = hello_course();
    for ms in [0, 3_661_050, u64::MAX] {
        let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
        let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
        let _ = bridge.start(&mut api, &course);
        let w = bridge.finish_session(&mut api, ms);
        assert!(w.is_empty(), "ms={ms} w={w:?}");
        assert!(
            api.borrow().violations().is_empty(),
            "ms={ms} violations={:?}",
            api.borrow().violations()
        );
    }
}

#[test]
fn a2_6_suspend_and_location_limits() {
    let mut course = hello_course();
    let var_def: VariableDef = serde_json::from_value(serde_json::json!({
        "name": "big",
        "value": ""
    }))
    .expect("var def");
    course.variables.push(var_def);
    let mut state = Player::new(&course).expect("player").state().clone();
    state
        .variables
        .insert("big".to_owned(), Value::Text("a".repeat(6_000)));

    // 4th Ed. accepts >4096 and <=64000.
    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::VariableChanged {
            variable: "big".to_owned(),
            value: Value::Text("a".repeat(6_000)),
        }],
        100,
    );
    assert!(w.is_empty(), "{w:?}");
    assert!(api.borrow_mut().get_value("cmi.suspend_data").len() > 4096);

    // 1000-char location succeeds; 1001-char is skipped with warning.
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::SlideEntered {
            slide: "s".repeat(1000),
        }],
        200,
    );
    assert!(w.is_empty(), "{w:?}");
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::SlideEntered {
            slide: "s".repeat(1001),
        }],
        300,
    );
    assert_eq!(w.len(), 1);
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );

    // 3rd Ed. rejects >4000.
    let mut api3 =
        StrictScorm2004Adapter::from_strict(StrictScorm2004::with_config(Scorm2004Config {
            edition: Scorm2004Edition::Third,
            ..Scorm2004Config::default()
        }));
    let mut bridge3 = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge3.start(&mut api3, &course);
    let w3 = bridge3.after_input(
        &mut api3,
        &course,
        &state,
        &[Effect::VariableChanged {
            variable: "big".to_owned(),
            value: Value::Text("a".repeat(6_000)),
        }],
        100,
    );
    assert_eq!(w3.len(), 1);
    assert!(
        api3.borrow()
            .violations()
            .iter()
            .any(|v| v.error_code.as_deref() == Some("406"))
    );
}

#[test]
fn a2_7_a2_8_all_question_kinds_and_readback() {
    let mut course = hello_course();
    let kinds: &[(&str, serde_json::Value, LearnerResponse)] = &[
        (
            "q-tf",
            serde_json::json!({
                "kind": "true_false",
                "prompt": "TF?",
                "choices": [
                    {"id": "true", "text": "True", "correct": true},
                    {"id": "false", "text": "False", "correct": false}
                ],
                "points": 10
            }),
            LearnerResponse::Choices(vec!["true".into()]),
        ),
        (
            "q-mc",
            serde_json::json!({
                "kind": "multiple_choice",
                "prompt": "MC?",
                "choices": [
                    {"id": "a", "text": "A", "correct": true},
                    {"id": "b", "text": "B", "correct": false}
                ],
                "points": 10
            }),
            LearnerResponse::Choices(vec!["a".into()]),
        ),
        (
            "q-mr",
            serde_json::json!({
                "kind": "multiple_response",
                "prompt": "MR?",
                "choices": [
                    {"id": "a", "text": "A", "correct": true},
                    {"id": "b", "text": "B", "correct": true}
                ],
                "points": 10
            }),
            LearnerResponse::Choices(vec!["a".into(), "b".into()]),
        ),
        (
            "q-fill",
            serde_json::json!({
                "kind": "fill_in",
                "prompt": "Fill?",
                "choices": [],
                "accepted": ["Rust"],
                "case_sensitive": true,
                "points": 10
            }),
            LearnerResponse::Text("Rust".into()),
        ),
        (
            "q-seq",
            serde_json::json!({
                "kind": "sequence",
                "prompt": "Seq?",
                "choices": [
                    {"id": "s1", "text": "One"},
                    {"id": "s2", "text": "Two"}
                ],
                "points": 10
            }),
            LearnerResponse::Sequence(vec!["s1".into(), "s2".into()]),
        ),
        (
            "q-match",
            serde_json::json!({
                "kind": "matching",
                "prompt": "Match?",
                "choices": [],
                "pairs": [
                    {"id": "p1", "left": "L1", "right": "R1"},
                    {"id": "p2", "left": "L2", "right": "R2"}
                ],
                "points": 10
            }),
            LearnerResponse::Pairs(vec![("p1".into(), "p1".into()), ("p2".into(), "p2".into())]),
        ),
        (
            "q-hotspot",
            serde_json::json!({
                "kind": "hotspot",
                "prompt": "Hot?",
                "choices": [],
                "regions": [
                    {"id": "r1", "shape": "rect", "x": 0.0, "y": 0.0, "w": 10.0, "h": 10.0, "correct": true}
                ],
                "points": 10
            }),
            LearnerResponse::Regions(vec!["r1".into()]),
        ),
        (
            "q-drag",
            serde_json::json!({
                "kind": "drag_drop",
                "prompt": "Drag?",
                "choices": [],
                "drag_items": [
                    {"item": "d1", "target": "t1"}
                ],
                "points": 10
            }),
            LearnerResponse::Pairs(vec![("d1".into(), "t1".into())]),
        ),
        (
            "q-freeform",
            serde_json::json!({
                "kind": "freeform",
                "prompt": "Free?",
                "choices": [],
                "points": 10,
                "correct_when": { "compare": { "variable": "tabs_seen", "op": "ge", "value": 0 } }
            }),
            LearnerResponse::Text("correct".into()),
        ),
        (
            "q-likert",
            serde_json::json!({
                "kind": "likert",
                "prompt": "Likert?",
                "choices": [
                    {"id": "1", "text": "Low"},
                    {"id": "5", "text": "High"}
                ]
            }),
            LearnerResponse::Choices(vec!["5".into()]),
        ),
        (
            "q-short",
            serde_json::json!({
                "kind": "short_answer",
                "prompt": "Short?",
                "choices": []
            }),
            LearnerResponse::Text("ok".into()),
        ),
        (
            "q-essay",
            serde_json::json!({
                "kind": "essay",
                "prompt": "Essay?",
                "choices": []
            }),
            LearnerResponse::Text("long answer".into()),
        ),
        (
            "q-num",
            serde_json::json!({
                "kind": "numeric",
                "prompt": "Num?",
                "choices": [],
                "numeric_answers": [
                    { "condition": "equal_to", "value": 42.5 },
                    { "condition": "between", "value": 10, "upper": 20 }
                ],
                "points": 10
            }),
            LearnerResponse::Text("42.5".into()),
        ),
    ];

    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);

    for (idx, (id, q_json, resp)) in kinds.iter().enumerate() {
        let mut slide = course.scenes[0].slides[0].clone();
        slide.id = (*id).to_owned();
        slide.question = Some(serde_json::from_value(q_json.clone()).expect("question"));
        course.scenes[0].slides.push(slide);

        let mut state = PlayerState {
            last_response: Some(resp.clone()),
            ..PlayerState::default()
        };
        let is_survey = matches!(
            course
                .play_slide(id)
                .and_then(|s| s.question.as_ref())
                .map(|q| q.kind),
            Some(QuestionKind::Likert | QuestionKind::ShortAnswer | QuestionKind::Essay)
        );
        state.answers.insert(
            (*id).to_owned(),
            Answer {
                attempts: 1,
                correct: !is_survey,
                points: if is_survey { 0 } else { 10 },
            },
        );

        let w = bridge.after_input(
            &mut api,
            &course,
            &state,
            &[Effect::QuestionAnswered {
                slide: (*id).to_owned(),
                correct: !is_survey,
                points: if is_survey { 0 } else { 10 },
                attempts_left: None,
            }],
            (idx as u64 + 1) * 100,
        );
        assert!(w.is_empty(), "slide {id} warnings: {w:?}");
    }

    assert_eq!(api.borrow_mut().get_value("cmi.interactions._count"), "13");
    assert_eq!(
        api.borrow_mut().get_value("cmi.interactions.0.id"),
        "q-tf_a1"
    );
    assert_eq!(
        api.borrow_mut().get_value("cmi.interactions.0.type"),
        "true-false"
    );
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.0.learner_response"),
        "true"
    );
    assert_eq!(
        api.borrow_mut().get_value("cmi.interactions.8.type"),
        "other"
    );
    assert_eq!(
        api.borrow_mut().get_value("cmi.interactions.9.result"),
        "neutral"
    );
    // Numeric (index 12): an exact answer is the collapsed range
    // `42.5[:]42.5`, and SCORM 2004 allows only one numeric pattern, so
    // the between answer is not written as a second pattern.
    assert_eq!(
        api.borrow_mut().get_value("cmi.interactions.12.type"),
        "numeric"
    );
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.12.correct_responses.0.pattern"),
        "42.5[:]42.5"
    );
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.12.correct_responses.1.pattern"),
        "",
        "SCORM 2004 numeric writes a single correct_responses pattern (SPM 1)"
    );
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.12.learner_response"),
        "42.5"
    );
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
}

#[test]
fn a2_9_exit_vocabulary() {
    let course = hello_course();
    let state = PlayerState::default();

    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let _ = bridge.finish_session(&mut api, 100);
    assert_eq!(api.borrow().snapshot()["exit"], "suspend");

    let mut api2 = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge2 = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge2.start(&mut api2, &course);
    let _ = bridge2.after_input(
        &mut api2,
        &course,
        &state,
        &[
            Effect::Completion {
                status: CompletionStatus::Completed,
            },
            Effect::Exit,
        ],
        200,
    );
    assert_eq!(api2.borrow().snapshot()["exit"], "suspend");
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
    assert!(
        api2.borrow().violations().is_empty(),
        "{:?}",
        api2.borrow().violations()
    );
}

#[test]
fn a2_11_description_and_text_escaping() {
    let mut course = hello_course();
    let mut slide = course.scenes[0].slides[0].clone();
    slide.id = "q-esc".to_owned();
    slide.question = Some(
        serde_json::from_value(serde_json::json!({
            "kind": "fill_in",
            "prompt": "Prompt a[,]b[.]c\u{0000}\n ".to_owned() + &"p".repeat(300),
            "choices": [],
            "accepted": ["a[,]b[.]c\u{0000}\n ".to_owned() + &"r".repeat(300)],
            "points": 10
        }))
        .expect("fill_in"),
    );
    course.scenes[0].slides.push(slide);

    let mut state = PlayerState {
        last_response: Some(LearnerResponse::Text(
            "a[,]b[.]c\u{0000}\n ".to_owned() + &"r".repeat(300),
        )),
        ..PlayerState::default()
    };
    state.answers.insert(
        "q-esc".to_owned(),
        Answer {
            attempts: 1,
            correct: true,
            points: 10,
        },
    );

    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::QuestionAnswered {
            slide: "q-esc".to_owned(),
            correct: true,
            points: 10,
            attempts_left: None,
        }],
        100,
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.0.description")
            .chars()
            .count(),
        250
    );
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
}

#[test]
fn a2_12_word_bank_over_ten_blanks_follows_the_fill_in_spm() {
    // A word bank may hold up to 20 blanks, but a SCORM 2004 fill-in
    // pattern and learner response carry at most 10 items: a 12-blank
    // word bank reports its first ten blanks and passes strict.
    let mut course = hello_course();
    let words = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    let sentence = words
        .iter()
        .map(|w| format!("{{{w}}}"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut slide = course.scenes[0].slides[0].clone();
    slide.id = "q-wb".to_owned();
    slide.question = Some(
        serde_json::from_value(serde_json::json!({
            "kind": "word_bank",
            "prompt": "Fill?",
            "choices": [],
            "word_bank_text": sentence,
            "word_bank_distractors": ["other"],
            "points": 10
        }))
        .expect("word_bank"),
    );
    course.scenes[0].slides.push(slide);

    let mut state = PlayerState {
        last_response: Some(LearnerResponse::Words(
            words.iter().map(|w| (*w).to_owned()).collect(),
        )),
        ..PlayerState::default()
    };
    state.answers.insert(
        "q-wb".to_owned(),
        Answer {
            attempts: 1,
            correct: true,
            points: 10,
        },
    );

    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::QuestionAnswered {
            slide: "q-wb".to_owned(),
            correct: true,
            points: 10,
            attempts_left: None,
        }],
        100,
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        api.borrow_mut().get_value("cmi.interactions.0.type"),
        "fill-in"
    );
    let pattern = api
        .borrow_mut()
        .get_value("cmi.interactions.0.correct_responses.0.pattern");
    assert_eq!(pattern.split("[,]").count(), 10, "{pattern}");
    assert!(pattern.ends_with("ten"), "{pattern}");
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.0.correct_responses.1.pattern"),
        "",
        "a word bank pattern is one entry holding the blank items"
    );
    let learner = api
        .borrow_mut()
        .get_value("cmi.interactions.0.learner_response");
    assert_eq!(learner.split("[,]").count(), 10, "{learner}");
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
}

#[test]
fn a2_12_word_bank_duplicates_and_phrases_report_verbatim() {
    // Repeated correct words and a multi-word phrase are plain fill-in
    // text: no blank may be dropped as a duplicate id, and the phrase
    // must not be mangled into an identifier token.
    let mut course = hello_course();
    let mut slide = course.scenes[0].slides[0].clone();
    slide.id = "q-wb-dup".to_owned();
    slide.question = Some(
        serde_json::from_value(serde_json::json!({
            "kind": "word_bank",
            "prompt": "Fill?",
            "choices": [],
            "word_bank_text": "To {be} or not to {be} in {New York}.",
            "word_bank_reuse": true,
            "word_bank_distractors": ["café"],
            "points": 10
        }))
        .expect("word_bank"),
    );
    course.scenes[0].slides.push(slide);

    let mut state = PlayerState {
        last_response: Some(LearnerResponse::Words(vec![
            "be".into(),
            "be".into(),
            "café".into(),
        ])),
        ..PlayerState::default()
    };
    state.answers.insert(
        "q-wb-dup".to_owned(),
        Answer {
            attempts: 1,
            correct: false,
            points: 0,
        },
    );

    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::QuestionAnswered {
            slide: "q-wb-dup".to_owned(),
            correct: false,
            points: 0,
            attempts_left: None,
        }],
        100,
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.0.correct_responses.0.pattern"),
        "be[,]be[,]New York"
    );
    assert_eq!(
        api.borrow_mut()
            .get_value("cmi.interactions.0.learner_response"),
        "be[,]be[,]café"
    );
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
}

/// Play `hello-course` to a pass, as a learner does.
fn play_to_pass(course: &Course, api: &mut StrictScorm2004Adapter) -> LmsBridge {
    let inputs: Vec<Input> = serde_json::from_str(include_str!(
        "../../../examples/hello-course/pass.inputs.json"
    ))
    .expect("pass inputs parse");
    let mut player = Player::new(course).expect("player");
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(api, course);
    for input in &inputs {
        let effects = player.handle(input);
        let w = bridge.after_input(api, course, player.state(), &effects, 1000);
        assert!(w.is_empty(), "{w:?}");
    }
    assert!(bridge.is_completed());
    bridge
}

/// Everything the LMS reports about the result.
fn stored_result(api: &StrictScorm2004Adapter) -> Vec<String> {
    [
        "cmi.completion_status",
        "cmi.success_status",
        "cmi.score.raw",
        "cmi.score.scaled",
        "cmi.interactions._count",
    ]
    .into_iter()
    .map(|key| api.borrow_mut().get_value(key))
    .collect()
}

#[test]
fn a_finished_course_reopened_keeps_its_result() {
    let course = hello_course();
    // The page either closes the session or, when it is only checkpointed,
    // goes away without finishing it.
    for closes in [true, false] {
        let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::new());
        let mut bridge = play_to_pass(&course, &mut api);
        let before = stored_result(&api);
        assert!(before.iter().any(|v| v == "passed"), "{before:?}");
        let w = if closes {
            bridge.finish_session(&mut api, 5000)
        } else {
            bridge.checkpoint(&mut api, 5000)
        };
        assert!(w.is_empty(), "{w:?}");

        api.borrow_mut().relaunch();
        let mut reopened = LmsBridge::for_standard(Standard::Scorm2004);
        let (plan, w) = reopened.start(&mut api, &course);
        assert!(w.is_empty(), "closes={closes} {w:?}");
        assert_eq!(stored_result(&api), before, "closes={closes}");
        let state = plan.resume.expect("a finished course resumes");

        // Entering the saved slide again reports nothing new and lowers nothing.
        let mut player = Player::resume(&course, state).expect("resume");
        let effects = player.handle(&Input::Start);
        let w = reopened.after_input(&mut api, &course, player.state(), &effects, 100);
        assert!(w.is_empty(), "closes={closes} {w:?}");
        assert_eq!(stored_result(&api), before, "closes={closes}");
        let _ = reopened.finish_session(&mut api, 200);
        assert_eq!(api.borrow().snapshot()["exit"], "suspend");
        assert!(
            api.borrow().violations().is_empty(),
            "{:?}",
            api.borrow().violations()
        );
    }
}

#[test]
fn m112_s2_scorm2004_all_holds_success_and_completion() {
    use coursecraft_course::{
        QuizSettings, QuizTracking, SlidesViewedTracking, TrackingMode, TrackingSettings,
    };
    use coursecraft_logic::{HeldQuiz, decode_suspend};

    let mut course = hello_course();
    course.quiz = Some(QuizSettings {
        passing_percent: 80,
        ..Default::default()
    });
    course.tracking = TrackingSettings {
        mode: TrackingMode::All,
        slides_viewed: Some(SlidesViewedTracking::All),
        quiz: Some(QuizTracking {
            slide: Some("s-results".into()),
        }),
        variable: None,
    };

    let cfg = Scorm2004Config {
        scaled_passing_score: None,
        clear_on_normal_exit: false,
        ..Scorm2004Config::default()
    };
    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::with_config(cfg));
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);

    let mut state = PlayerState {
        held_quiz: Some(HeldQuiz {
            raw: 10,
            max: 10,
            percent: 100,
            status: CompletionStatus::Passed,
        }),
        ..PlayerState::default()
    };
    let w = bridge.after_input(
        &mut api,
        &course,
        &state,
        &[Effect::Score {
            raw: 10,
            max: 10,
            percent: 100,
            status: CompletionStatus::Incomplete,
        }],
        100,
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(api.borrow_mut().get_value("cmi.score.raw"), "100");
    assert_eq!(api.borrow_mut().get_value("cmi.score.scaled"), "1");
    assert_eq!(
        api.borrow_mut().get_value("cmi.completion_status"),
        "incomplete"
    );
    assert_eq!(api.borrow_mut().get_value("cmi.success_status"), "unknown");
    let saved = api.borrow_mut().get_value("cmi.suspend_data");
    assert!(saved.starts_with("cc3:"), "{saved}");

    // Close and reopen preserves held_quiz and incomplete/unknown.
    let _ = bridge.finish_session(&mut api, 200);
    assert_eq!(api.borrow().snapshot()["exit"].as_str(), Some("suspend"));
    api.borrow_mut().relaunch();
    let mut bridge2 = LmsBridge::for_standard(Standard::Scorm2004);
    let (plan, w2) = bridge2.start(&mut api, &course);
    assert!(w2.is_empty(), "{w2:?}");
    assert_eq!(
        plan.resume.and_then(|s| s.held_quiz),
        decode_suspend(&course, &saved).expect("cc3").held_quiz
    );
    assert_eq!(
        api.borrow_mut().get_value("cmi.completion_status"),
        "incomplete"
    );
    assert_eq!(api.borrow_mut().get_value("cmi.success_status"), "unknown");

    // Release failed then retry passed.
    state.held_quiz = None;
    state.all_tracking_reported = true;
    let _ = bridge2.after_input(
        &mut api,
        &course,
        &state,
        &[
            Effect::Score {
                raw: 4,
                max: 10,
                percent: 40,
                status: CompletionStatus::Failed,
            },
            Effect::Completion {
                status: CompletionStatus::Failed,
            },
        ],
        300,
    );
    assert_eq!(
        api.borrow_mut().get_value("cmi.completion_status"),
        "completed"
    );
    assert_eq!(api.borrow_mut().get_value("cmi.success_status"), "failed");
    let _ = bridge2.after_input(
        &mut api,
        &course,
        &state,
        &[
            Effect::Score {
                raw: 10,
                max: 10,
                percent: 100,
                status: CompletionStatus::Passed,
            },
            Effect::Completion {
                status: CompletionStatus::Passed,
            },
        ],
        400,
    );
    let _ = bridge2.finish_session(&mut api, 500);
    assert_eq!(
        api.borrow().snapshot()["completion_status"].as_str(),
        Some("completed")
    );
    assert_eq!(
        api.borrow().snapshot()["success_status"].as_str(),
        Some("passed")
    );
    assert_eq!(api.borrow().snapshot()["exit"].as_str(), Some("suspend"));
    assert!(
        api.borrow().violations().is_empty(),
        "{:?}",
        api.borrow().violations()
    );
}

#[test]
fn m112_f1_3_scorm2004_republish_no_duplicate_or_lower_status() {
    use coursecraft_course::{Course, SlidesViewedTracking, TrackingMode, TrackingSettings};
    use coursecraft_logic::{Input, Player};

    let mut course = Course::from_json(
        r#"{
            "schema_version": 1,
            "id": "sc2004-rep",
            "title": "SCORM 2004 Republish",
            "build_id": "11111111-1111-4111-8111-111111111111",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [
                    { "id": "s1", "title": "S1", "duration_ms": 1000 },
                    { "id": "s2", "title": "S2", "duration_ms": 1000 },
                    { "id": "s3", "title": "S3", "duration_ms": 1000 }
                ]
            }]
        }"#,
    )
    .expect("course");
    course.tracking = TrackingSettings {
        mode: TrackingMode::Any,
        slides_viewed: Some(SlidesViewedTracking::All),
        quiz: None,
        variable: None,
    };

    let cfg = Scorm2004Config {
        clear_on_normal_exit: false,
        ..Scorm2004Config::default()
    };
    let mut api = StrictScorm2004Adapter::from_strict(StrictScorm2004::with_config(cfg));
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &course);
    let mut p = Player::new(&course).expect("player");
    for inp in [Input::Start, Input::Next, Input::Next] {
        let fx = p.handle(&inp);
        let _ = bridge.after_input(&mut api, &course, p.state(), &fx, 100);
    }
    let _ = bridge.finish_session(&mut api, 200);
    assert_eq!(
        api.borrow().snapshot()["completion_status"].as_str(),
        Some("completed")
    );

    // Republish removing s3 (new build_id).
    let mut course_v2 = course.clone();
    course_v2.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    course_v2.scenes[0].slides.pop();
    api.borrow_mut().relaunch();
    let calls_before = api.borrow().calls().len();
    let mut bridge2 = LmsBridge::for_standard(Standard::Scorm2004);
    let (plan, _) = bridge2.start(&mut api, &course_v2);
    let mut p2 = Player::resume(&course_v2, plan.resume.expect("resume")).expect("player2");
    let fx_start = p2.handle(&Input::Start);
    assert!(
        fx_start.iter().any(|e| matches!(
            e,
            Effect::Completion {
                status: CompletionStatus::Completed
            }
        )),
        "imported looser ANY build emits Completed on Start"
    );
    let _ = bridge2.after_input(&mut api, &course_v2, p2.state(), &fx_start, 300);
    let status_writes: Vec<(String, String)> = api
        .borrow()
        .calls()
        .iter()
        .skip(calls_before)
        .filter(|c| {
            c.method == "SetValue"
                && matches!(
                    c.args.first().map(String::as_str),
                    Some("cmi.completion_status" | "cmi.success_status")
                )
        })
        .filter_map(|c| Some((c.args.first()?.clone(), c.args.get(1)?.clone())))
        .collect();
    assert!(
        status_writes.is_empty(),
        "already-completed SCORM 2004 LMS must receive no second or lower status write: {status_writes:?}"
    );
}
