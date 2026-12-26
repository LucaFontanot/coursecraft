//! M58: the author's own player buttons: JSON, checks, the slide map and translation.

use serde_json::{Value as Json, json};

use crate::{Course, CustomButtonPlace, MAX_CUSTOM_BUTTONS, Severity};

fn course(buttons: Json) -> Course {
    let mut raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Buttons",
        "variables": [{ "name": "n", "value": 0 }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000, "objects": [
                { "id": "box", "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
                  "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" } }
            ] },
            { "id": "s2", "title": "Two", "duration_ms": 5000 }
        ] }]
    });
    if !buttons.is_null() {
        raw["player"] = json!({ "buttons": buttons });
    }
    Course::from_json(&raw.to_string()).expect("course")
}

fn jump(slide: &str) -> Json {
    json!({ "action": { "action": "jump_to_slide", "target": { "id": slide } } })
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| issue.message)
        .collect()
}

#[test]
fn a_course_without_buttons_saves_nothing_about_them() {
    let saved = serde_json::to_value(course(Json::Null)).expect("json");
    assert!(saved.pointer("/player/buttons").is_none());
}

#[test]
fn a_button_comes_back_as_it_was_saved() {
    let buttons = json!([
        { "id": "help", "label": "Help", "steps": [jump("s2")] },
        { "id": "more", "label": "More", "place": "tab", "steps": [
            { "action": { "action": "stop_all_media" },
              "condition": { "compare": { "variable": "n", "op": "eq", "value": 1.0 } } }
        ] }
    ]);
    let course = course(buttons);
    assert_eq!(errors(&course), Vec::<String>::new());
    assert_eq!(course.player.buttons[0].place, CustomButtonPlace::Bar);
    assert_eq!(course.player.buttons[1].place, CustomButtonPlace::Tab);
    let text = serde_json::to_string(&course).expect("json");
    assert_eq!(Course::from_json(&text).expect("course"), course);
}

#[test]
fn a_button_cannot_use_what_belongs_to_one_slide() {
    for step in [
        json!({ "action": { "action": "play_media", "object": "box" } }),
        json!({ "action": { "action": "stop_all_media" },
                "condition": { "object_visited": { "object": "box" } } }),
        jump("gone"),
        json!({ "action": { "action": "set_variable", "variable": "gone", "op": "assign", "value": 1 } }),
    ] {
        let course = course(json!([{ "id": "b", "label": "B", "steps": [step] }]));
        assert!(!errors(&course).is_empty(), "{step}");
    }
}

#[test]
fn ids_labels_and_numbers_are_checked() {
    let button = |id: &str, label: &str| json!({ "id": id, "label": label, "steps": [jump("s2")] });
    assert!(!errors(&course(json!([button("b", "B"), button("b", "C")]))).is_empty());
    assert!(!errors(&course(json!([button("b", " ")]))).is_empty());
    let many: Vec<Json> = (0..=MAX_CUSTOM_BUTTONS)
        .map(|n| button(&format!("b{n}"), "B"))
        .collect();
    assert!(!errors(&course(json!(many))).is_empty());
}

#[test]
fn what_a_step_names_can_be_dropped() {
    let mut course = course(json!([
        { "id": "a", "label": "A", "steps": [jump("s2")] },
        { "id": "b", "label": "B", "steps": [jump("s2"), jump("s1")] }
    ]));
    assert_eq!(
        course.drop_custom_button_steps(|step| step.slide() == Some("s2")),
        2
    );
    assert_eq!(course.player.buttons.len(), 1);
    assert_eq!(course.player.buttons[0].id, "b");
    assert_eq!(course.player.buttons[0].steps.len(), 1);
}
