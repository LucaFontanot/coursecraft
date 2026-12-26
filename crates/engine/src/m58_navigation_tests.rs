//! M58: the navigation rules of one slide through the session: setting them, and what
//! copying, deleting, renaming and packing do with the conditions that lock Next and
//! Previous.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Condition, Slide, SlidePlayerOverrides};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn visited(object: &str) -> Json {
    json!({ "object_visited": { "object": object, "is": true } })
}

fn done() -> Json {
    json!({ "compare": { "variable": "done", "op": "eq", "value": true } })
}

fn add_button(s: &mut Session, id: &str) {
    ok(
        s,
        "object.add",
        json!({
            "slide": "slide1", "id": id, "kind": { "type": "button", "label": id },
            "frame": { "x": 100, "y": 100, "w": 100, "h": 50 },
        }),
    );
}

/// `slide1` with the buttons `go` and `other` and the variable `done`; `rules` are set on it.
fn session(rules: Json) -> Session {
    let mut s = Session::blank("Rules");
    add_button(&mut s, "go");
    add_button(&mut s, "other");
    ok(
        &mut s,
        "variable.add",
        json!({ "name": "done", "value": false }),
    );
    set(&mut s, rules);
    s
}

fn set(s: &mut Session, mut rules: Json) {
    rules["slide"] = json!("slide1");
    ok(s, "slide.set_player_overrides", rules);
}

fn slide<'a>(s: &'a Session, id: &str) -> &'a Slide {
    s.course.slide(id).expect("slide")
}

fn rules(s: &Session) -> Option<&SlidePlayerOverrides> {
    slide(s, "slide1").player.as_ref()
}

/// The object the condition that locks Next names.
fn next_names(slide: &Slide) -> Vec<&str> {
    slide
        .player
        .as_ref()
        .and_then(|p| p.next_when.as_ref())
        .map(Condition::objects)
        .unwrap_or_default()
}

#[test]
fn the_rules_are_set_and_taken_away_again() {
    let mut s = session(json!({
        "auto_advance": true, "uncounted": true, "skip_in_review": true,
        "next_when": visited("go"), "previous_when": done()
    }));
    let set_rules = rules(&s).expect("rules").clone();
    assert!(set_rules.auto_advance && set_rules.uncounted && set_rules.skip_in_review);
    assert!(set_rules.next_when.is_some() && set_rules.previous_when.is_some());

    set(&mut s, json!({ "show_menu": false }));
    let kept = rules(&s).expect("rules");
    assert_eq!(
        kept.next_when, set_rules.next_when,
        "what is not named stays"
    );
    assert!(kept.auto_advance);

    set(
        &mut s,
        json!({
            "auto_advance": false, "uncounted": false, "skip_in_review": false,
            "next_when": null, "previous_when": null, "show_menu": null
        }),
    );
    assert_eq!(rules(&s), None, "nothing is left to save");
    s.undo().expect("undo");
    assert_eq!(rules(&s).expect("rules").next_when, set_rules.next_when);
}

#[test]
fn a_condition_that_cannot_be_read_or_names_nothing_is_refused() {
    let mut s = session(json!({ "uncounted": true }));
    let before = s.course.clone();
    for condition in [json!("yes"), json!({ "sometimes": [] }), visited("gone")] {
        let params = json!({ "slide": "slide1", "next_when": condition });
        assert!(s.execute("slide.set_player_overrides", &params).is_err());
        assert_eq!(s.course, before);
    }
}

#[test]
fn the_players_own_keys_are_a_course_setting() {
    let mut s = Session::blank("Keys");
    assert!(s.course.player.keyboard_shortcuts);
    ok(
        &mut s,
        "course.set_player",
        json!({ "keyboard_shortcuts": false }),
    );
    assert!(!s.course.player.keyboard_shortcuts);
    s.undo().expect("undo");
    assert!(s.course.player.keyboard_shortcuts);
}

#[test]
fn a_copied_slide_watches_its_own_objects() {
    let mut s = session(json!({ "next_when": visited("go"), "previous_when": done() }));
    let copy = ok(&mut s, "slide.duplicate", json!({ "slide": "slide1" }));
    let copy = slide(&s, copy["id"].as_str().expect("id")).clone();
    let names = next_names(&copy);
    assert_eq!(names.len(), 1);
    assert!(copy.object(names[0]).is_some(), "{names:?}");
    let own = copy.player.as_ref().expect("rules");
    assert!(
        own.previous_when.is_some(),
        "the variable is the same course's"
    );
}

#[test]
fn a_slide_pasted_into_a_course_without_the_variable_loses_that_lock() {
    let s = session(json!({ "next_when": visited("go"), "previous_when": done() }));
    let mut other = Session::blank("Other");
    let pasted = ok(
        &mut other,
        "slide.paste",
        json!({ "slide": slide(&s, "slide1") }),
    );
    let pasted = slide(&other, pasted["id"].as_str().expect("id"));
    let names = next_names(pasted);
    assert_eq!(names.len(), 1);
    assert!(pasted.object(names[0]).is_some());
    assert_eq!(
        pasted.player.as_ref().expect("rules").previous_when,
        None,
        "it would never open"
    );
}

#[test]
fn a_lock_goes_with_the_object_it_names() {
    let mut s = session(json!({ "next_when": visited("go"), "uncounted": true }));
    ok(
        &mut s,
        "object.delete",
        json!({ "slide": "slide1", "object": "other" }),
    );
    assert_eq!(next_names(slide(&s, "slide1")), ["go"]);
    ok(
        &mut s,
        "object.delete",
        json!({ "slide": "slide1", "object": "go" }),
    );
    let left = rules(&s).expect("rules");
    assert_eq!(left.next_when, None);
    assert!(left.uncounted, "the other rules stay");
    s.undo().expect("undo");
    assert_eq!(next_names(slide(&s, "slide1")), ["go"]);
}

#[test]
fn a_lock_follows_the_name_of_a_state() {
    let mut s = session(json!({}));
    ok(
        &mut s,
        "object.add_state",
        json!({ "slide": "slide1", "object": "go", "state": { "name": "seen", "fill": "#112233" } }),
    );
    set(
        &mut s,
        json!({ "next_when": { "object_state": { "object": "go", "state": "seen", "is": true } } }),
    );
    ok(
        &mut s,
        "object.rename_state",
        json!({ "slide": "slide1", "object": "go", "from": "seen", "to": "read" }),
    );
    let lock = rules(&s).and_then(|p| p.next_when.clone());
    assert_eq!(
        lock,
        Some(Condition::ObjectState {
            object: "go".to_owned(),
            state: "read".to_owned(),
            is: true,
        })
    );
}

#[test]
fn a_variable_a_lock_reads_is_renamed_there_and_cannot_be_deleted() {
    let mut s = session(json!({ "next_when": done() }));
    ok(
        &mut s,
        "variable.rename",
        json!({ "name": "done", "new_name": "finished" }),
    );
    let read: Vec<&str> = slide(&s, "slide1")
        .lock_conditions()
        .flat_map(Condition::variables)
        .collect();
    assert_eq!(read, ["finished"]);
    assert!(
        s.execute("variable.delete", &json!({ "name": "finished" }))
            .is_err()
    );
}

#[test]
fn a_theme_pack_leaves_out_a_lock_on_a_course_variable() {
    let mut s = session(json!({}));
    let mut template = slide(&s, "slide1").clone();
    template.id = "template1".to_owned();
    template.uid.clear();
    template.player = serde_json::from_value(json!({
        "next_when": visited("go"), "previous_when": done()
    }))
    .expect("overrides");
    s.course.templates.push(template);

    let mut choice = crate::PackChoice {
        templates: ["template1".to_owned()].into(),
        ..Default::default()
    };
    choice.description.format_version = 1;
    choice.description.id = "made-up-1".to_owned();
    choice.description.name = "Made up".to_owned();
    let built = crate::build_theme_pack(&s.course, [], &choice).expect("pack");
    let packed = built.pack.course.templates[0]
        .player
        .as_ref()
        .expect("the other lock");
    assert!(packed.next_when.is_some());
    assert_eq!(packed.previous_when, None);
    assert!(format!("{:?}", built.left_out).contains("NextRules"));
    let errors = coursecraft_format::check_theme_pack(&built.pack)
        .into_iter()
        .filter(|i| i.severity == coursecraft_course::Severity::Error)
        .count();
    assert_eq!(errors, 0);
}

#[test]
fn a_lock_goes_with_the_group_it_names_when_the_group_is_taken_apart() {
    let mut s = session(json!({ "uncounted": true }));
    ok(
        &mut s,
        "object.group",
        json!({ "slide": "slide1", "objects": ["go", "other"] }),
    );
    let group = slide(&s, "slide1")
        .object("go")
        .and_then(|(o, _)| o.group.clone())
        .expect("group");
    let slide1 = s.course.slide_mut("slide1").expect("slide");
    if slide1.group(&group).is_none() {
        let record = json!({ "id": group, "interactive": true });
        slide1
            .groups
            .push(serde_json::from_value(record).expect("group record"));
    }
    set(&mut s, json!({ "next_when": visited(&group) }));
    ok(
        &mut s,
        "object.ungroup",
        json!({ "slide": "slide1", "objects": ["go"] }),
    );
    let left = rules(&s).expect("the other rule");
    assert_eq!(left.next_when, None);
    assert!(left.uncounted);
}
