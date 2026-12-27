//! What the completion options and required videos save, and the result a fresh
//! start keeps, through the SCORM bridge.

use coursecraft_course::{CompletionStatus, Course, LmsStatus, NextRequirement, ResumeMode};
use coursecraft_logic::{Effect, Input, Player};
use serde_json::{Value as Json, json};

use crate::tests::{Call, Fake2004Api, FakeApi};
use crate::{LmsBridge, Standard};

/// A slide with a required video and a question, then a second slide.
fn course(tracking: Json) -> Course {
    let course = json!({
        "schema_version": 1, "id": "p", "title": "Progress",
        "build_id": "11111111-1111-4111-8111-111111111111",
        "player": { "next_requires": { "kind": "videos_watched" } },
        "quiz": { "passing_percent": 50 },
        "tracking": tracking,
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000, "objects": [
                { "id": "v", "kind": { "type": "video", "src": "clip.mp4", "autoplay": true },
                  "frame": { "x": 0, "y": 0, "w": 320, "h": 180 } },
                { "id": "send", "kind": { "type": "button", "label": "Send" },
                  "frame": { "x": 0, "y": 200, "w": 100, "h": 40 } }
              ],
              "triggers": [{ "when": { "event": "click", "object": "send" },
                             "action": { "action": "submit_results" } }] },
            { "id": "s2", "title": "Two", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&course.to_string()).expect("course")
}

fn feed(
    bridge: &mut LmsBridge,
    api: &mut FakeApi,
    course: &Course,
    player: &mut Player<'_>,
    input: &Input,
) -> Vec<Effect> {
    let effects = player.handle(input);
    let warnings = bridge.after_input(api, course, player.state(), &effects, 10);
    assert!(warnings.is_empty(), "{warnings:?}");
    effects
}

fn open<'c>(api: &mut FakeApi, course: &'c Course) -> (LmsBridge, Player<'c>) {
    let mut bridge = LmsBridge::new();
    let (plan, warnings) = bridge.start(api, course);
    assert!(
        warnings.iter().all(|w| w.contains("another build")),
        "{warnings:?}"
    );
    let player = match plan.resume {
        Some(state) => Player::resume(course, state).expect("resume"),
        None => Player::new(course).expect("player"),
    };
    (bridge, player)
}

fn saves(api: &FakeApi) -> usize {
    api.calls
        .iter()
        .filter(|call| matches!(call, Call::SetValue(key, _) if key == "cmi.suspend_data"))
        .count()
}

fn click(object: &str) -> Input {
    Input::Click {
        object: object.into(),
    }
}

#[test]
fn a_watched_video_is_saved_at_once() {
    let course = course(json!({}));
    let mut api = FakeApi::new();
    let (mut bridge, mut player) = open(&mut api, &course);
    feed(&mut bridge, &mut api, &course, &mut player, &Input::Start);
    api.calls.clear();
    // Watched for its whole length, then the end: the state changes, no effect says so.
    let end = Input::MediaEnded {
        object: "v".into(),
        since_ms: Some(5000),
        duration_ms: Some(5000),
    };
    feed(&mut bridge, &mut api, &course, &mut player, &end);
    assert_eq!(saves(&api), 1);
    assert_eq!(api.calls.last(), Some(&Call::Commit));

    // The page is gone without another input: the video still counts.
    let (mut bridge, mut player) = open(&mut api, &course);
    feed(&mut bridge, &mut api, &course, &mut player, &Input::Start);
    assert!(player.can_next());
}

#[test]
fn a_result_that_waits_is_saved_with_the_score() {
    let waits = course(json!({
        "mode": "all", "slides_viewed": { "mode": "all" }, "quiz": {}
    }));
    let mut api = FakeApi::new();
    let (mut bridge, mut player) = open(&mut api, &waits);
    feed(&mut bridge, &mut api, &waits, &mut player, &Input::Start);
    api.calls.clear();
    feed(&mut bridge, &mut api, &waits, &mut player, &click("send"));
    assert_eq!(saves(&api), 1);
    let (_, player) = open(&mut api, &waits);
    assert!(player.state().held_quiz.is_some());

    // Without the option the number of tries is still saved with the score.
    let plain = course(json!({ "quiz": {} }));
    let mut api = FakeApi::new();
    let (mut bridge, mut player) = open(&mut api, &plain);
    feed(&mut bridge, &mut api, &plain, &mut player, &Input::Start);
    api.calls.clear();
    feed(&mut bridge, &mut api, &plain, &mut player, &click("send"));
    assert_eq!(saves(&api), 1);
    let (_, player) = open(&mut api, &plain);
    assert_eq!(player.state().quiz_attempts, 1);
}

#[test]
fn a_rule_added_later_is_reported_on_the_next_launch() {
    let mut old = course(json!({}));
    old.player.next_requires = NextRequirement::Nothing;
    let mut new = course(json!({ "slides_viewed": { "mode": "all" } }));
    new.player.next_requires = NextRequirement::Nothing;
    new.build_id = Some("22222222-2222-4222-8222-222222222222".into());
    for (held, after) in [("incomplete", "completed"), ("passed", "passed")] {
        let mut api = FakeApi::new();
        let (mut bridge, mut player) = open(&mut api, &old);
        for input in [Input::Start, Input::Next] {
            feed(&mut bridge, &mut api, &old, &mut player, &input);
        }
        api.store
            .insert("cmi.core.lesson_status".into(), held.into());

        let (mut bridge, mut player) = open(&mut api, &new);
        let effects = feed(&mut bridge, &mut api, &new, &mut player, &Input::Start);
        let reports = |effects: &[Effect]| {
            effects
                .iter()
                .filter(|e| matches!(e, Effect::Completion { .. }))
                .count()
        };
        assert_eq!(reports(&effects), 1);
        assert_eq!(api.store["cmi.core.lesson_status"], after);

        // Once only.
        let (mut bridge, mut player) = open(&mut api, &new);
        let effects = feed(&mut bridge, &mut api, &new, &mut player, &Input::Start);
        assert_eq!(reports(&effects), 0);
        assert_eq!(api.store["cmi.core.lesson_status"], after);
    }
}

fn failed_quiz() -> [Effect; 2] {
    [
        Effect::Score {
            raw: 20,
            max: 100,
            percent: 20,
            status: CompletionStatus::Failed,
        },
        Effect::Completion {
            status: CompletionStatus::Failed,
        },
    ]
}

#[test]
fn a_fresh_start_does_not_fail_a_held_completion_in_scorm12() {
    let mut course = course(json!({}));
    for (mode, saved, after) in [
        // The learner's progress may be gone from the LMS or still there.
        (ResumeMode::Never, true, "completed"),
        (ResumeMode::Never, false, "completed"),
        (ResumeMode::Ask, true, "completed"),
        // A launch that resumes: the quiz result outranks the plain completion.
        (ResumeMode::Always, true, "failed"),
    ] {
        course.player.resume = mode;
        let mut api = FakeApi::new();
        let (mut bridge, mut player) = open(&mut api, &course);
        feed(&mut bridge, &mut api, &course, &mut player, &Input::Start);
        api.store
            .insert("cmi.core.lesson_status".into(), "completed".into());
        if !saved {
            api.store.insert("cmi.suspend_data".into(), String::new());
        }
        let mut bridge = LmsBridge::new().with_lms_status(LmsStatus::Auto);
        let _ = bridge.start(&mut api, &course);
        if mode == ResumeMode::Ask {
            bridge.start_over(&mut api);
        }
        let _ = bridge.after_input(&mut api, &course, player.state(), &failed_quiz(), 10);
        assert_eq!(api.store["cmi.core.lesson_status"], after, "{mode:?}");
    }
}

#[test]
fn a_fresh_start_does_not_fail_a_held_completion_in_scorm2004() {
    let mut course = course(json!({}));
    for (mode, after) in [
        (ResumeMode::Never, "unknown"),
        (ResumeMode::Always, "failed"),
    ] {
        course.player.resume = mode;
        let mut api = Fake2004Api::new();
        api.store
            .insert("cmi.completion_status".into(), "completed".into());
        let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
        let _ = bridge.start(&mut api, &course);
        let player = Player::new(&course).expect("player");
        let _ = bridge.after_input(&mut api, &course, player.state(), &failed_quiz(), 10);
        assert_eq!(api.store["cmi.completion_status"], "completed");
        assert_eq!(api.store["cmi.success_status"], after, "{mode:?}");
        // A pass still counts.
        let passed = [Effect::Completion {
            status: CompletionStatus::Passed,
        }];
        let _ = bridge.after_input(&mut api, &course, player.state(), &passed, 20);
        assert_eq!(api.store["cmi.success_status"], "passed", "{mode:?}");
    }
}
