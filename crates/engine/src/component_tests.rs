//! Components through the session: one undo step, copies that follow, and what every copying
//! command does with a component's copy.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{ComponentCopy, Object, Slide};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn add(s: &mut Session, slide: &str, id: &str, kind: Json, x: i32) {
    ok(
        s,
        "object.add",
        json!({
            "slide": slide, "id": id, "kind": kind,
            "frame": { "x": x, "y": 100, "w": 100, "h": 50 },
        }),
    );
}

/// `box` and `words` on slide1, made the component `component1`; its first copy is the group
/// returned.
fn with_component() -> (Session, String) {
    let mut s = Session::blank("Components");
    ok(&mut s, "slide.add", json!({ "id": "two", "title": "Two" }));
    add(
        &mut s,
        "slide1",
        "box",
        json!({ "type": "shape", "shape": "rectangle", "fill": "#112233" }),
        100,
    );
    add(
        &mut s,
        "slide1",
        "words",
        json!({ "type": "text", "text": "Hello" }),
        110,
    );
    ok(
        &mut s,
        "trigger.add",
        json!({ "slide": "slide1", "trigger": {
            "when": { "event": "click", "object": "box" },
            "action": { "action": "change_state", "object": "words", "state": "hidden" },
        }}),
    );
    let made = ok(
        &mut s,
        "component.create",
        json!({ "slide": "slide1", "objects": ["box", "words"], "name": "Card" }),
    );
    assert_eq!(made["id"], "component1");
    let group = made["group"].as_str().unwrap().to_owned();
    (s, group)
}

fn slide<'a>(s: &'a Session, id: &str) -> &'a Slide {
    s.course.slide(id).unwrap()
}

fn object<'a>(s: &'a Session, slide_id: &str, id: &str) -> &'a Object {
    slide(s, slide_id).object(id).unwrap().0
}

fn words(s: &Session, slide_id: &str, id: &str) -> String {
    let value = serde_json::to_value(object(s, slide_id, id)).unwrap();
    value["kind"]["text"].as_str().unwrap().to_owned()
}

fn say(s: &mut Session, slide_id: &str, id: &str, text: &str) {
    ok(
        s,
        "text.set",
        json!({ "slide": slide_id, "object": id, "text": text }),
    );
}

#[test]
fn creating_keeps_the_objects_as_the_first_copy_in_one_step() {
    let (mut s, group) = with_component();
    let original = s.course.component("component1").unwrap();
    assert_eq!(original.title, "Card");
    assert_eq!(original.objects.len(), 2);
    assert_eq!(original.triggers.len(), 1);
    assert!(!original.uid.is_empty());
    let first = slide(&s, "slide1");
    assert_eq!(first.component_copies[0].group, group);
    assert!(s.course.component_differences(first, "box").is_empty());
    assert!(s.course.component_differences(first, "words").is_empty());
    s.undo().unwrap();
    assert!(s.course.components.is_empty());
    assert!(slide(&s, "slide1").component_copies.is_empty());
    assert!(object(&s, "slide1", "box").group.is_none());
}

#[test]
fn editing_the_original_changes_the_copies_in_one_undo_step() {
    let (mut s, _) = with_component();
    let put = ok(
        &mut s,
        "component.insert",
        json!({ "component": "component1", "slide": "two", "x": 300, "y": 200 }),
    );
    assert_eq!(put["ids"], json!(["box", "words"]));
    assert!((object(&s, "two", "box").frame.x - 300.0).abs() < 1e-3);
    assert_eq!(slide(&s, "two").triggers.len(), 1);

    say(&mut s, "two", "words", "Mine");
    say(&mut s, "component1", "words", "Everywhere");
    assert_eq!(words(&s, "slide1", "words"), "Everywhere");
    assert_eq!(words(&s, "two", "words"), "Mine");
    s.undo().unwrap();
    assert_eq!(words(&s, "slide1", "words"), "Hello");
    assert_eq!(words(&s, "component1", "words"), "Hello");
    s.redo().unwrap();
    assert_eq!(words(&s, "slide1", "words"), "Everywhere");

    ok(
        &mut s,
        "component.reset",
        json!({ "slide": "two", "group": put["group"], "object": "words", "aspects": ["text"] }),
    );
    assert_eq!(words(&s, "two", "words"), "Everywhere");
}

#[test]
fn a_batch_syncs_after_every_step() {
    let (mut s, _) = with_component();
    s.execute_batch(&[
        (
            "text.set".to_owned(),
            json!({ "slide": "component1", "object": "words", "text": "First" }),
        ),
        (
            "component.insert".to_owned(),
            json!({ "component": "component1", "slide": "two" }),
        ),
        (
            "text.set".to_owned(),
            json!({ "slide": "component1", "object": "words", "text": "Second" }),
        ),
    ])
    .unwrap();
    assert_eq!(words(&s, "slide1", "words"), "Second");
    assert_eq!(words(&s, "two", "words"), "Second");
    s.undo().unwrap();
    assert_eq!(words(&s, "slide1", "words"), "Hello");
    assert!(slide(&s, "two").objects.is_empty());
}

#[test]
fn a_detached_copy_follows_nothing() {
    let (mut s, group) = with_component();
    ok(
        &mut s,
        "component.detach",
        json!({ "slide": "slide1", "group": group }),
    );
    say(&mut s, "component1", "words", "Later");
    assert_eq!(words(&s, "slide1", "words"), "Hello");
    assert_eq!(
        object(&s, "slide1", "words").group.as_deref(),
        Some(group.as_str())
    );
}

#[test]
fn deleting_a_component_keeps_or_deletes_its_copies() {
    let (mut s, _) = with_component();
    ok(
        &mut s,
        "component.delete",
        json!({ "component": "component1" }),
    );
    assert!(s.course.components.is_empty());
    assert_eq!(slide(&s, "slide1").objects.len(), 2);
    assert!(slide(&s, "slide1").component_copies.is_empty());
    s.undo().unwrap();
    ok(
        &mut s,
        "component.delete",
        json!({ "component": "component1", "copies": "delete" }),
    );
    assert!(slide(&s, "slide1").objects.is_empty());
    assert!(slide(&s, "slide1").triggers.is_empty());
    s.undo().unwrap();
    assert_eq!(slide(&s, "slide1").objects.len(), 2);
    assert_eq!(s.course.components.len(), 1);
}

#[test]
fn a_component_cannot_be_placed_in_itself() {
    let (mut s, _) = with_component();
    let before = s.course.clone();
    let e = s
        .execute(
            "component.insert",
            &json!({ "component": "component1", "slide": "component1" }),
        )
        .unwrap_err();
    assert_eq!(e.to_string(), "a component cannot contain itself");
    assert_eq!(s.course, before);
}

#[test]
fn an_edit_of_an_inner_component_reaches_the_outer_copies() {
    let (mut s, _) = with_component();
    add(
        &mut s,
        "two",
        "frame",
        json!({ "type": "shape", "shape": "rectangle", "fill": "#445566" }),
        50,
    );
    let inner = ok(
        &mut s,
        "component.insert",
        json!({ "component": "component1", "slide": "two" }),
    );
    let outer = ok(
        &mut s,
        "component.create",
        json!({ "slide": "two", "objects": ["frame", inner["ids"][0]], "name": "Panel" }),
    );
    let outer = outer["id"].as_str().unwrap().to_owned();
    assert_eq!(slide(&s, &outer).objects.len(), 3);
    assert_eq!(slide(&s, &outer).component_copies.len(), 1);
    assert_eq!(slide(&s, "two").component_copies.len(), 1);
    say(&mut s, "component1", "words", "Deep");
    assert_eq!(words(&s, &outer, "words"), "Deep");
    assert_eq!(words(&s, "two", "words"), "Deep");
}

#[test]
fn duplicating_a_whole_copy_gives_another_copy_and_one_object_a_plain_one() {
    let (mut s, _) = with_component();
    let twin = ok(
        &mut s,
        "object.duplicate",
        json!({ "slide": "slide1", "objects": ["box", "words"] }),
    );
    let twin_words = twin["ids"][1].as_str().unwrap().to_owned();
    ok(
        &mut s,
        "object.duplicate",
        json!({ "slide": "slide1", "objects": ["words"] }),
    );
    assert_eq!(slide(&s, "slide1").component_copies.len(), 2);
    say(&mut s, "component1", "words", "Both");
    assert_eq!(words(&s, "slide1", "words"), "Both");
    assert_eq!(words(&s, "slide1", &twin_words), "Both");
    let plain = slide(&s, "slide1").objects.last().unwrap().id.clone();
    assert_eq!(words(&s, "slide1", &plain), "Hello");
}

#[test]
fn copied_slides_and_pasted_objects_keep_following() {
    let (mut s, _) = with_component();
    let copy = ok(&mut s, "slide.duplicate", json!({ "slide": "slide1" }));
    let copy = copy["id"].as_str().unwrap().to_owned();
    let objects = slide(&s, "slide1").objects.clone();
    ok(
        &mut s,
        "object.paste",
        json!({ "slide": "two", "objects": objects, "source_slide": "slide1" }),
    );
    say(&mut s, "component1", "words", "All");
    for id in [copy.as_str(), "two"] {
        let words_id = slide(&s, id).objects[1].id.clone();
        assert_eq!(words(&s, id, &words_id), "All", "{id}");
    }
}

#[test]
fn a_slide_pasted_into_another_course_brings_its_components_once() {
    let (s, _) = with_component();
    let source = slide(&s, "slide1").clone();
    let components = s.course.components.clone();
    let mut other = Session::blank("Other");
    // The same id there is another component.
    add(
        &mut other,
        "slide1",
        "dot",
        json!({ "type": "shape", "shape": "rectangle", "fill": "#778899" }),
        10,
    );
    ok(
        &mut other,
        "component.create",
        json!({ "slide": "slide1", "objects": ["dot"], "name": "Dot" }),
    );
    let paste = json!({ "slide": source, "components": components });
    let first = ok(&mut other, "slide.paste", paste.clone());
    ok(&mut other, "slide.paste", paste);
    assert_eq!(other.course.components.len(), 2);
    let brought = other.course.components[1].id.clone();
    assert_ne!(brought, "component1");
    say(&mut other, &brought, "words", "There");
    let pasted = first["id"].as_str().unwrap();
    let words_id = slide(&other, pasted).objects[1].id.clone();
    assert_eq!(words(&other, pasted, &words_id), "There");
}

#[test]
fn a_slide_pasted_without_its_component_holds_ordinary_objects() {
    let (s, _) = with_component();
    let mut other = Session::blank("Other");
    let pasted = ok(
        &mut other,
        "slide.paste",
        json!({ "slide": slide(&s, "slide1") }),
    );
    let pasted = pasted["id"].as_str().unwrap();
    assert_eq!(
        slide(&other, pasted).component_copies,
        Vec::<ComponentCopy>::new()
    );
    assert_eq!(slide(&other, pasted).objects.len(), 2);
}

#[test]
fn ungrouping_or_deleting_a_copy_forgets_it() {
    let (mut s, _) = with_component();
    ok(
        &mut s,
        "object.ungroup",
        json!({ "slide": "slide1", "objects": ["box"] }),
    );
    assert!(slide(&s, "slide1").component_copies.is_empty());
    s.undo().unwrap();
    assert_eq!(slide(&s, "slide1").component_copies.len(), 1);
    ok(
        &mut s,
        "object.delete",
        json!({ "slide": "slide1", "objects": ["box", "words"] }),
    );
    assert!(slide(&s, "slide1").component_copies.is_empty());
}

#[test]
fn a_component_of_one_object_and_a_copy_down_to_one_stay_copies() {
    let mut s = Session::blank("One");
    add(
        &mut s,
        "slide1",
        "dot",
        json!({ "type": "text", "text": "One" }),
        10,
    );
    ok(
        &mut s,
        "component.create",
        json!({ "slide": "slide1", "objects": ["dot"], "name": "Dot" }),
    );
    assert_eq!(slide(&s, "slide1").component_copies.len(), 1);
    let (mut s, _) = with_component();
    ok(
        &mut s,
        "object.delete",
        json!({ "slide": "slide1", "object": "box" }),
    );
    say(&mut s, "component1", "words", "Still");
    assert_eq!(words(&s, "slide1", "words"), "Still");
}

#[test]
fn resizing_the_slides_scales_original_and_copies_once() {
    let (mut s, _) = with_component();
    let size = s.course.slide_size;
    ok(
        &mut s,
        "course.set_slide_size",
        json!({ "w": size.w / 2, "h": size.h / 2, "mode": "scale" }),
    );
    let first = slide(&s, "slide1");
    assert!(s.course.component_differences(first, "box").is_empty());
    let original = object(&s, "component1", "box").frame;
    assert!((object(&s, "slide1", "box").frame.x - original.x).abs() < 0.5);
}

#[test]
fn the_wrong_requests_are_refused() {
    let (mut s, group) = with_component();
    for (id, p) in [
        (
            "component.create",
            json!({ "slide": "slide1", "objects": ["box"], "name": " " }),
        ),
        (
            "component.create",
            json!({ "slide": "slide1", "objects": ["box"], "name": "Again" }),
        ),
        (
            "component.insert",
            json!({ "component": "nope", "slide": "two" }),
        ),
        (
            "component.insert",
            json!({ "component": "component1", "slide": "two", "layer": "x" }),
        ),
        (
            "component.insert",
            json!({ "component": "component1", "slide": "two", "x": 1e9 }),
        ),
        (
            "component.delete",
            json!({ "component": "component1", "copies": "some" }),
        ),
        (
            "component.detach",
            json!({ "slide": "slide1", "group": "nope" }),
        ),
        (
            "component.reset",
            json!({ "slide": "slide1", "group": group, "aspects": [] }),
        ),
        (
            "component.reset",
            json!({ "slide": "slide1", "group": group, "object": "nope" }),
        ),
    ] {
        let before = s.course.clone();
        assert!(s.execute(id, &p).is_err(), "{id} {p}");
        assert_eq!(s.course, before);
    }
}
