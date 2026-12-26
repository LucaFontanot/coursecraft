//! M58: what a learner's own settings change while the course plays, and what they do not.

use coursecraft_course::{Course, LearnerPrefs, TextSize};
use serde_json::json;

use crate::{Effect, Input, Player};

/// Object `a` travels 400 points to the right in one second and passes over `b` on its way.
fn course() -> Course {
    let shape = |id: &str, x: f32| {
        json!({ "id": id, "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
            "frame": { "x": x, "y": 100.0, "w": 50.0, "h": 50.0 } })
    };
    let mut moving = shape("a", 100.0);
    moving["motion_paths"] = json!([{ "id": "p", "start_ms": 0, "duration_ms": 1000,
        "easing": "linear", "relative": true, "points": [{ "x": 0.0, "y": 0.0 }, { "x": 400.0, "y": 0.0 }] }]);
    let raw = json!({
        "schema_version": 1, "id": "m58", "title": "Learner",
        "variables": [{ "name": "met", "value": 0 }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
            "id": "s1", "title": "One", "duration_ms": 5000,
            "objects": [moving, shape("b", 300.0)],
            "triggers": [{
                "when": { "event": "objects_intersect", "a": "a", "b": "b" },
                "action": { "action": "set_variable", "variable": "met", "op": "add", "value": 1 } }]
        }] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn x(player: &Player<'_>) -> f32 {
    player.sample_object("a").expect("on screen").offset.0
}

/// The effects of each tenth of a second, and what the triggers left.
fn play(less_motion: bool) -> (Vec<Vec<Effect>>, String) {
    let course = course();
    let mut player = Player::new(&course).expect("player");
    player.set_reduced_motion(less_motion);
    player.handle(&Input::Start);
    let effects = (0..15)
        .map(|_| player.handle(&Input::Tick { ms: 100 }))
        .collect();
    (effects, format!("{:?}", player.variable("met")))
}

#[test]
fn a_path_shows_its_end_at_once_and_the_triggers_keep_their_time() {
    let course = course();
    let mut player = Player::new(&course).expect("player");
    player.handle(&Input::Start);
    player.handle(&Input::Tick { ms: 500 });
    let object = player.current_slide().expect("slide").objects[0].clone();
    assert!((x(&player) - 200.0).abs() < 1.0, "half way");
    player.set_reduced_motion(true);
    assert!((x(&player) - 400.0).abs() < 1.0, "at its end");
    let runtime = player.motion_pose(&object).offset.0;
    assert!((runtime - 200.0).abs() < 1.0, "the runtime is half way");

    let moving = play(false);
    assert_eq!(play(true), moving, "the same effects in the same ticks");
}

#[test]
fn the_learners_look_is_read_back_and_not_saved() {
    let course = course();
    let mut player = Player::new(&course).expect("player");
    player.handle(&Input::Start);
    let before = serde_json::to_string(player.state()).expect("json");
    assert_eq!(
        player.learner_look(),
        LearnerPrefs {
            less_motion: Some(false),
            ..LearnerPrefs::default()
        }
    );
    player.set_learner_look(LearnerPrefs {
        text: TextSize::Largest,
        high_contrast: true,
        less_motion: None,
    });
    let look = player.learner_look();
    assert_eq!((look.text, look.high_contrast), (TextSize::Largest, true));
    assert_eq!(
        serde_json::to_string(player.state()).expect("json"),
        before,
        "no trace in the progress"
    );
}
