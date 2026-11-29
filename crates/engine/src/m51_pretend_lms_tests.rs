use coursecraft_course::{Course, Trigger, Value as CourseValue, VariableDef};
use coursecraft_logic::{Input, Player};

use crate::pretend_lms::{LmsTestStandard, PretendLmsSession};

fn hello_course() -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    serde_json::from_str(json).expect("valid hello-course")
}

fn pass_inputs() -> Vec<Input> {
    vec![
        Input::Start,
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

fn halfway_inputs() -> Vec<Input> {
    vec![
        Input::Start,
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
    ]
}

fn play_inputs<'a>(
    course: &'a Course,
    standard: LmsTestStandard,
    inputs: &[Input],
) -> (Player<'a>, PretendLmsSession) {
    let mut player = Player::new(course).expect("player");
    let mut session = PretendLmsSession::new(standard, course);
    let mut elapsed_ms = 0u64;
    for input in inputs {
        if let Input::Tick { ms } = input {
            elapsed_ms = elapsed_ms.saturating_add(u64::from(*ms));
        } else {
            elapsed_ms = elapsed_ms.saturating_add(100);
        }
        let effects = player.handle(input);
        session.on_effects(course, &player, &effects, elapsed_ms);
    }
    (player, session)
}

#[test]
fn m51_s5_scorm12_pass_fail_and_resume_roundtrip() {
    let course = hello_course();
    let (_player, session) = play_inputs(&course, LmsTestStandard::Scorm12, &pass_inputs());
    let snap = session.snapshot(&course);
    assert_eq!(snap.completion, "passed");
    assert_eq!(snap.outcome, "passed");
    assert_eq!(snap.score_percent, Some(100));
    assert!(
        snap.violations.is_empty(),
        "unexpected violations: {:?}",
        snap.violations
    );

    let (mid_player, mut mid_session) =
        play_inputs(&course, LmsTestStandard::Scorm12, &halfway_inputs());
    let (_resumed_state, res) = mid_session
        .close_and_reopen(&course, &mid_player, 2000)
        .expect("resume check");
    assert!(res.ok, "resume failed: {}", res.detail);
    assert_eq!(res.restored_slide, res.expected_slide);
    assert!(res.variables_match);
    assert!(res.answers_match);
    assert!(mid_session.snapshot(&course).violations.is_empty());
}

#[test]
fn m51_s5_scorm2004_status_words_and_resume_roundtrip() {
    let course = hello_course();
    let (_player, session) = play_inputs(&course, LmsTestStandard::Scorm2004, &pass_inputs());
    let snap = session.snapshot(&course);
    assert_eq!(snap.completion, "completed");
    assert_eq!(snap.outcome, "passed");
    assert_eq!(snap.score_percent, Some(100));
    assert!(
        snap.violations.is_empty(),
        "unexpected violations: {:?}",
        snap.violations
    );

    let (mid_player, mut mid_session) =
        play_inputs(&course, LmsTestStandard::Scorm2004, &halfway_inputs());
    let (_resumed_state, res) = mid_session
        .close_and_reopen(&course, &mid_player, 2000)
        .expect("resume check");
    assert!(res.ok, "resume failed: {}", res.detail);
    assert_eq!(res.restored_slide, res.expected_slide);
    assert!(res.variables_match);
    assert!(res.answers_match);
    assert!(mid_session.snapshot(&course).violations.is_empty());
}

#[test]
fn m51_s5_cmi5_and_xapi_status_words_and_resume_roundtrip() {
    let course = hello_course();
    for standard in [LmsTestStandard::Cmi5, LmsTestStandard::Xapi] {
        let (_player, session) = play_inputs(&course, standard, &pass_inputs());
        let snap = session.snapshot(&course);
        assert_eq!(snap.completion, "completed", "standard={standard:?}");
        assert_eq!(snap.outcome, "passed", "standard={standard:?}");
        assert_eq!(snap.score_percent, Some(100), "standard={standard:?}");
        assert!(
            snap.violations.is_empty(),
            "standard={standard:?} violations: {:?}",
            snap.violations
        );

        let (mid_player, mut mid_session) = play_inputs(&course, standard, &halfway_inputs());
        let (_resumed_state, res) = mid_session
            .close_and_reopen(&course, &mid_player, 2000)
            .expect("resume check");
        assert!(
            res.ok,
            "standard={standard:?} resume failed: {}",
            res.detail
        );
        assert_eq!(res.restored_slide, res.expected_slide);
        assert!(res.variables_match);
        assert!(res.answers_match);
        assert!(
            mid_session.snapshot(&course).violations.is_empty(),
            "standard={standard:?} violations after resume: {:?}",
            mid_session.snapshot(&course).violations
        );
    }
}

#[test]
fn m51_s5_oversized_suspend_data_triggers_warning_and_overflow_flag() {
    let mut course = hello_course();
    course.variables.push(VariableDef {
        name: "huge_notes".to_owned(),
        value: CourseValue::Text(String::new()),
    });
    // Generate a high-entropy string so deflate compression still exceeds 4,096 chars.
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    let mut payload = String::with_capacity(6500);
    for _ in 0..6500 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let ch = (b'!' + ((seed >> 32) % 90) as u8) as char;
        payload.push(ch);
    }
    let trigger: Trigger = serde_json::from_value(serde_json::json!({
        "when": { "event": "click", "object": "btn-start" },
        "action": { "action": "set_variable", "variable": "huge_notes", "op": "assign", "value": payload }
    }))
    .expect("valid trigger");
    course.scenes[0].slides[0].triggers.insert(0, trigger);
    let (_player, session) = play_inputs(&course, LmsTestStandard::Scorm12, &halfway_inputs());
    let snap = session.snapshot(&course);
    assert!(
        snap.suspend_overflow,
        "expected suspend_overflow to be true"
    );
    assert!(
        session.peak_suspend_len() > snap.suspend_limit,
        "expected peak_suspend_len ({}) > suspend_limit ({})",
        session.peak_suspend_len(),
        snap.suspend_limit
    );
    assert!(
        snap.violations
            .iter()
            .any(|v| v.message.contains("exceeds limit")),
        "expected suspend_data exceeds limit warning, got: {:?}",
        snap.violations
    );
}

#[test]
fn m51_s5_interactions_and_raw_calls_recorded_with_zero_violations() {
    let course = hello_course();
    let (_player, session) = play_inputs(&course, LmsTestStandard::Scorm12, &pass_inputs());
    let snap = session.snapshot(&course);
    assert!(
        !snap.interactions.is_empty(),
        "expected at least one recorded interaction"
    );
    assert!(
        !snap.raw_calls.is_empty(),
        "expected recorded raw LMS calls"
    );
    assert!(
        snap.violations.is_empty(),
        "unexpected violations: {:?}",
        snap.violations
    );
}
