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
    let (pass_player, mut pass_session) =
        play_inputs(&course, LmsTestStandard::Scorm12, &pass_inputs());
    let snap = pass_session.snapshot(&course);
    assert_eq!(snap.completion, "passed");
    assert_eq!(snap.outcome, "passed");
    assert_eq!(snap.score_percent, Some(100));
    assert!(
        snap.violations.is_empty(),
        "unexpected violations: {:?}",
        snap.violations
    );

    // Close and reopen after passing must keep the results slide and passed status.
    let (_after_pass_state, pass_res) = pass_session
        .close_and_reopen(&course, &pass_player, 3000)
        .expect("resume after pass");
    assert!(pass_res.ok, "resume after pass failed: {}", pass_res.detail);
    let snap_after_pass = pass_session.snapshot(&course);
    assert_eq!(snap_after_pass.completion, "passed");
    assert_eq!(snap_after_pass.score_percent, Some(100));
    assert!(snap_after_pass.violations.is_empty());

    // Fail path: submit wrong choice then advance to results slide.
    let mut fail_course = hello_course();
    let jump_next: Trigger = serde_json::from_value(serde_json::json!({
        "when": { "event": "click", "object": "btn-try-again" },
        "action": { "action": "jump_to_slide", "target": "next" }
    }))
    .expect("valid jump trigger");
    fail_course.scenes[0].slides[2].layers[1]
        .triggers
        .push(jump_next);
    let mut fail_inputs = halfway_inputs();
    fail_inputs.extend([
        Input::Click {
            object: "tab3".to_owned(),
        },
        Input::Click {
            object: "btn-next".to_owned(),
        },
        Input::SelectChoice {
            choice: "a".to_owned(),
        },
        Input::Click {
            object: "btn-submit".to_owned(),
        },
        Input::Click {
            object: "btn-try-again".to_owned(),
        },
    ]);
    let (_fail_player, fail_session) =
        play_inputs(&fail_course, LmsTestStandard::Scorm12, &fail_inputs);
    let fail_snap = fail_session.snapshot(&fail_course);
    assert_eq!(fail_snap.completion, "failed");
    assert_eq!(fail_snap.outcome, "failed");
    assert_eq!(fail_snap.score_percent, Some(0));
    assert!(
        fail_snap.violations.is_empty(),
        "unexpected fail violations: {:?}",
        fail_snap.violations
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
        random_start: None,
        empty_when_zero: false,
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
    for standard in [
        LmsTestStandard::Scorm12,
        LmsTestStandard::Scorm2004,
        LmsTestStandard::Cmi5,
        LmsTestStandard::Xapi,
    ] {
        let (_player, session) = play_inputs(&course, standard, &pass_inputs());
        let snap = session.snapshot(&course);
        assert_eq!(
            snap.interactions.len(),
            1,
            "standard={standard:?}: expected 1 recorded interaction"
        );
        assert_eq!(snap.interactions[0].kind, "choice", "standard={standard:?}");
        assert_eq!(
            snap.interactions[0].response, "Clean_it_or_mark_it_then_report_it",
            "standard={standard:?}"
        );
        assert_eq!(
            snap.interactions[0].result, "correct",
            "standard={standard:?}"
        );
        assert!(
            !snap.raw_calls.is_empty(),
            "standard={standard:?}: expected recorded raw LMS calls"
        );
        assert!(
            snap.violations.is_empty(),
            "standard={standard:?}: unexpected violations: {:?}",
            snap.violations
        );
    }
}

#[test]
fn m51_s5_xapi_answered_points_do_not_pollute_course_score_and_reopen_after_pass() {
    let course = hello_course();
    // Answer the 10-point question without advancing to s-results (no course score yet).
    let mut answered_only = pass_inputs();
    answered_only.pop();

    for standard in [LmsTestStandard::Cmi5, LmsTestStandard::Xapi] {
        let (_player, session) = play_inputs(&course, standard, &answered_only);
        let snap = session.snapshot(&course);
        assert_eq!(snap.interactions.len(), 1, "standard={standard:?}");
        assert_eq!(
            snap.score_percent, None,
            "standard={standard:?}: answered question points must not be reported as course score"
        );
        assert_eq!(snap.outcome, "not reported", "standard={standard:?}");
        assert!(snap.violations.is_empty(), "standard={standard:?}");
    }

    // Reopening after pass must preserve slide, completion, outcome, and score on all standards.
    for standard in [
        LmsTestStandard::Scorm12,
        LmsTestStandard::Scorm2004,
        LmsTestStandard::Cmi5,
        LmsTestStandard::Xapi,
    ] {
        let (player, mut session) = play_inputs(&course, standard, &pass_inputs());
        let (_state, res) = session
            .close_and_reopen(&course, &player, 3000)
            .expect("reopen after pass");
        assert!(res.ok, "standard={standard:?}: {}", res.detail);
        assert_eq!(res.restored_slide, "s-results", "standard={standard:?}");
        let snap = session.snapshot(&course);
        assert_eq!(snap.outcome, "passed", "standard={standard:?}");
        assert_eq!(snap.score_percent, Some(100), "standard={standard:?}");
        assert_eq!(snap.location, "s-results", "standard={standard:?}");
        assert!(
            snap.violations.is_empty(),
            "standard={standard:?}: violations={:?}",
            snap.violations
        );
    }
}

#[test]
fn m54_i12_close_and_reopen_returns_unstarted_state_for_both_resume_and_fresh() {
    // Case 1: resume enabled (plan.resume is Some(saved))
    let course = hello_course();
    let (mid_player, mut mid_session) =
        play_inputs(&course, LmsTestStandard::Scorm12, &halfway_inputs());
    let (resumed_state, res) = mid_session
        .close_and_reopen(&course, &mid_player, 2000)
        .expect("close_and_reopen with resume");
    assert!(res.ok, "resume failed: {}", res.detail);
    assert!(
        !resumed_state.started,
        "expected unstarted state when resuming"
    );

    // Case 2: no suspend_data saved at all (plan.resume is None — timeline_starts writes an
    // oversized variable on the very first Input::Start so SCORM 1.2's 4096-char suspend_data
    // is never written).
    let mut no_resume_course = hello_course();
    no_resume_course.variables.push(VariableDef {
        name: "huge_notes".to_owned(),
        value: CourseValue::Text(String::new()),
        random_start: None,
        empty_when_zero: false,
    });
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    let mut payload = String::with_capacity(6500);
    for _ in 0..6500 {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        let ch = (b'!' + ((seed >> 32) % 90) as u8) as char;
        payload.push(ch);
    }
    let trigger: Trigger = serde_json::from_value(serde_json::json!({
        "when": { "event": "timeline_starts" },
        "action": { "action": "set_variable", "variable": "huge_notes", "op": "assign", "value": payload }
    }))
    .expect("valid trigger");
    no_resume_course.scenes[0].slides[0]
        .triggers
        .insert(0, trigger);

    let (fresh_player, mut fresh_session) = play_inputs(
        &no_resume_course,
        LmsTestStandard::Scorm12,
        &halfway_inputs(),
    );
    let (fresh_state, fresh_res) = fresh_session
        .close_and_reopen(&no_resume_course, &fresh_player, 2000)
        .expect("close_and_reopen without resume");
    assert!(
        !fresh_res.ok,
        "expected resume mismatch when no suspend_data was saved"
    );
    assert!(
        fresh_state.visited.is_empty(),
        "expected fresh Player::new state (plan.resume == None), got visited {:?}",
        fresh_state.visited
    );
    assert!(
        !fresh_state.started,
        "expected unstarted state when starting fresh (plan.resume is None)"
    );
    let mut fresh_reopened =
        Player::resume(&no_resume_course, fresh_state).expect("resume fresh unstarted state");
    let start_effects = fresh_reopened.handle(&Input::Start);
    assert!(
        start_effects
            .iter()
            .any(|e| matches!(e, coursecraft_logic::Effect::SlideEntered { .. })),
        "expected SlideEntered effect when caller dispatches Input::Start: {start_effects:?}"
    );
}

fn assert_pretend_lms_all_standard(course: &Course, standard: LmsTestStandard) {
    let mut player = Player::new(course).expect("player");
    let mut session = PretendLmsSession::new(standard, course);
    let mut elapsed_ms = 0u64;
    for input in pass_inputs() {
        elapsed_ms = elapsed_ms.saturating_add(100);
        let effects = player.handle(&input);
        session.on_effects(course, &player, &effects, elapsed_ms);
    }
    assert!(
        player.state().held_quiz.is_some(),
        "{standard:?}: quiz should be held while s-extra is unvisited"
    );

    let snap_held = session.snapshot(course);
    assert!(
        snap_held.violations.is_empty(),
        "{standard:?} held violations: {:?}",
        snap_held.violations
    );
    assert_eq!(snap_held.tracking_status.mode, "all");
    assert_eq!(snap_held.tracking_status.rules.len(), 2);
    let slides_rule = snap_held
        .tracking_status
        .rules
        .iter()
        .find(|r| r.kind == "slides_viewed")
        .expect("slides_viewed rule");
    assert!(!slides_rule.met, "{standard:?}: {slides_rule:?}");
    let quiz_rule = snap_held
        .tracking_status
        .rules
        .iter()
        .find(|r| r.kind == "quiz")
        .expect("quiz rule");
    assert!(quiz_rule.met, "{standard:?}: {quiz_rule:?}");
    assert!(quiz_rule.detail.contains("held"), "{quiz_rule:?}");

    assert_ne!(
        snap_held.completion, "passed",
        "{standard:?}: {snap_held:?}"
    );
    assert_ne!(
        snap_held.completion, "completed",
        "{standard:?}: {snap_held:?}"
    );
    assert_ne!(snap_held.outcome, "passed", "{standard:?}: {snap_held:?}");

    elapsed_ms = elapsed_ms.saturating_add(100);
    let (resumed_state, check) = session
        .close_and_reopen(course, &player, elapsed_ms)
        .expect("close_and_reopen");
    assert!(check.ok, "{standard:?}: {}", check.detail);
    assert_eq!(resumed_state.held_quiz, player.state().held_quiz);

    let snap_reopen = session.snapshot(course);
    assert!(
        snap_reopen.violations.is_empty(),
        "{standard:?} reopen violations: {:?}",
        snap_reopen.violations
    );
    assert_ne!(snap_reopen.completion, "passed", "{standard:?}");
    assert_ne!(snap_reopen.completion, "completed", "{standard:?}");
    assert_ne!(snap_reopen.outcome, "passed", "{standard:?}");

    let mut resumed_player = Player::resume(course, resumed_state).expect("resume");
    let start_fx = resumed_player.handle(&Input::Start);
    elapsed_ms = elapsed_ms.saturating_add(100);
    session.on_effects(course, &resumed_player, &start_fx, elapsed_ms);
    let jump_fx = resumed_player.handle(&Input::Jump {
        slide: "s-extra".into(),
    });
    elapsed_ms = elapsed_ms.saturating_add(100);
    session.on_effects(course, &resumed_player, &jump_fx, elapsed_ms);

    let snap_done = session.snapshot(course);
    assert!(
        snap_done.violations.is_empty(),
        "{standard:?} done violations: {:?}",
        snap_done.violations
    );
    let expected_completion = if standard == LmsTestStandard::Scorm12 {
        "passed"
    } else {
        "completed"
    };
    assert_eq!(snap_done.completion, expected_completion);
    assert_eq!(snap_done.outcome, "passed");
    assert!(
        snap_done.tracking_status.rules.iter().all(|r| r.met),
        "{standard:?}: {:?}",
        snap_done.tracking_status
    );
}

#[test]
fn m112_s2_pretend_lms_all_close_and_reopen_and_open_rules() {
    use coursecraft_course::{
        QuizSettings, QuizTracking, SlidesViewedTracking, TrackingMode, TrackingSettings,
    };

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
    // Add an unvisited final slide after s-results so submitting the quiz holds Passed.
    course.scenes[0].slides.push(
        serde_json::from_str(r#"{"id":"s-extra","title":"Extra","duration_ms":1000}"#)
            .expect("extra slide"),
    );

    for standard in [
        LmsTestStandard::Scorm12,
        LmsTestStandard::Scorm2004,
        LmsTestStandard::Cmi5,
        LmsTestStandard::Xapi,
    ] {
        assert_pretend_lms_all_standard(&course, standard);
    }
}

#[test]
fn m112_f5_a5_partial_preview_shows_not_counted_in_preview() {
    let course = Course::from_json(
        r#"{
            "schema_version": 1,
            "id": "m112-f5-a5",
            "title": "A5",
            "tracking": { "mode": "any", "slides_viewed": { "mode": "all" } },
            "scenes": [{
                "id": "sc1",
                "title": "Scene",
                "slides": [
                    { "id": "s1", "title": "S1", "duration_ms": 1000 },
                    { "id": "s2", "title": "S2", "duration_ms": 1000 }
                ]
            }]
        }"#,
    )
    .expect("course");
    let subset = vec!["s1".to_owned()];
    let mut player = Player::with_preview_subset(&course, 0, &subset).expect("preview");
    let fx = player.handle(&Input::Start);
    assert!(player.tracking_status().slides_viewed_excluded);

    let mut session = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    session.on_effects(&course, &player, &fx, 100);
    let snap = session.snapshot(&course);
    let rule = snap
        .tracking_status
        .rules
        .iter()
        .find(|r| r.kind == "slides_viewed")
        .expect("slides_viewed rule");
    assert_eq!(rule.detail, "not counted in this preview");
    assert!(!rule.met);
}
