//! M57: validation of the variable operations, text conditions, events and actions added there.

use serde_json::{Value as Json, json};

use crate::{Course, Severity, rename_variable, variable_use_counts};

/// A slide with a button, a text entry, a slider, a sound, a layer and one trigger.
fn course_with(when: Json, action: Json, condition: Option<Json>) -> Course {
    let mut trigger = json!({ "when": when, "action": action });
    if let Some(condition) = condition {
        trigger["condition"] = condition;
    }
    let frame = json!({ "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 });
    let raw = json!({
        "schema_version": 1,
        "id": "m57",
        "title": "M57",
        "variables": [
            { "name": "n", "value": 5 },
            { "name": "t", "value": "word" },
            { "name": "b", "value": false }
        ],
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "objects": [
                    { "id": "go", "kind": { "type": "button", "label": "%n:0.00%" }, "frame": frame },
                    { "id": "entry", "kind": { "type": "text_entry", "variable": "t" }, "frame": frame },
                    { "id": "slide-n", "kind": { "type": "slider", "variable": "n", "min": 0, "max": 10 }, "frame": frame },
                    { "id": "sound", "kind": { "type": "audio", "src": "a.mp3" }, "frame": frame }
                ],
                "layers": [{ "id": "l1", "name": "Layer", "duration_ms": 5000 }],
                "triggers": [trigger]
            }]
        }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn click() -> Json {
    json!({ "event": "click", "object": "go" })
}

fn set(variable: &str, op: &str, value: Option<Json>) -> Json {
    let mut action = json!({ "action": "set_variable", "variable": variable, "op": op });
    if let Some(value) = value {
        action["value"] = value;
    }
    action
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| issue.message)
        .collect()
}

fn set_errors(variable: &str, op: &str, value: Option<Json>) -> Vec<String> {
    errors(&course_with(click(), set(variable, op, value), None))
}

#[test]
fn variable_operations_check_their_types_and_values() {
    for (variable, op, value) in [
        ("n", "modulo", Some(json!(3))),
        ("n", "min", Some(json!({ "variable": "n" }))),
        (
            "n",
            "max",
            Some(json!({ "random": { "min": 1, "max": { "variable": "n" } } })),
        ),
        ("n", "round", None),
        ("n", "round", Some(json!(2))),
        ("n", "absolute", None),
        ("t", "append", Some(json!("x"))),
        ("t", "append", Some(json!({ "variable": "b" }))),
    ] {
        let found = set_errors(variable, op, value);
        assert!(found.is_empty(), "{variable} {op}: {found:?}");
    }
    for (variable, op, value, expected) in [
        ("n", "modulo", Some(json!(0)), "divide by zero"),
        ("n", "round", Some(json!(1.5)), "number of decimals"),
        ("n", "round", Some(json!(11)), "number of decimals"),
        ("n", "min", None, "finite number"),
        ("t", "absolute", None, "number variable"),
        ("n", "append", Some(json!("x")), "text variable"),
        ("t", "append", None, "needs a value"),
        (
            "n",
            "assign",
            Some(json!({ "random": { "min": 1, "max": { "variable": "t" } } })),
            "number variables",
        ),
        (
            "n",
            "assign",
            Some(json!({ "random": { "min": { "variable": "gone" }, "max": 3 } })),
            "does not exist",
        ),
    ] {
        let found = set_errors(variable, op, value);
        assert!(
            found.iter().any(|message| message.contains(expected)),
            "{variable} {op}: {found:?}"
        );
    }
}

#[test]
fn text_conditions_only_take_text() {
    let compare = |variable: &str, op: &str| {
        let condition = json!({ "compare": { "variable": variable, "op": op, "value": "w" } });
        errors(&course_with(
            click(),
            set("b", "toggle", None),
            Some(condition),
        ))
    };
    for op in [
        "starts_with",
        "starts_with_ignore_case",
        "ends_with",
        "ends_with_ignore_case",
        "is_empty",
    ] {
        assert!(compare("t", op).is_empty(), "{op}");
        assert!(!compare("n", op).is_empty(), "{op}");
    }
    let no_value = json!({ "compare": { "variable": "t", "op": "is_empty" } });
    let course = course_with(click(), set("b", "toggle", None), Some(no_value));
    assert!(errors(&course).is_empty());
}

#[test]
fn formatted_references_and_random_ends_follow_a_rename() {
    let random = json!({ "random": { "min": 1, "max": { "variable": "n" } } });
    let mut course = course_with(click(), set("n", "assign", Some(random)), None);
    // The slider, the set variable, its random end and the button label.
    assert_eq!(variable_use_counts(&course).get("n"), Some(&4));
    assert_eq!(rename_variable(&mut course, "n", "count"), 4);
    course.variables[0].name = "count".into();
    assert!(errors(&course).is_empty());
    let json = serde_json::to_string(&course).expect("json");
    assert!(json.contains("%count:0.00%"), "{json}");
    assert!(!json.contains("\"variable\":\"n\""), "{json}");
}

fn warnings(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Warning)
        .map(|issue| issue.message)
        .collect()
}

#[test]
fn the_new_events_check_what_they_name() {
    let toggle = || set("b", "toggle", None);
    for (when, silent) in [
        (json!({ "event": "slide_left" }), true),
        (json!({ "event": "focus_gained", "object": "entry" }), true),
        (json!({ "event": "focus_lost", "object": "sound" }), false),
        (json!({ "event": "right_click", "object": "go" }), true),
        (
            json!({ "event": "slider_released", "object": "slide-n" }),
            true,
        ),
        (json!({ "event": "slider_released", "object": "go" }), false),
        (json!({ "event": "media_starts", "object": "sound" }), true),
        (json!({ "event": "media_pauses", "object": "go" }), false),
        (
            json!({ "event": "media_reaches", "object": "sound", "ms": 1500 }),
            true,
        ),
        (
            json!({ "event": "media_reaches", "object": "go", "ms": 1500 }),
            false,
        ),
        (json!({ "event": "layer_shown", "layer": "l1" }), true),
    ] {
        let course = course_with(when.clone(), toggle(), None);
        assert!(errors(&course).is_empty(), "{when}: {:?}", errors(&course));
        let never = warnings(&course).iter().any(|m| m.contains("never fires"));
        assert_eq!(never, !silent, "{when}: {:?}", warnings(&course));
    }
    for when in [
        json!({ "event": "layer_hidden", "layer": "gone" }),
        json!({ "event": "focus_gained", "object": "gone" }),
        json!({ "event": "media_starts", "object": "gone" }),
        json!({ "event": "media_reaches", "object": "gone", "ms": 0 }),
    ] {
        let course = course_with(when.clone(), toggle(), None);
        assert!(!errors(&course).is_empty(), "{when}");
    }
}

#[test]
fn a_slide_left_trigger_that_leaves_again_is_reported() {
    let course = course_with(
        json!({ "event": "slide_left" }),
        json!({ "action": "exit_course" }),
        None,
    );
    assert!(
        warnings(&course)
            .iter()
            .any(|m| m.contains("the action is ignored"))
    );
}

#[test]
fn layers_that_open_and_close_each_other_are_reported() {
    let mut course = course_with(
        json!({ "event": "layer_shown", "layer": "l1" }),
        json!({ "action": "hide_layer", "layer": "l1" }),
        None,
    );
    let looped = |course: &Course| {
        warnings(course)
            .iter()
            .any(|m| m.contains("show and hide layers"))
    };
    assert!(!looped(&course), "hiding it again is one step");
    let back = json!({
        "when": { "event": "layer_hidden", "layer": "l1" },
        "action": { "action": "show_layer", "layer": "l1" }
    });
    course.scenes[0].slides[0]
        .triggers
        .push(serde_json::from_value(back).expect("trigger"));
    assert!(looped(&course));
}

#[test]
fn the_new_actions_check_what_they_name() {
    for (action, warned) in [
        (json!({ "action": "seek_timeline", "ms": 0 }), None),
        (
            json!({ "action": "seek_timeline", "ms": 86_400_000 }),
            Some("past the end"),
        ),
        (json!({ "action": "stop_all_media" }), None),
        (json!({ "action": "reset_object_states" }), None),
        (json!({ "action": "set_focus", "object": "entry" }), None),
        (
            json!({ "action": "set_focus", "object": "sound" }),
            Some("never takes the keyboard focus"),
        ),
    ] {
        let course = course_with(click(), action.clone(), None);
        assert!(errors(&course).is_empty(), "{action}");
        let found = warnings(&course);
        for text in ["past the end", "never takes the keyboard focus"] {
            let has = found.iter().any(|m| m.contains(text));
            assert_eq!(has, warned == Some(text), "{action}: {found:?}");
        }
    }
    for action in [
        json!({ "action": "seek_timeline", "ms": 0, "timeline": { "layer": "gone" } }),
        json!({ "action": "set_focus", "object": "gone" }),
    ] {
        let course = course_with(click(), action.clone(), None);
        assert!(!errors(&course).is_empty(), "{action}");
    }
}

#[test]
fn start_options_need_a_number_variable() {
    let with = |index: usize, options: Json| {
        let mut course = course_with(click(), set("b", "toggle", None), None);
        let var = &mut course.variables[index];
        var.random_start = serde_json::from_value(options["random_start"].clone()).expect("range");
        var.empty_when_zero = options["empty_when_zero"] == json!(true);
        errors(&course)
    };
    let range = json!({ "random_start": { "min": 9, "max": 1 }, "empty_when_zero": true });
    assert!(with(0, range.clone()).is_empty());
    assert_eq!(with(1, range).len(), 2, "text");
    let far = json!({ "random_start": { "min": 0, "max": 1e300 } });
    assert_eq!(with(0, far).len(), 1);
}

#[test]
fn a_visited_condition_names_an_object_on_the_slide() {
    let ask = |object: &str| {
        let condition = json!({ "object_visited": { "object": object } });
        errors(&course_with(
            click(),
            set("b", "toggle", None),
            Some(condition),
        ))
    };
    assert!(ask("go").is_empty());
    assert_eq!(ask("gone").len(), 1);
}

#[test]
fn a_trigger_on_a_player_button_is_checked_against_what_the_slide_shows() {
    let warnings = |button: &str, player: Json| -> Vec<String> {
        let mut c = course_with(
            json!({ "event": "player_button_pressed", "button": button }),
            json!({ "action": "submit_results" }),
            None,
        );
        c.player = serde_json::from_value(player).expect("player");
        c.validate()
            .into_iter()
            .map(|issue| issue.message)
            .filter(|m| m.contains("the trigger never fires"))
            .collect()
    };
    assert!(warnings("next", json!({})).is_empty());
    assert!(warnings("menu", json!({})).is_empty());
    assert_eq!(warnings("submit", json!({})).len(), 1, "no question");
    assert_eq!(warnings("next", json!({ "show_nav": false })).len(), 1);
    assert_eq!(warnings("previous", json!({ "show_bar": false })).len(), 1);
    assert_eq!(warnings("menu", json!({ "show_menu": false })).len(), 1);
}

#[test]
fn a_replaced_next_that_leads_nowhere_is_a_dead_end() {
    let dead_ends = |action: Json, condition: Option<Json>, player: Json| -> usize {
        let mut c = course_with(
            json!({ "event": "player_button_pressed", "button": "next", "replace": true }),
            action,
            condition,
        );
        let mut last = c.scenes[0].slides[0].clone();
        last.id = "s2".to_owned();
        last.triggers.clear();
        c.scenes[0].slides.push(last);
        c.player = serde_json::from_value(player).expect("player");
        c.validate()
            .iter()
            .filter(|issue| issue.message.contains("no trigger on it moves forward"))
            .count()
    };
    let show = || json!({ "action": "show_layer", "layer": "l1" });
    let locked = || json!({ "navigation": "locked" });
    assert_eq!(dead_ends(show(), None, locked()), 1);
    assert_eq!(dead_ends(show(), None, json!({})), 0, "the menu is free");
    let go_on = json!({ "action": "jump_to_slide", "target": "next" });
    assert_eq!(dead_ends(go_on, None, locked()), 0);
    let condition = json!({ "compare": { "variable": "b", "op": "eq", "value": true } });
    assert_eq!(dead_ends(show(), Some(condition), locked()), 0);
}
