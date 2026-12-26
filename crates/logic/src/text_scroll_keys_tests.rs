//! The keys a focused scrolling text takes from the slide's triggers.

use coursecraft_course::{Course, Value};
use serde_json::json;

use crate::{Input, Player};

#[test]
fn only_up_and_down_belong_to_a_focused_scrolling_text() {
    let keys = [
        "arrow_up",
        "arrow_down",
        "arrow_left",
        "arrow_right",
        "enter",
        "space",
        "k",
    ];
    let triggers: Vec<_> = keys
        .iter()
        .map(|key| {
            json!({
                "when": { "event": "key_pressed", "key": key },
                "action": { "action": "set_variable", "variable": key, "op": "assign", "value": true }
            })
        })
        .collect();
    let variables: Vec<_> = keys
        .iter()
        .map(|key| json!({ "name": key, "value": false }))
        .collect();
    let raw = json!({
        "schema_version": 1, "id": "keys", "title": "Keys", "variables": variables,
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
            "id": "s1", "title": "One", "triggers": triggers,
            "objects": [{
                "id": "t", "frame": { "x": 0, "y": 0, "w": 300, "h": 90 },
                "kind": { "type": "text", "text": "Words", "autofit": "scroll",
                          "style": { "font": "Inter", "size": 20, "color": "#000000" } }
            }]
        }] }]
    });
    let course = Course::from_json(&raw.to_string()).expect("course");
    let mut player = Player::new(&course).expect("player");
    player.handle(&Input::Start);
    player.handle(&Input::FocusChanged {
        object: Some("t".into()),
    });
    for key in keys {
        player.handle(&Input::KeyPressed { key: key.into() });
        let fired = player.variable(key) == Some(&Value::Bool(true));
        assert_eq!(fired, !matches!(key, "arrow_up" | "arrow_down"), "{key}");
    }
}
