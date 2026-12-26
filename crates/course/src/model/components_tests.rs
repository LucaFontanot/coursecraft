//! Components: expansion, following the original, differences and limits.

use serde_json::{Value as Json, json};

use super::components::{ComponentAspect, ComponentError};
use crate::{Course, MAX_COMPONENT_COPY_OBJECTS, Severity, Slide};
use std::collections::BTreeSet;

fn text(id: &str, x: f32, words: &str) -> Json {
    json!({
        "id": id, "name": id, "group": "grp",
        "frame": {"x": x, "y": 10.0, "w": 100.0, "h": 40.0},
        "kind": {"type": "text", "text": words},
    })
}

fn shape(id: &str, x: f32, fill: &str) -> Json {
    json!({
        "id": id, "name": id, "group": "grp",
        "frame": {"x": x, "y": 10.0, "w": 100.0, "h": 40.0},
        "kind": {"type": "shape", "shape": "rectangle", "fill": fill},
    })
}

/// Component `card` (a shape under a text), and two empty slides, `s1` with layer `l1`.
fn course() -> Course {
    let value = json!({
        "schema_version": 1, "id": "c", "title": "T",
        "scenes": [{"id": "sc", "title": "S", "slides": [
            {"id": "s1", "title": "One", "layers": [{"id": "l1", "name": "L", "objects": []}]},
            {"id": "s2", "title": "Two"},
        ]}],
        "components": [{
            "id": "card", "title": "Card",
            "objects": [shape("box", 0.0, "#112233"), text("words", 5.0, "Hello")],
            "triggers": [{
                "when": {"event": "click", "object": "box"},
                "action": {"action": "change_state", "object": "words", "state": "hidden"},
            }],
        }],
    });
    Course::from_json(&value.to_string()).expect("course")
}

fn place(course: &mut Course, slide: &str, layer: Option<&str>, group: &str, dx: f32) {
    course
        .place_component("card", slide, layer, group, (dx, 0.0), &BTreeSet::new())
        .expect("placed");
}

fn slide<'a>(course: &'a Course, id: &str) -> &'a Slide {
    course.slide(id).expect("slide")
}

fn words(course: &Course, slide_id: &str, object: &str) -> String {
    let (o, _) = slide(course, slide_id).object(object).expect("object");
    let value = serde_json::to_value(o).expect("json");
    value["kind"]["text"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

fn fill(course: &Course, slide_id: &str, object: &str) -> String {
    let (o, _) = slide(course, slide_id).object(object).expect("object");
    let value = serde_json::to_value(o).expect("json");
    value["kind"]["fill"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

/// Change one field of an object's kind on a slide.
fn set_kind(course: &mut Course, slide_id: &str, object: &str, key: &str, value: &str) {
    let slot = course
        .slide_mut(slide_id)
        .and_then(|s| s.objects.iter_mut().find(|o| o.id == object))
        .expect("object");
    let mut json = serde_json::to_value(&*slot).expect("json");
    json["kind"][key] = json!(value);
    *slot = serde_json::from_value(json).expect("object");
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| i.message)
        .collect()
}

#[test]
fn components_are_omitted_when_empty_and_round_trip() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 50.0);
    let back = Course::from_json(&c.to_json().expect("json")).expect("course");
    assert_eq!(back, c);
    c.drop_components();
    let text = c.to_json().expect("json");
    assert!(!text.contains("\"component"), "{text}");
}

#[test]
fn a_copy_is_ordinary_objects_with_ids_of_its_own() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 50.0);
    place(&mut c, "s1", None, "g2", 200.0);
    let s = slide(&c, "s1");
    let ids: Vec<&str> = s.objects.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["box", "words", "box_2", "words_2"]);
    assert!((s.objects[0].frame.x - 50.0).abs() < 1e-3);
    assert_eq!(s.objects[2].group.as_deref(), Some("g2"));
    let trigger = serde_json::to_value(&s.triggers[1]).expect("json");
    assert_eq!(trigger["when"]["object"], "box_2");
    assert_eq!(trigger["action"]["object"], "words_2");
    assert_eq!(errors(&c), Vec::<String>::new());
}

#[test]
fn a_copy_on_a_layer_stays_on_it() {
    let mut c = course();
    place(&mut c, "s1", Some("l1"), "g1", 0.0);
    let s = slide(&c, "s1");
    assert!(s.objects.is_empty());
    assert_eq!(s.layers[0].objects.len(), 2);
    assert_eq!(s.layers[0].triggers.len(), 1);
    assert_eq!(
        s.component_copy_layer(&s.component_copies[0]),
        Some(Some("l1".to_owned()))
    );
}

#[test]
fn editing_the_original_changes_every_copy_and_keeps_differences() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 50.0);
    place(&mut c, "s2", None, "g2", 0.0);
    set_kind(&mut c, "s1", "words", "text", "My own words");
    let before = c.components.clone();
    set_kind(&mut c, "card", "words", "text", "Changed");
    set_kind(&mut c, "card", "box", "fill", "#445566");
    let changed = c.sync_components(&before, false).expect("synced");
    assert_eq!(changed, ["s1", "s2"]);
    assert_eq!(words(&c, "s1", "words"), "My own words");
    assert_eq!(words(&c, "s2", "words"), "Changed");
    assert_eq!(fill(&c, "s1", "box"), "#445566");
    assert_eq!(fill(&c, "s2", "box"), "#445566");
}

#[test]
fn a_moved_part_moves_in_the_copies_and_new_parts_arrive_in_place() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 50.0);
    let before = c.components.clone();
    c.components[0].objects[1].frame.x += 20.0;
    let mut extra: crate::Object =
        serde_json::from_value(text("extra", 30.0, "New")).expect("object");
    extra.group = None;
    c.components[0].objects.insert(1, extra);
    c.sync_components(&before, false).expect("synced");
    let s = slide(&c, "s1");
    let ids: Vec<&str> = s.objects.iter().map(|o| o.id.as_str()).collect();
    assert_eq!(ids, ["box", "extra", "words"]);
    assert!((s.objects[2].frame.x - 75.0).abs() < 1e-3);
    assert!((s.objects[1].frame.x - 80.0).abs() < 1e-3);
    assert_eq!(s.objects[1].group.as_deref(), Some("g1"));
}

#[test]
fn a_deleted_part_leaves_the_copies_with_its_triggers() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    let before = c.components.clone();
    c.components[0].objects.remove(1);
    c.components[0].triggers.clear();
    c.sync_components(&before, false).expect("synced");
    let s = slide(&c, "s1");
    assert_eq!(s.objects.len(), 1);
    assert!(s.triggers.is_empty());
    assert_eq!(s.component_copies[0].parts.len(), 1);
}

#[test]
fn a_part_deleted_from_a_copy_stays_deleted_until_reset() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    let s = c.slide_mut("s1").expect("slide");
    s.objects.retain(|o| o.id != "words");
    s.triggers.clear();
    s.prune_component_copies();
    let before = c.components.clone();
    set_kind(&mut c, "card", "words", "text", "Changed");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(slide(&c, "s1").objects.len(), 1);
    assert!(c.reset_component_copy("s1", "g1", None, &ComponentAspect::ALL));
    assert_eq!(words(&c, "s1", "words"), "Changed");
    assert_eq!(slide(&c, "s1").triggers.len(), 1);
}

#[test]
fn differences_are_named_and_undone_one_aspect_at_a_time() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 50.0);
    assert!(c.component_differences(slide(&c, "s1"), "box").is_empty());
    set_kind(&mut c, "s1", "box", "fill", "#ABCDEF");
    let s = c.slide_mut("s1").expect("slide");
    s.objects[0].initial_state = "hidden".to_owned();
    assert_eq!(
        c.component_differences(slide(&c, "s1"), "box"),
        [ComponentAspect::Fill, ComponentAspect::Visibility]
    );
    assert!(c.reset_component_copy("s1", "g1", Some("box"), &[ComponentAspect::Fill]));
    assert_eq!(fill(&c, "s1", "box"), "#112233");
    assert_eq!(
        c.component_differences(slide(&c, "s1"), "box"),
        [ComponentAspect::Visibility]
    );
}

#[test]
fn a_component_inside_another_reaches_the_outer_copies() {
    let mut c = course();
    let outer: Slide = serde_json::from_value(json!({
        "id": "panel", "title": "Panel", "objects": [text("caption", 300.0, "Caption")],
    }))
    .expect("slide");
    c.components.push(outer);
    place(&mut c, "panel", None, "inner", 0.0);
    c.place_component("panel", "s1", None, "g1", (0.0, 0.0), &BTreeSet::new())
        .expect("placed");
    assert_eq!(slide(&c, "s1").objects.len(), 3);
    let before = c.components.clone();
    set_kind(&mut c, "card", "words", "text", "Deep");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(words(&c, "panel", "words"), "Deep");
    assert_eq!(words(&c, "s1", "words"), "Deep");
}

#[test]
fn a_component_never_contains_itself() {
    let mut c = course();
    let place_in = |c: &mut Course, component: &str, into: &str| {
        c.place_component(component, into, None, "g", (0.0, 0.0), &BTreeSet::new())
    };
    assert_eq!(place_in(&mut c, "card", "card"), Err(ComponentError::Loop));
    let mut outer = c.components[0].clone();
    outer.id = "outer".to_owned();
    c.components.push(outer);
    assert!(place_in(&mut c, "card", "outer").is_ok());
    assert_eq!(place_in(&mut c, "outer", "card"), Err(ComponentError::Loop));
    // A file edited by hand is refused, and walking it still ends.
    let record = crate::ComponentCopy {
        group: "x".to_owned(),
        component: "outer".to_owned(),
        parts: std::collections::BTreeMap::new(),
    };
    c.components[0].component_copies.push(record);
    assert!(
        errors(&c)
            .iter()
            .any(|m| m == "a component cannot contain itself")
    );
    let before = c.components.clone();
    set_kind(&mut c, "card", "words", "text", "x");
    assert!(c.sync_components(&before, false).is_ok());
}

#[test]
fn the_copies_together_are_bounded() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    let parts = (0..MAX_COMPONENT_COPY_OBJECTS)
        .map(|i| (format!("p{i}"), String::new()))
        .collect();
    c.scenes[0].slides[1]
        .component_copies
        .push(crate::ComponentCopy {
            group: "big".to_owned(),
            component: "card".to_owned(),
            parts,
        });
    assert_eq!(
        c.place_component("card", "s1", None, "g2", (0.0, 0.0), &BTreeSet::new()),
        Err(ComponentError::TooLarge)
    );
}

#[test]
fn edited_and_deleted_triggers_are_differences() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s2", None, "g2", 0.0);
    c.slide_mut("s1").expect("slide").triggers.clear();
    let before = c.components.clone();
    let edited = json!({
        "when": {"event": "click", "object": "box"},
        "action": {"action": "change_state", "object": "words", "state": "normal"},
    });
    c.components[0].triggers[0] = serde_json::from_value(edited).expect("trigger");
    c.sync_components(&before, false).expect("synced");
    assert!(slide(&c, "s1").triggers.is_empty());
    let followed = serde_json::to_value(&slide(&c, "s2").triggers[0]).expect("json");
    assert_eq!(followed["action"]["state"], "normal");
}

#[test]
fn a_component_that_is_more_than_objects_is_refused() {
    let mut c = course();
    let layer = c.scenes[0].slides[0].layers[0].clone();
    c.components[0].layers.push(layer);
    assert_eq!(errors(&c), ["a component must not have layers"]);
}

#[test]
fn removed_or_unknown_components_leave_the_copy_playable() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    c.components.clear();
    assert!(errors(&c).is_empty());
    assert!(c.component_differences(slide(&c, "s1"), "box").is_empty());
}
