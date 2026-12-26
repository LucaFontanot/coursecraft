//! M58: the navigation rules of one slide: their JSON, their checks and what keeps them
//! in step with the objects and variables they name.

use serde_json::{Value as Json, json};

use crate::{Condition, Course, PlayerSettings, Severity, SlidePlayerOverrides, rename_variable};

/// Two slides. `first` is the `player` of the first one, `player` that of the course.
fn course(player: &Json, first: &Json, triggers: &Json) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "M58",
        "player": player,
        "variables": [{ "name": "n", "value": 0 }, { "name": "ok", "value": false }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            {
                "id": "s1", "title": "One", "duration_ms": 5000, "player": first,
                "objects": [{
                    "id": "go", "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
                }],
                "triggers": triggers
            },
            { "id": "s2", "title": "Two", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn ok_is(value: bool) -> Json {
    json!({ "compare": { "variable": "ok", "op": "eq", "value": value } })
}

fn visited(object: &str) -> Json {
    json!({ "object_visited": { "object": object } })
}

/// The paths of the issues of `severity` about the slide's player settings.
fn player_issues(course: &Course, severity: Severity) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == severity)
        .map(|issue| issue.path)
        .filter(|path| path.contains("/slides/0/player"))
        .collect()
}

#[test]
fn the_rules_are_left_out_of_the_file_at_their_defaults() {
    let settings = serde_json::to_value(PlayerSettings::default()).expect("json");
    assert_eq!(settings.get("keyboard_shortcuts"), None);
    let overrides = serde_json::to_value(SlidePlayerOverrides::default()).expect("json");
    assert_eq!(overrides, json!({}));
}

#[test]
fn the_rules_survive_a_save() {
    let first = json!({
        "auto_advance": true,
        "next_when": ok_is(true),
        "previous_when": { "object_visited": { "object": "go", "is": true } },
        "uncounted": true,
        "skip_in_review": true
    });
    let c = course(&json!({ "keyboard_shortcuts": false }), &first, &json!([]));
    assert!(!c.player.keyboard_shortcuts);
    let saved = serde_json::to_value(&c).expect("json");
    assert_eq!(saved["player"]["keyboard_shortcuts"], json!(false));
    assert_eq!(saved["scenes"][0]["slides"][0]["player"], first);
    let back: Course = serde_json::from_value(saved).expect("course");
    assert_eq!(back, c);
}

#[test]
fn a_lock_must_name_what_exists() {
    let missing = json!({
        "next_when": visited("gone"),
        "previous_when": { "compare": { "variable": "gone", "op": "eq", "value": 1 } }
    });
    let errors = player_issues(&course(&json!({}), &missing, &json!([])), Severity::Error);
    assert_eq!(errors.len(), 2, "{errors:?}");
    assert!(errors[0].contains("/player/next_when"), "{errors:?}");
    assert!(errors[1].contains("/player/previous_when"), "{errors:?}");

    let fine = json!({ "next_when": visited("go") });
    let errors = player_issues(&course(&json!({}), &fine, &json!([])), Severity::Error);
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn a_lock_follows_the_name_of_its_variable() {
    let mut c = course(&json!({}), &json!({ "next_when": ok_is(true) }), &json!([]));
    assert!(rename_variable(&mut c, "ok", "done") > 0);
    let slide = &c.scenes[0].slides[0];
    let names: Vec<&str> = slide
        .lock_conditions()
        .flat_map(Condition::variables)
        .collect();
    assert_eq!(names, ["done"]);
}

#[test]
fn a_next_that_never_unlocks_is_reported_when_nothing_else_leads_on() {
    let reported = |player: Json, condition: Json, triggers: Json| {
        let c = course(&player, &json!({ "next_when": condition }), &triggers);
        c.validate()
            .iter()
            .any(|issue| issue.message.contains("keeps Next locked"))
    };
    let on_click =
        |action: Json| json!([{ "when": { "event": "click", "object": "go" }, "action": action }]);
    let no_menu = || json!({ "navigation": "locked" });

    assert!(reported(no_menu(), ok_is(true), json!([])));
    let both = json!({ "all": [visited("go"), ok_is(true)] });
    assert!(reported(no_menu(), both, json!([])));

    assert!(
        !reported(json!({}), ok_is(true), json!([])),
        "the menu is free"
    );
    assert!(
        !reported(no_menu(), ok_is(false), json!([])),
        "it holds from the start"
    );
    let either = json!({ "any": [visited("go"), ok_is(true)] });
    assert!(!reported(no_menu(), either, json!([])));
    let set = json!({ "action": "set_variable", "variable": "ok", "op": "assign", "value": true });
    assert!(!reported(no_menu(), ok_is(true), on_click(set)));
    let jump = json!({ "action": "jump_to_slide", "target": "next" });
    assert!(!reported(no_menu(), ok_is(true), on_click(jump)));
}

#[test]
fn a_slide_without_next_menu_or_trigger_is_a_dead_end_unless_it_goes_on_by_itself() {
    let dead_end = |player: Json, first: Json| {
        course(&player, &first, &json!([]))
            .validate()
            .iter()
            .any(|issue| issue.path.ends_with("/slides/0/player/show_nav"))
    };
    let bare = || json!({ "show_nav": false, "show_menu": false });
    assert!(dead_end(bare(), json!({})));
    assert!(!dead_end(bare(), json!({ "auto_advance": true })));
    assert!(
        !dead_end(json!({ "show_nav": false }), json!({})),
        "the menu is free"
    );
}

#[test]
fn a_lock_goes_with_what_it_names_and_leaves_the_other_rules() {
    let first = json!({ "next_when": visited("go"), "previous_when": ok_is(true) });
    let mut c = course(&json!({}), &first, &json!([]));
    let slide = &mut c.scenes[0].slides[0];
    assert!(!slide.drop_lock_conditions(|_, _| false));
    assert!(slide.drop_lock_conditions(|_, condition| condition.objects().contains(&"go")));
    let rules = slide.player.as_ref().expect("the other lock");
    assert_eq!(rules.next_when, None);
    assert!(rules.previous_when.is_some());
    assert!(slide.drop_lock_conditions(|held, condition| condition.reads_course_variable(held)));
    assert_eq!(slide.player, None, "nothing is left of the overrides");
}

#[test]
fn a_lock_on_a_state_that_nothing_sets_is_reported() {
    let state = json!({ "object_state": { "object": "go", "state": "seen", "is": true } });
    let build = |triggers: Json| {
        let mut c = course(
            &json!({ "navigation": "locked" }),
            &json!({ "next_when": state }),
            &triggers,
        );
        c.scenes[0].slides[0].objects[0].states =
            serde_json::from_value(json!([{ "name": "seen", "fill": "#112233" }])).expect("states");
        c.validate()
            .into_iter()
            .filter(|issue| issue.path.ends_with("/slides/0/player/next_when"))
            .collect::<Vec<_>>()
    };
    let reported = build(json!([]));
    assert_eq!(reported.len(), 2, "the state, and no way on: {reported:?}");
    assert!(reported.iter().all(|i| i.severity == Severity::Warning));
    let sets = json!([{
        "when": { "event": "timeline_ends" },
        "action": { "action": "change_state", "object": "go", "state": "seen" }
    }]);
    assert!(build(sets).is_empty());
}
