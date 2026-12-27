//! Progress saved by other versions. `fixtures/saved-progress-0.22.0` was written by that
//! release: courses, what a learner did, what came of it and the saved text, then how it went
//! on from there, some in a changed course. All of it must be the same here, to the byte.
//! `fixtures/saved-progress-branch` was written by unreleased builds.

use std::collections::BTreeSet;

use coursecraft_course::{CompletionStatus, Course};
use coursecraft_logic::{
    Input, Player, SUSPEND_PREFIX_V3, SUSPEND_PREFIX_V4, SuspendError, decode_suspend,
    decode_suspend_report, encode_suspend,
};
use serde_json::{Value, json};

fn fixtures(folder: &str) -> Vec<Value> {
    let folder = format!("{}/tests/fixtures/{folder}", env!("CARGO_MANIFEST_DIR"));
    let mut files: Vec<_> = std::fs::read_dir(folder)
        .expect("folder")
        .map(|file| file.expect("file").path())
        .collect();
    files.sort();
    files
        .iter()
        .map(|file| {
            serde_json::from_str(&std::fs::read_to_string(file).expect("text")).expect("json")
        })
        .collect()
}

fn course_of(value: &Value) -> Course {
    Course::from_json(&value.to_string()).expect("course")
}

fn text_of(value: &Value) -> &str {
    value.as_str().expect("text")
}

fn play(player: &mut Player<'_>, inputs: &Value) -> Value {
    let effects = inputs
        .as_array()
        .expect("inputs")
        .iter()
        .map(|input| {
            let input: Input = serde_json::from_value(input.clone()).expect("input");
            json!(player.handle(&input))
        })
        .collect();
    Value::Array(effects)
}

#[test]
fn progress_of_0_22_0_is_written_and_read_the_same() {
    let cases = fixtures("saved-progress-0.22.0");
    assert_eq!(cases.len(), 18);
    for case in &cases {
        let name = text_of(&case["name"]);
        let course = course_of(&case["course"]);
        let seed = u32::try_from(case["seed"].as_u64().expect("seed")).expect("seed");
        let mut player = Player::with_draw_seed(&course, seed).expect("player");
        assert_eq!(
            play(&mut player, &case["inputs"]),
            case["effects"],
            "{name}"
        );
        let text = text_of(&case["text"]);
        assert_eq!(encode_suspend(&course, player.state()), text, "{name}");
        for session in case["sessions"].as_array().expect("sessions") {
            let name = format!("{name}, {}", text_of(&session["label"]));
            let changed = (!session["course"].is_null()).then(|| course_of(&session["course"]));
            let course = changed.as_ref().unwrap_or(&course);
            let (state, report) = decode_suspend_report(course, text).expect("saved progress");
            assert_eq!(json!(state), session["state"], "{name}");
            assert_eq!(
                json!({
                    "slides": state.slides_tracking_reported,
                    "variable": state.variable_tracking_reported,
                }),
                session["reported"],
                "{name}"
            );
            assert_eq!(
                json!(report.map(|r| r.to_string())),
                session["report"],
                "{name}"
            );
            let mut player = Player::resume(course, state).expect("resume");
            assert_eq!(
                play(&mut player, &session["inputs"]),
                session["effects"],
                "{name}"
            );
            assert_eq!(json!(player.can_next()), session["can_next"], "{name}");
            assert_eq!(
                json!(encode_suspend(course, player.state())),
                session["text"],
                "{name}"
            );
        }
    }
}

#[test]
fn progress_of_unreleased_builds_is_read_and_written_in_the_new_format() {
    let cases = fixtures("saved-progress-branch");
    assert_eq!(cases.len(), 14);
    let (mut held, mut newest) = (Vec::new(), Vec::new());
    for case in &cases {
        let name = text_of(&case["name"]);
        let course = course_of(&case["course"]);
        let state = decode_suspend(&course, text_of(&case["text"])).expect("saved progress");
        // The held result had no place in the state it was written from.
        let mut without_held = state.clone();
        without_held.held_quiz = None;
        without_held.all_tracking_reported = false;
        assert_eq!(json!(without_held), case["state"], "{name}");
        if let Some(result) = state.held_quiz {
            held.push((name, result.percent, result.status));
        }
        assert_eq!(
            state.all_tracking_reported,
            name == "all-reported",
            "{name}"
        );
        let again = encode_suspend(&course, &state);
        if again.starts_with(SUSPEND_PREFIX_V4) {
            newest.push(name);
        }
        let read = decode_suspend(&course, &again).expect("own text");
        assert_eq!(json!(read), json!(state), "{name}");
        assert!(Player::resume(&course, state).is_ok(), "{name}");
    }
    assert_eq!(
        held,
        [
            ("everything", 100, CompletionStatus::Passed),
            ("held-completed-no-build", 50, CompletionStatus::Completed),
            ("held-fail", 0, CompletionStatus::Failed),
            ("held-pass", 50, CompletionStatus::Passed),
            ("quizzes-tries", 100, CompletionStatus::Passed),
        ]
    );
    assert_eq!(
        newest,
        ["language", "quizzes-clocks", "quizzes-tries", "visited"]
    );
}

/// Every text there is a fixture of, and the same progress as this version writes it.
fn all_texts() -> Vec<(Course, String)> {
    let mut out = Vec::new();
    for folder in ["saved-progress-0.22.0", "saved-progress-branch"] {
        for case in fixtures(folder) {
            let course = course_of(&case["course"]);
            let text = text_of(&case["text"]).to_owned();
            let state = decode_suspend(&course, &text).expect("saved progress");
            let ours = encode_suspend(&course, &state);
            if ours != text {
                out.push((course.clone(), ours));
            }
            out.push((course, text));
        }
    }
    out
}

/// Read `text`, and go on with it when it is taken.
fn use_text(course: &Course, text: &str) {
    if let Ok(state) = decode_suspend(course, text)
        && let Ok(mut player) = Player::resume(course, state)
    {
        player.handle(&Input::Start);
        player.handle(&Input::Tick { ms: 100 });
        player.handle(&Input::Next);
        let _ = encode_suspend(course, player.state());
    }
}

#[test]
fn damaged_texts_are_refused_or_read_and_never_panic() {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let texts = all_texts();
    let seen: BTreeSet<&str> = texts.iter().map(|(_, text)| &text[..4]).collect();
    assert_eq!(
        seen.into_iter().collect::<Vec<_>>(),
        ["cc2:", "cc3:", "cc4:"]
    );
    for (course, text) in &texts {
        for end in 4..text.len() {
            use_text(course, &text[..end]);
        }
        for at in 4..text.len() {
            let digit = DIGITS
                .iter()
                .position(|d| *d == text.as_bytes()[at])
                .expect("digit");
            for bit in 0..6 {
                let mut bytes = text.clone().into_bytes();
                bytes[at] = DIGITS[digit ^ (1 << bit)];
                use_text(course, &String::from_utf8(bytes).expect("ascii"));
            }
            // A run of high bits makes the longest numbers there are.
            let end = text.len().min(at + 12);
            let huge = format!("{}{}{}", &text[..at], "_".repeat(end - at), &text[end..]);
            use_text(course, &huge);
        }
        for tail in ["A", "AAAA", "____", "_____w8AAAAA"] {
            use_text(course, &format!("{text}{tail}"));
        }
    }
}

#[test]
fn a_format_is_never_taken_for_another() {
    let relabelled = |text: &str, prefix: &str| format!("{prefix}{}", &text[4..]);
    for (course, text) in all_texts() {
        if text.starts_with(SUSPEND_PREFIX_V4) {
            // What 0.22.0 would say if it knew the prefix.
            assert_eq!(
                decode_suspend(&course, &relabelled(&text, SUSPEND_PREFIX_V3)),
                Err(SuspendError::TrailingBytes)
            );
        } else if text.starts_with(SUSPEND_PREFIX_V3) {
            assert!(decode_suspend(&course, &relabelled(&text, SUSPEND_PREFIX_V4)).is_err());
        } else {
            for other in [SUSPEND_PREFIX_V3, SUSPEND_PREFIX_V4] {
                let read = decode_suspend(&course, &relabelled(&text, other));
                assert!(read.is_err(), "{text}");
            }
        }
        assert_eq!(
            decode_suspend(&course, &relabelled(&text, "cc5:")),
            Err(SuspendError::InvalidPrefix)
        );
    }
}
