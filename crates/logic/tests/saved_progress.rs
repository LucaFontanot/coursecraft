//! Progress saved by other versions. `fixtures/saved-progress-0.22.0` was written by that
//! release: courses, what a learner did, what came of it and the saved text, then how it went
//! on from there, some in a changed course. All of it must be the same here, to the byte.

use std::collections::BTreeSet;

use coursecraft_course::Course;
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

/// Every 0.22.0 fixture text plus a generated `cc4:` sample.
fn all_texts() -> Vec<(Course, String)> {
    let mut out = Vec::new();
    for case in fixtures("saved-progress-0.22.0") {
        let course = course_of(&case["course"]);
        let text = text_of(&case["text"]).to_owned();
        let state = decode_suspend(&course, &text).expect("saved progress");
        let ours = encode_suspend(&course, &state);
        if ours != text {
            out.push((course.clone(), ours));
        }
        out.push((course, text));
    }
    let cc4_course = Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "saved-cc4-sample",
            "title": "Sample",
            "build_id": "11111111-1111-4111-8111-111111111111",
            "quiz": { "passing_percent": 50, "attempts": 2, "time_limit_s": 300 },
            "player": { "show_submit": true },
            "scenes": [{
                "id": "sc",
                "title": "Scene",
                "slides": [
                    {
                        "id": "q1", "title": "Q1", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                        "question": {
                            "kind": "multiple_choice", "prompt": "Pick", "points": 10, "time_limit_s": 60,
                            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]
                        }
                    },
                    {
                        "id": "r1", "title": "Results", "duration_ms": 5000,
                        "triggers": [{ "when": { "event": "timeline_starts" }, "action": { "action": "submit_results" } }]
                    }
                ]
            }]
        })
        .to_string(),
    )
    .expect("cc4 sample course");
    let mut player = Player::new(&cc4_course).expect("player");
    player.handle(&Input::Start);
    player.handle(&Input::Tick { ms: 5_000 });
    let open = encode_suspend(&cc4_course, player.state());
    assert!(open.starts_with(SUSPEND_PREFIX_V4));
    out.push((cc4_course.clone(), open));
    player.handle(&Input::SelectChoice { choice: "a".into() });
    player.handle(&Input::Submit);
    player.handle(&Input::Next);
    let done = encode_suspend(&cc4_course, player.state());
    assert!(done.starts_with(SUSPEND_PREFIX_V4));
    out.push((cc4_course, done));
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
