//! M57: when the events that follow an input stay silent: media that did not change, times
//! a seek passed over, and an answer review.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Course, ObjectKind};
use serde_json::{Value as Json, json};

use crate::m57_event_tests::{course, n, started};
use crate::{Effect, Input, Player};

fn on_click(action: Json) -> Json {
    json!({ "when": { "event": "click", "object": "go" }, "action": action })
}

fn click(player: &mut Player<'_>) -> Vec<Effect> {
    player.handle(&Input::Click {
        object: "go".into(),
    })
}

fn time(player: &mut Player<'_>, object: &str, at_ms: f64) {
    player.handle(&Input::MediaTime {
        object: object.into(),
        at_ms,
        since_ms: None,
        duration_ms: None,
    });
}

/// Make the sound and the video start with the timeline, at `start_ms`.
fn autoplay(course: &mut Course, start_ms: u32) {
    for object in &mut course.scenes[0].slides[0].objects {
        match &mut object.kind {
            ObjectKind::Audio { autoplay, .. } | ObjectKind::Video { autoplay, .. } => {
                *autoplay = true;
                object.timing.start_ms = start_ms;
            }
            _ => {}
        }
    }
}

fn reaches(object: &str) -> (Json, i32) {
    (
        json!({ "event": "media_reaches", "object": object, "ms": 1500 }),
        1,
    )
}

#[test]
fn a_seek_over_a_media_time_does_not_fire_it() {
    for object in ["sound", "film"] {
        let mut c = course(
            &[reaches(object)],
            &[
                on_click(json!({ "action": "seek_timeline", "ms": 3000 })),
                json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "seek_timeline", "ms": 1000 } }),
            ],
        );
        autoplay(&mut c, 0);
        let mut p = started(&c);
        click(&mut p);
        time(&mut p, object, 3010.0);
        assert_eq!(n(&p), 0.0, "{object}");
        p.handle(&Input::RightClick {
            object: "go".into(),
        });
        time(&mut p, object, 1010.0);
        time(&mut p, object, 1600.0);
        assert_eq!(n(&p), 1.0, "{object}: a seek back arms it again");
    }
}

#[test]
fn a_clip_that_starts_part_way_has_passed_the_times_before() {
    for object in ["sound", "film"] {
        let mut c = course(&[reaches(object)], &[]);
        autoplay(&mut c, 100);
        let mut p = started(&c);
        p.handle(&Input::Tick { ms: 3000 });
        time(&mut p, object, 2950.0);
        assert_eq!(n(&p), 0.0, "{object}");
    }
}

#[test]
fn a_time_in_the_frame_that_starts_the_clip_fires() {
    for object in ["sound", "film"] {
        let event = json!({ "event": "media_reaches", "object": object, "ms": 0 });
        let mut c = course(&[(event, 1)], &[]);
        autoplay(&mut c, 100);
        let mut p = started(&c);
        p.handle(&Input::Tick { ms: 116 });
        time(&mut p, object, 20.0);
        assert_eq!(n(&p), 1.0, "{object}");
        time(&mut p, object, 40.0);
        assert_eq!(n(&p), 1.0, "{object}: once");
    }
}

#[test]
fn media_that_does_not_change_fires_nothing() {
    let c = course(
        &[
            (json!({ "event": "media_starts", "object": "sound" }), 1),
            (json!({ "event": "media_pauses", "object": "sound" }), 10),
        ],
        &[
            on_click(json!({ "action": "pause_media", "object": "sound" })),
            json!({ "when": { "event": "right_click", "object": "go" }, "action": { "action": "play_media", "object": "sound" } }),
            // Each start plays it again, which is not a new start.
            json!({ "when": { "event": "media_starts", "object": "sound" }, "action": { "action": "play_media", "object": "sound" } }),
        ],
    );
    let mut p = started(&c);
    click(&mut p);
    assert_eq!(n(&p), 0.0, "it did not play");
    let play = Input::RightClick {
        object: "go".into(),
    };
    let effects = p.handle(&play);
    assert!(!effects.iter().any(|e| matches!(e, Effect::Warning { .. })));
    assert_eq!(n(&p), 1.0);
    p.handle(&play);
    assert_eq!(n(&p), 1.0, "it plays already");
    click(&mut p);
    assert_eq!(n(&p), 11.0);
    click(&mut p);
    assert_eq!(n(&p), 11.0, "it is paused already");
    p.handle(&play);
    p.handle(&Input::MediaEnded {
        object: "sound".into(),
        since_ms: None,
        duration_ms: None,
    });
    p.handle(&play);
    assert_eq!(n(&p), 13.0, "a play after the end is a start");
}

#[test]
fn a_time_near_the_end_of_a_round_is_not_lost() {
    let mut c = course(
        &[reaches("sound")],
        &[on_click(
            json!({ "action": "play_media", "object": "sound" }),
        )],
    );
    for object in &mut c.scenes[0].slides[0].objects {
        if let ObjectKind::Audio { loop_playback, .. } = &mut object.kind {
            *loop_playback = true;
        }
    }
    let mut p = started(&c);
    click(&mut p);
    for round in [1.0, 2.0] {
        time(&mut p, "sound", 1400.0);
        assert_eq!(n(&p), round - 1.0);
        p.handle(&Input::MediaEnded {
            object: "sound".into(),
            since_ms: None,
            duration_ms: None,
        });
        assert_eq!(n(&p), round);
    }
}

/// A question slide `q`, then `end`, whose button reviews and whose right click retries.
/// Leaving `q` adds 1 to `n`, leaving `end` adds 10.
fn quiz() -> Course {
    let left = |amount: i32| {
        json!({
            "when": { "event": "slide_left" },
            "action": { "action": "set_variable", "variable": "n", "op": "add", "value": amount }
        })
    };
    let raw = json!({
        "schema_version": 1,
        "id": "m57-quiz",
        "title": "Quiz",
        "variables": [{ "name": "n", "value": 0 }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            {
                "id": "q", "title": "Question", "duration_ms": 5000,
                "player": { "show_submit": true },
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Which?",
                    "choices": [
                        { "id": "a", "text": "A", "correct": true },
                        { "id": "b", "text": "B" }
                    ]
                },
                "triggers": [left(1)]
            },
            {
                "id": "end", "title": "End", "duration_ms": 5000,
                "objects": [{
                    "id": "go",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
                }],
                "triggers": [
                    left(10),
                    on_click(json!({ "action": "review_quiz" })),
                    { "when": { "event": "right_click", "object": "go" }, "action": { "action": "retry_quiz" } }
                ]
            }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

/// The quiz answered, with the learner on its last slide.
fn at_the_end(course: &Course) -> Player<'_> {
    let mut p = started(course);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    p.handle(&Input::Submit);
    p.handle(&Input::Next);
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("end"));
    assert_eq!(n(&p), 1.0);
    p
}

#[test]
fn the_way_out_of_a_review_leaves_no_slide() {
    let c = quiz();
    let mut p = at_the_end(&c);
    let effects = click(&mut p);
    assert!(p.is_reviewing(), "{effects:?} {:?}", p.state().answers);
    p.handle(&Input::Next);
    assert!(!p.is_reviewing());
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("end"));
    assert_eq!(n(&p), 1.0);
}

#[test]
fn a_retry_leaves_the_slide_it_started_on() {
    let c = quiz();
    let mut p = at_the_end(&c);
    p.handle(&Input::RightClick {
        object: "go".into(),
    });
    assert_eq!(p.current_slide().map(|s| s.id.as_str()), Some("q"));
    assert_eq!(n(&p), 11.0);
}
