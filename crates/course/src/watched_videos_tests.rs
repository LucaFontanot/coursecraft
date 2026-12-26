//! The warning for a video Next waits for that nothing plays.

use serde_json::{Value as Json, json};

use crate::{Course, Severity};

fn warnings(video: Json, triggers: Json, rule: &str) -> usize {
    let mut object = json!({
        "id": "v",
        "kind": { "type": "video", "src": "clip.mp4" },
        "frame": { "x": 0, "y": 0, "w": 320, "h": 180 }
    });
    if let (Some(kind), Some(extra)) = (object["kind"].as_object_mut(), video.as_object()) {
        kind.extend(extra.clone());
    }
    let course = json!({
        "schema_version": 1, "id": "c", "title": "T",
        "player": { "next_requires": { "kind": rule } },
        "scenes": [{ "id": "sc", "title": "S", "slides": [
            { "id": "s1", "title": "One", "objects": [object], "triggers": triggers },
            { "id": "s2", "title": "Two" }
        ] }]
    });
    Course::from_json(&course.to_string())
        .expect("course")
        .validate()
        .iter()
        .filter(|i| i.severity == Severity::Warning && i.message.contains("nothing plays it"))
        .count()
}

fn on_click(action: Json) -> Json {
    json!([{ "when": { "event": "click", "object": "v" }, "action": action }])
}

#[test]
fn a_required_video_nobody_can_start_is_a_warning() {
    let pause = on_click(json!({ "action": "pause_media", "object": "v" }));
    assert_eq!(warnings(json!({}), pause.clone(), "media_ends"), 1);
    // Another rule, autoplay, the control bar or a play trigger: fine.
    assert_eq!(warnings(json!({}), pause.clone(), "nothing"), 0);
    assert_eq!(
        warnings(json!({ "autoplay": true }), pause.clone(), "media_ends"),
        0
    );
    assert_eq!(
        warnings(json!({ "controls": "always" }), pause, "media_ends"),
        0
    );
    let play = on_click(json!({ "action": "play_media", "object": "v" }));
    assert_eq!(warnings(json!({}), play, "media_ends"), 0);
    // Without a click trigger of its own, a click on the video starts it.
    assert_eq!(warnings(json!({}), json!([]), "media_ends"), 0);
}
