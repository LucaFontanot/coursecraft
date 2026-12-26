//! Motion path commands: ready-made shapes, loop, speed and moving on.

use crate::{EngineError, Session};
use coursecraft_course::{MotionPath, MotionPreset};
use serde_json::{Value as Json, json};

fn session() -> (Session, String) {
    let mut s = Session::blank("Paths");
    let id = s
        .execute(
            "object.add",
            &json!({
                "slide": "slide1",
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233" },
                "frame": { "x": 300, "y": 200, "w": 100, "h": 50 }
            }),
        )
        .expect("object")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    (s, id)
}

/// Run `object.<verb>_motion_path` on the object with `extra` parameters.
fn run(s: &mut Session, object: &str, verb: &str, extra: Json) -> crate::Result<Json> {
    let mut params = json!({ "slide": "slide1", "object": object });
    if verb == "update" {
        params["path"] = json!("path1");
    }
    for (key, value) in extra.as_object().expect("object") {
        params[key] = value.clone();
    }
    s.execute(&format!("object.{verb}_motion_path"), &params)
}

fn paths(s: &Session, object: &str) -> Vec<MotionPath> {
    s.course
        .slide("slide1")
        .and_then(|slide| slide.object(object))
        .map(|(o, _)| o.motion_paths.clone())
        .expect("object")
}

#[test]
fn every_preset_adds_a_valid_path() {
    let (mut s, id) = session();
    for preset in MotionPreset::ALL {
        run(
            &mut s,
            &id,
            "add",
            json!({ "preset": preset, "size": 120.0 }),
        )
        .expect("preset");
        let path = paths(&s, &id).pop().expect("path");
        let shape = preset.shape(120.0);
        assert_eq!(
            (path.points, path.controls),
            (shape.points, shape.controls),
            "{preset:?}"
        );
        assert!(path.relative);
    }
    assert!(s.is_playable());
}

#[test]
fn a_preset_replaces_a_paths_shape_and_undoes() {
    let (mut s, id) = session();
    run(
        &mut s,
        &id,
        "add",
        json!({
            "points": [{ "x": 1, "y": 2 }, { "x": 3, "y": 4 }],
            "relative": false, "duration_ms": 2500
        }),
    )
    .expect("add");
    let before = s.course.to_json().expect("json");
    run(&mut s, &id, "update", json!({ "preset": "star" })).expect("star");
    let path = paths(&s, &id).remove(0);
    assert_eq!(path.points.len(), 11);
    assert!(path.relative);
    assert_eq!(path.duration_ms, 2500, "only the shape changes");
    s.undo().expect("undo");
    assert_eq!(s.course.to_json().expect("json"), before);
}

#[test]
fn odd_preset_parameters_are_refused() {
    let (mut s, id) = session();
    let before = s.course.to_json().expect("json");
    for extra in [
        json!({ "preset": "nonsense" }),
        json!({ "preset": "arc", "size": 0 }),
        json!({ "preset": "arc", "size": 1e30 }),
        json!({ "size": 100 }),
        json!({ "preset": "arc", "relative": false }),
        json!({ "preset": "arc", "points": [{ "x": 0, "y": 0 }, { "x": 1, "y": 1 }] }),
    ] {
        let err = run(&mut s, &id, "add", extra.clone()).expect_err("refused");
        assert!(
            matches!(err, EngineError::BadParams { .. }),
            "{extra}: {err:?}"
        );
    }
    assert_eq!(s.course.to_json().expect("json"), before);
}

#[test]
fn repeat_and_speed_are_set_cleared_and_undone() {
    let (mut s, id) = session();
    run(&mut s, &id, "add", json!({ "repeat": 4, "speed_px_s": 80 })).expect("add");
    let path = paths(&s, &id).remove(0);
    assert_eq!((path.repeat, path.speed_px_s), (4, Some(80.0)));
    let before = s.course.to_json().expect("json");
    // A duration takes over from the speed; `null` clears it too.
    run(&mut s, &id, "update", json!({ "duration_ms": 900 })).expect("duration");
    let path = paths(&s, &id).remove(0);
    assert_eq!(
        (path.duration_ms, path.speed_px_s, path.repeat),
        (900, None, 4)
    );
    s.undo().expect("undo");
    assert_eq!(s.course.to_json().expect("json"), before);
    run(&mut s, &id, "update", json!({ "easing": "linear" })).expect("easing");
    assert_eq!(paths(&s, &id)[0].speed_px_s, Some(80.0), "left alone");
    run(&mut s, &id, "update", json!({ "speed_px_s": null })).expect("null");
    assert_eq!(paths(&s, &id)[0].speed_px_s, None);
    for bad in [
        json!({ "repeat": 0 }),
        json!({ "repeat": 1001 }),
        json!({ "speed_px_s": 0 }),
        json!({ "speed_px_s": 1e9 }),
    ] {
        let err = run(&mut s, &id, "update", bad.clone()).expect_err("refused");
        assert!(
            matches!(err, EngineError::BadParams { .. }),
            "{bad}: {err:?}"
        );
    }
}
