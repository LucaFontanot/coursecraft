//! Motion paths that repeat, run at a speed, or move on from where they stopped.

use coursecraft_course::{Course, MotionPath, Rect};
use serde_json::{Value as Json, json};

use crate::{Input, Player, Value, sample_motion_path, timeline_path_pose};

const FRAME: Rect = Rect {
    x: 200.0,
    y: 200.0,
    w: 100.0,
    h: 100.0,
};

/// 100 px to the right in 1000 ms, with `extra` keys.
fn path(extra: Json) -> MotionPath {
    let mut value = json!({
        "id": "p", "relative": true, "duration_ms": 1000, "easing": "linear",
        "points": [{ "x": 0, "y": 0 }, { "x": 100, "y": 0 }]
    });
    for (key, v) in extra.as_object().expect("object") {
        value[key] = v.clone();
    }
    serde_json::from_value(value).expect("path")
}

fn course(path: &MotionPath) -> Course {
    let json = json!({
        "schema_version": 1, "id": "c", "title": "C",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [{ "name": "done", "value": 0.0 }],
        "scenes": [{ "id": "a", "title": "A", "slides": [{
            "id": "s", "title": "S", "duration_ms": 60000,
            "objects": [
                {
                    "id": "o",
                    "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233" },
                    "frame": { "x": 200, "y": 200, "w": 100, "h": 100 },
                    "motion_paths": [path]
                },
                {
                    "id": "go", "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10, "y": 10, "w": 100, "h": 40 }
                }
            ],
            "triggers": [
                {
                    "when": { "event": "click", "object": "go" },
                    "action": { "action": "move_on_path", "object": "o", "path": "p" }
                },
                {
                    "when": { "event": "animation_completes", "object": "o", "path": "p" },
                    "action": {
                        "action": "set_variable", "variable": "done", "op": "add", "value": 1.0
                    }
                }
            ]
        }] }]
    });
    Course::from_json(&json.to_string()).expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    go(&mut player);
    player
}

fn go(player: &mut Player<'_>) {
    player.handle(&Input::Click {
        object: "go".into(),
    });
}

/// Advance by `ms`; the object's horizontal offset and how often the path completed.
fn after(player: &mut Player<'_>, ms: u32) -> (f32, f64) {
    player.handle(&Input::Tick { ms });
    let x = player.sample_object("o").map_or(0.0, |s| s.offset.0);
    let Some(Value::Number(done)) = player.variable("done") else {
        panic!("done is a number")
    };
    (x.round(), *done)
}

#[test]
fn a_repeated_path_starts_each_pass_again_and_completes_once() {
    let c = course(&path(json!({ "repeat": 3 })));
    let mut player = started(&c);
    assert_eq!(after(&mut player, 500), (50.0, 0.0));
    assert_eq!(after(&mut player, 499), (100.0, 0.0));
    assert_eq!(after(&mut player, 1), (0.0, 0.0), "the second pass");
    assert_eq!(after(&mut player, 1250), (25.0, 0.0), "the third pass");
    assert_eq!(after(&mut player, 750), (100.0, 1.0), "rests at the end");
    go(&mut player);
    assert_eq!(
        after(&mut player, 500),
        (100.0, 1.0),
        "stay ignores a start"
    );
}

#[test]
fn a_repeated_round_trip_never_jumps() {
    let p = path(json!({ "repeat": 2, "auto_reverse": true }));
    let x = |ms| sample_motion_path(&p, ms, (0.0, 0.0), FRAME).0;
    for (ms, want) in [
        (0, 0.0),
        (500, 50.0),
        (1000, 100.0),
        (1500, 50.0),
        (2000, 0.0),
        (2500, 50.0),
        (3000, 100.0),
        (3999, 0.1),
        (4000, 0.0),
        (u32::MAX, 0.0),
    ] {
        assert!((x(ms) - want).abs() < 0.01, "{ms}: {}", x(ms));
    }
}

#[test]
fn speed_sets_the_time_from_the_length() {
    let c = course(&path(json!({ "speed_px_s": 50 })));
    let mut player = started(&c);
    assert_eq!(after(&mut player, 1000), (50.0, 0.0));
    assert_eq!(after(&mut player, 1000), (100.0, 1.0));
}

#[test]
fn moving_on_starts_from_where_it_stopped() {
    let c = course(&path(json!({ "restart": "continue" })));
    let mut player = started(&c);
    assert_eq!(after(&mut player, 1000), (100.0, 1.0));
    go(&mut player);
    assert_eq!(after(&mut player, 500), (150.0, 1.0));
    assert_eq!(after(&mut player, 500), (200.0, 2.0));
}

/// Passes of one run start from the same place; only the next run moves on.
#[test]
fn moving_on_with_repeats_adds_one_length_per_run() {
    let c = course(&path(json!({ "restart": "continue", "repeat": 2 })));
    let mut player = started(&c);
    assert_eq!(after(&mut player, 1500), (50.0, 0.0), "the second pass");
    assert_eq!(after(&mut player, 500), (100.0, 1.0));
    go(&mut player);
    assert_eq!(
        after(&mut player, 1000),
        (100.0, 1.0),
        "back where the run began"
    );
    assert_eq!(after(&mut player, 1000), (200.0, 2.0));
}

#[test]
fn huge_counts_and_tiny_paths_stay_finite() {
    // A pass of 1 ms, a closed path, no length at all, and counts no course should hold.
    let closed = json!([{ "x": 0, "y": 0 }, { "x": 90, "y": 0 }, { "x": 0, "y": 0 }]);
    let still = json!([{ "x": 0, "y": 0 }, { "x": 0, "y": 0 }]);
    for extra in [
        json!({ "duration_ms": 1, "repeat": 1000 }),
        json!({ "duration_ms": 0, "repeat": u32::MAX }),
        json!({ "duration_ms": 1, "repeat": u32::MAX, "auto_reverse": true }),
        json!({ "points": closed, "repeat": u32::MAX, "speed_px_s": 1e30 }),
        json!({ "points": still, "repeat": u32::MAX, "speed_px_s": 5 }),
        json!({ "points": still, "repeat": 0, "speed_px_s": 0 }),
    ] {
        let p = path(extra.clone());
        for ms in [0, 1, 999, 1000, 86_400_000, u32::MAX - 1, u32::MAX] {
            let (x, y) = sample_motion_path(&p, ms, (0.0, 0.0), FRAME);
            assert!(
                (0.0..=100.0).contains(&x) && y == 0.0,
                "{extra} at {ms}: {x}"
            );
        }
    }
    let c = course(&path(
        json!({ "points": still, "repeat": 1000, "speed_px_s": 5 }),
    ));
    let mut player = started(&c);
    assert_eq!(after(&mut player, 5000), (0.0, 1.0));
}

#[test]
fn the_editor_timeline_shows_the_same_passes() {
    let p = path(json!({ "repeat": 2, "start_ms": 500 }));
    let x = |ms| {
        timeline_path_pose(std::slice::from_ref(&p), ms, FRAME)
            .offset
            .0
    };
    for (ms, want) in [
        (500, 0.0),
        (1000, 50.0),
        (1750, 25.0),
        (2500, 100.0),
        (9000, 100.0),
    ] {
        assert!((x(ms) - want).abs() < 0.01, "{ms}: {}", x(ms));
    }
}
