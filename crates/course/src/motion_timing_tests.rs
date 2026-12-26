//! `repeat` and `speed_px_s` of a motion path: run times, limits and storage.

use crate::{Course, MAX_TIMELINE_DURATION_MS, MotionPath, Severity};
use serde_json::{Value as Json, json};

fn path(extra: Json) -> MotionPath {
    let mut value = json!({
        "id": "p", "relative": true, "duration_ms": 2000,
        "points": [{ "x": 0, "y": 0 }, { "x": 300, "y": 400 }]
    });
    for (key, v) in extra.as_object().expect("object") {
        value[key] = v.clone();
    }
    serde_json::from_value(value).expect("path")
}

#[test]
fn a_path_without_the_new_keys_keeps_its_time_and_its_file() {
    let p = path(json!({}));
    assert_eq!((p.leg_ms(), p.pass_ms(), p.run_ms()), (2000, 2000, 2000));
    let stored = serde_json::to_value(&p).expect("json");
    assert!(stored.get("repeat").is_none() && stored.get("speed_px_s").is_none());
}

#[test]
fn repeat_and_speed_set_the_run_time() {
    assert_eq!(path(json!({ "repeat": 3 })).run_ms(), 6000);
    let there_and_back = path(json!({ "repeat": 3, "auto_reverse": true }));
    assert_eq!(there_and_back.run_ms(), 12_000);
    // 500 px at 250 px/s; the duration no longer counts.
    let fast = path(json!({ "speed_px_s": 250, "repeat": 2 }));
    assert_eq!((fast.leg_ms(), fast.run_ms()), (2000, 4000));
}

#[test]
fn hostile_times_stay_bounded() {
    let mut p = path(json!({ "repeat": u32::MAX, "auto_reverse": true }));
    assert_eq!(p.run_ms(), u32::MAX);
    p.repeat = 0;
    assert_eq!(p.run_ms(), 4000, "never less than one pass");
    p.repeat = 1;
    p.auto_reverse = false;
    for speed in [0.0, -5.0, f32::NAN, f32::INFINITY] {
        p.speed_px_s = Some(speed);
        assert_eq!(p.run_ms(), 2000, "{speed}");
    }
    p.speed_px_s = Some(f32::MIN_POSITIVE);
    assert_eq!(p.run_ms(), MAX_TIMELINE_DURATION_MS);
    p.speed_px_s = Some(1e30);
    assert_eq!(p.run_ms(), 1);
    // No length and no numbers.
    p.speed_px_s = Some(100.0);
    p.points[1] = p.points[0];
    assert_eq!(p.run_ms(), 1);
    p.points[1].x = f32::NAN;
    assert_eq!(p.run_ms(), 2000);
}

#[test]
fn the_validator_holds_the_limits() {
    let errors = |extra: Json| {
        let course = Course::from_json(
            &json!({
                "schema_version": 1, "id": "c", "title": "C",
                "slide_size": { "w": 1280, "h": 720 },
                "scenes": [{ "id": "a", "title": "A", "slides": [{
                    "id": "s", "title": "S",
                    "objects": [{
                        "id": "o",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233" },
                        "frame": { "x": 0, "y": 0, "w": 50, "h": 50 },
                        "motion_paths": [path(extra)]
                    }]
                }] }]
            })
            .to_string(),
        )
        .expect("loads");
        course
            .validate()
            .into_iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| i.message)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        errors(json!({ "repeat": 1000, "speed_px_s": 10_000 })),
        Vec::<String>::new()
    );
    for (extra, key) in [
        (json!({ "repeat": 0 }), "repeat"),
        (json!({ "repeat": 1001 }), "repeat"),
        (json!({ "speed_px_s": 0.5 }), "speed_px_s"),
        (json!({ "speed_px_s": 10_001 }), "speed_px_s"),
    ] {
        let found = errors(extra);
        assert!(found.len() == 1 && found[0].contains(key), "{found:?}");
    }
}
