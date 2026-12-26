//! `trigger.edit_many`: many triggers on, off or gone in one undo step.

use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

/// Three variables set on the first slide, one on its layer and one on a master.
fn session() -> Session {
    let mut s = Session::blank("Many");
    ok(&mut s, "variable.add", json!({ "name": "v", "value": 0 }));
    ok(
        &mut s,
        "layer.add",
        json!({ "slide": "slide1", "id": "help" }),
    );
    ok(&mut s, "master.add", json!({}));
    for (slide, layer, value) in [
        ("slide1", None, 1),
        ("slide1", None, 2),
        ("slide1", None, 3),
        ("slide1", Some("help"), 4),
        ("master1", None, 5),
    ] {
        ok(
            &mut s,
            "trigger.add",
            json!({ "slide": slide, "layer": layer, "trigger": trigger(value) }),
        );
    }
    s
}

fn trigger(value: i64) -> Json {
    json!({
        "action": { "action": "set_variable", "variable": "v", "value": value },
        "when": { "event": "timeline_starts" },
    })
}

fn json_of(s: &Session) -> String {
    s.course.to_json().expect("json")
}

fn off(s: &Session, slide: &str, layer: Option<&str>) -> Vec<bool> {
    let slide = s.course.slide(slide).expect("slide");
    let list = match layer {
        Some(id) => &slide.layer(id).expect("layer").triggers,
        None => &slide.triggers,
    };
    list.iter().map(|t| t.disabled).collect()
}

#[test]
fn turns_triggers_off_on_every_kind_of_owner_in_one_step() {
    let mut s = session();
    let before = json_of(&s);
    let steps = s.undo_len();
    let out = ok(
        &mut s,
        "trigger.edit_many",
        json!({ "edit": "disable", "triggers": [
            { "slide": "slide1", "index": 0 },
            { "slide": "slide1", "index": 2 },
            { "slide": "slide1", "layer": "help", "index": 0 },
            { "slide": "master1", "index": 0 },
        ] }),
    );
    assert_eq!(out["changed"], 4);
    assert_eq!(off(&s, "slide1", None), [true, false, true]);
    assert_eq!(off(&s, "slide1", Some("help")), [true]);
    assert_eq!(off(&s, "master1", None), [true]);
    assert_eq!(s.undo_len(), steps + 1);
    ok(
        &mut s,
        "trigger.edit_many",
        json!({ "edit": "enable", "triggers": [{ "slide": "slide1", "index": 0 }] }),
    );
    assert_eq!(off(&s, "slide1", None), [false, false, true]);
    s.undo().expect("undo");
    s.undo().expect("undo");
    assert_eq!(json_of(&s), before);
}

#[test]
fn delete_counts_every_index_in_the_list_as_it_was() {
    let mut s = session();
    let out = ok(
        &mut s,
        "trigger.edit_many",
        json!({ "edit": "delete", "triggers": [
            { "slide": "slide1", "index": 0 },
            { "slide": "slide1", "index": 2 },
            { "slide": "slide1", "index": 0 },
        ] }),
    );
    assert_eq!(out["changed"], 2, "a trigger named twice counts once");
    let left = &s.course.slide("slide1").expect("slide").triggers;
    assert_eq!(left.len(), 1);
    assert_eq!(
        serde_json::to_value(&left[0]).expect("json")["action"]["value"].as_f64(),
        Some(2.0)
    );
}

#[test]
fn one_missing_trigger_changes_nothing() {
    let mut s = session();
    let before = json_of(&s);
    let steps = s.undo_len();
    for bad in [
        json!({ "edit": "delete", "triggers": [
            { "slide": "slide1", "index": 0 }, { "slide": "slide1", "index": 9 } ] }),
        json!({ "edit": "delete", "triggers": [{ "slide": "nowhere", "index": 0 }] }),
        json!({ "edit": "delete", "triggers": [] }),
        json!({ "edit": "explode", "triggers": [{ "slide": "slide1", "index": 0 }] }),
    ] {
        assert!(s.execute("trigger.edit_many", &bad).is_err(), "{bad}");
    }
    assert_eq!(json_of(&s), before);
    assert_eq!(s.undo_len(), steps);
}

#[test]
fn turning_on_what_is_on_makes_no_undo_step() {
    let mut s = session();
    let steps = s.undo_len();
    let out = ok(
        &mut s,
        "trigger.edit_many",
        json!({ "edit": "enable", "triggers": [{ "slide": "slide1", "index": 0 }] }),
    );
    assert_eq!(out["changed"], 0);
    assert_eq!(s.undo_len(), steps);
}
