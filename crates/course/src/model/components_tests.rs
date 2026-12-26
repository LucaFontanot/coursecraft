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
        triggers: Vec::new(),
        moved: BTreeSet::new(),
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
            triggers: Vec::new(),
            moved: BTreeSet::new(),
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

/// Change an object of a slide through its JSON.
fn edit(course: &mut Course, slide_id: &str, object: &str, change: impl Fn(&mut Json)) {
    let slot = course
        .slide_mut(slide_id)
        .and_then(|s| s.objects.iter_mut().find(|o| o.id == object))
        .expect("object");
    let mut json = serde_json::to_value(&*slot).expect("json");
    change(&mut json);
    *slot = serde_json::from_value(json).expect("object");
}

fn json_of(course: &Course, slide_id: &str, object: &str) -> Json {
    serde_json::to_value(slide(course, slide_id).object(object).expect("object").0).expect("json")
}

fn gradient(kind: &str, first: &str) -> Json {
    let stops = json!([
        {"color": first, "position": 0.0}, {"color": "#FFFFFF", "position": 1.0},
    ]);
    if kind == "linear" {
        json!({"type": "linear", "angle": 90.0, "stops": stops})
    } else {
        json!({"type": kind, "stops": stops})
    }
}

fn trigger(state: &str) -> crate::Trigger {
    serde_json::from_value(json!({
        "when": {"event": "click", "object": "box"},
        "action": {"action": "change_state", "object": "words", "state": state},
    }))
    .expect("trigger")
}

#[test]
fn a_fill_of_its_own_survives_a_gradient_in_the_original() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s2", None, "g2", 0.0);
    set_kind(&mut c, "s1", "box", "fill", "#ABCDEF");
    let before = c.components.clone();
    edit(&mut c, "card", "box", |o| {
        o["kind"]["fill_style"] = gradient("linear", "#101010");
    });
    c.sync_components(&before, false).expect("synced");
    assert_eq!(fill(&c, "s1", "box"), "#ABCDEF");
    assert!(json_of(&c, "s1", "box")["kind"]["fill_style"].is_null());
    assert_eq!(
        json_of(&c, "s2", "box")["kind"]["fill_style"]["type"],
        "linear"
    );

    // A gradient of its own stays when the original's becomes another kind of gradient.
    edit(&mut c, "s2", "box", |o| {
        o["kind"]["fill_style"] = gradient("linear", "#202020");
    });
    let mine = json_of(&c, "s2", "box")["kind"]["fill_style"].clone();
    let before = c.components.clone();
    edit(&mut c, "card", "box", |o| {
        o["kind"]["fill_style"] = gradient("radial", "#303030");
    });
    c.sync_components(&before, false).expect("synced");
    assert_eq!(json_of(&c, "s2", "box")["kind"]["fill_style"], mine);
}

#[test]
fn the_order_follows_only_when_the_original_changed_it_and_the_copy_did_not() {
    let ids = |c: &Course, s: &str| -> Vec<String> {
        slide(c, s).objects.iter().map(|o| o.id.clone()).collect()
    };
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s2", None, "g2", 0.0);
    c.slide_mut("s1").expect("slide").objects.swap(0, 1);
    let before = c.components.clone();
    set_kind(&mut c, "card", "box", "fill", "#445566");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(ids(&c, "s1"), ["words", "box"]);

    let mut extra: crate::Object =
        serde_json::from_value(text("extra", 30.0, "New")).expect("object");
    extra.group = None;
    let before = c.components.clone();
    c.components[0].objects.push(extra);
    c.components[0].objects.swap(0, 1);
    c.sync_components(&before, false).expect("synced");
    assert_eq!(ids(&c, "s2"), ["words", "box", "extra"]);
    let before = c.components.clone();
    c.components[0].objects.swap(0, 1);
    c.slide_mut("s1").expect("slide").objects.swap(0, 2);
    let own = ids(&c, "s1");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(ids(&c, "s1"), own);
    assert_eq!(ids(&c, "s2"), ["box", "words", "extra"]);
}

#[test]
fn a_whole_reset_replaces_an_edited_trigger() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    let s = c.slide_mut("s1").expect("slide");
    // The component's trigger edited, then an own one put in front of it.
    let marks = s.component_marks();
    s.triggers[0] = trigger("normal");
    s.follow_component_edit(&marks);
    let marks = s.component_marks();
    s.triggers.insert(0, trigger("own"));
    s.follow_component_edit(&marks);
    assert_eq!(s.component_copies[0].triggers, [Some(1)]);
    assert!(c.component_triggers_differ(slide(&c, "s1"), "g1"));

    // The edited one is a difference: it stays when the original's changes.
    let before = c.components.clone();
    c.components[0].triggers[0] = trigger("disabled");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(
        slide(&c, "s1").triggers,
        [trigger("own"), trigger("normal")]
    );

    assert!(c.reset_component_copy("s1", "g1", None, &ComponentAspect::ALL));
    assert_eq!(
        slide(&c, "s1").triggers,
        [trigger("own"), trigger("disabled")]
    );
    assert!(!c.component_triggers_differ(slide(&c, "s1"), "g1"));
}

#[test]
fn links_follow_triggers_that_other_copies_gain_and_lose() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s1", None, "g2", 200.0);
    let before = c.components.clone();
    c.components[0].triggers.push(trigger("disabled"));
    c.sync_components(&before, false).expect("synced");
    let s = slide(&c, "s1");
    assert_eq!(s.triggers.len(), 4);
    assert_eq!(s.component_copies[0].triggers, [Some(0), Some(1)]);
    assert_eq!(s.component_copies[1].triggers, [Some(2), Some(3)]);
    let before = c.components.clone();
    c.components[0].triggers.remove(0);
    c.sync_components(&before, false).expect("synced");
    let s = slide(&c, "s1");
    assert_eq!(s.triggers.len(), 2);
    assert_eq!(s.component_copies[0].triggers, [Some(0)]);
    assert_eq!(s.component_copies[1].triggers, [Some(1)]);
}

#[test]
fn a_link_edited_by_hand_never_touches_another_trigger() {
    let mut c = course();
    place(&mut c, "s1", None, "g1", 0.0);
    let other: crate::Trigger = serde_json::from_value(json!({
        "when": {"event": "timeline_starts"}, "action": {"action": "jump_to_slide", "target": "next"},
    }))
    .expect("trigger");
    let s = c.slide_mut("s1").expect("slide");
    s.triggers = vec![other.clone()];
    for link in [Some(0), Some(usize::MAX)] {
        c.slide_mut("s1").expect("slide").component_copies[0].triggers = vec![link];
        let before = c.components.clone();
        c.components[0].triggers.clear();
        c.sync_components(&before, false).expect("synced");
        assert_eq!(slide(&c, "s1").triggers, std::slice::from_ref(&other));
        c.components = before;
    }
}

#[test]
fn states_are_merged_by_name() {
    let state = |name: &str, fill: &str| json!({"name": name, "fill": fill});
    let states = |c: &Course, s: &str| -> Vec<(String, String)> {
        json_of(c, s, "box")["states"]
            .as_array()
            .expect("states")
            .iter()
            .map(|s| {
                let of = |v: &Json| v.as_str().unwrap_or_default().to_owned();
                (of(&s["name"]), of(&s["fill"]))
            })
            .collect()
    };
    let mut c = course();
    edit(&mut c, "card", "box", |o| {
        o["states"] = json!([state("hover", "#111111"), state("down", "#222222")]);
    });
    place(&mut c, "s1", None, "g1", 0.0);
    // The copy changes one state, and gets one of its own.
    edit(&mut c, "s1", "box", |o| {
        o["states"] = json!([
            state("hover", "#AAAAAA"),
            state("down", "#222222"),
            state("mine", "#BBBBBB"),
        ]);
    });
    let before = c.components.clone();
    edit(&mut c, "card", "box", |o| {
        o["states"] = json!([
            state("hover", "#333333"),
            state("visited", "#444444"),
            state("down", "#555555"),
        ]);
    });
    c.sync_components(&before, false).expect("synced");
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    assert_eq!(
        states(&c, "s1"),
        [
            pair("hover", "#AAAAAA"),
            pair("visited", "#444444"),
            pair("down", "#555555"),
            pair("mine", "#BBBBBB"),
        ]
    );
}

#[test]
fn of_two_parts_the_one_left_in_place_says_where_the_copy_is() {
    for moved in ["box", "words"] {
        let mut c = course();
        place(&mut c, "s1", None, "g1", 50.0);
        let s = c.slide_mut("s1").expect("slide");
        let marks = s.component_marks();
        let at = s.objects.iter().position(|o| o.id == moved);
        s.objects[at.expect("part")].frame.y += 90.0;
        s.follow_component_edit(&marks);
        for part in ["box", "words"] {
            assert_eq!(
                !c.component_differences(slide(&c, "s1"), part).is_empty(),
                part == moved,
                "{part} with {moved} moved"
            );
        }
    }
}

fn set_states(c: &mut Course, slide_id: &str, states: &[(&str, &str)]) {
    let states: Vec<Json> = states
        .iter()
        .map(|(name, fill)| json!({"name": name, "fill": fill}))
        .collect();
    edit(c, slide_id, "box", |o| o["states"] = json!(states));
}

fn states(c: &Course, slide_id: &str) -> Vec<(String, String)> {
    json_of(c, slide_id, "box")["states"]
        .as_array()
        .expect("states")
        .iter()
        .map(|s| {
            let of = |v: &Json| v.as_str().unwrap_or_default().to_owned();
            (of(&s["name"]), of(&s["fill"]))
        })
        .collect()
}

/// Click `words`: `box` goes to `state`.
fn to_state(state: &str) -> crate::Trigger {
    serde_json::from_value(json!({
        "when": {"event": "click", "object": "words"},
        "action": {"action": "change_state", "object": "box", "state": state},
    }))
    .expect("trigger")
}

#[test]
fn a_renamed_state_keeps_the_look_of_the_copy() {
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let mut c = course();
    set_states(&mut c, "card", &[("one", "#111111"), ("glow", "#222222")]);
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s2", None, "g2", 0.0);
    // One copy changes the look, the other the name.
    set_states(&mut c, "s1", &[("one", "#111111"), ("glow", "#AAAAAA")]);
    set_states(&mut c, "s2", &[("one", "#111111"), ("mine", "#222222")]);
    let own = to_state("glow");
    c.slide_mut("s1").expect("slide").triggers.push(own);
    let before = c.components.clone();
    set_states(&mut c, "card", &[("one", "#111111"), ("lit", "#333333")]);
    c.sync_components(&before, false).expect("synced");
    assert_eq!(
        states(&c, "s1"),
        [pair("one", "#111111"), pair("lit", "#AAAAAA")]
    );
    assert_eq!(
        states(&c, "s2"),
        [pair("one", "#111111"), pair("mine", "#333333")]
    );
    // The author's own trigger follows the new name.
    assert_eq!(slide(&c, "s1").triggers.last(), Some(&to_state("lit")));
    assert_eq!(errors(&c), Vec::<String>::new());
}

#[test]
fn a_trigger_brings_back_the_state_it_needs_or_takes_the_name_the_copy_gave_it() {
    let mut c = course();
    set_states(&mut c, "card", &[("one", "#111111"), ("glow", "#222222")]);
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s2", None, "g2", 0.0);
    set_states(&mut c, "s1", &[("one", "#111111")]);
    set_states(&mut c, "s2", &[("one", "#111111"), ("mine", "#222222")]);
    let before = c.components.clone();
    c.slide_mut("card")
        .expect("card")
        .triggers
        .push(to_state("glow"));
    c.sync_components(&before, false).expect("synced");
    assert_eq!(states(&c, "s1").len(), 2);
    assert_eq!(states(&c, "s1")[1].0, "glow");
    assert_eq!(slide(&c, "s1").triggers.last(), Some(&to_state("glow")));
    assert_eq!(states(&c, "s2").len(), 2);
    assert_eq!(slide(&c, "s2").triggers.last(), Some(&to_state("mine")));
    assert_eq!(errors(&c), Vec::<String>::new());
    // The other name is no difference of the trigger, which goes on following.
    assert!(!c.component_triggers_differ(slide(&c, "s2"), "g2"));
    let before = c.components.clone();
    let mut disabled = to_state("glow");
    disabled.disabled = true;
    if let Some(t) = c.slide_mut("card").expect("card").triggers.last_mut() {
        *t = disabled;
    }
    c.sync_components(&before, false).expect("synced");
    let last = slide(&c, "s2").triggers.last().expect("trigger");
    assert!(last.disabled);
    assert_eq!(slide(&c, "s2").triggers.len(), 2);
    // A state deleted on the slide stays away when no new trigger names it.
    set_states(&mut c, "s1", &[("glow", "#222222")]);
    let before = c.components.clone();
    set_kind(&mut c, "card", "words", "text", "Changed");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(states(&c, "s1").len(), 1);
}

#[test]
fn a_rename_to_a_name_the_copy_uses_keeps_both_states() {
    let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
    let mut c = course();
    set_states(&mut c, "card", &[("a", "#111111")]);
    c.components[0].triggers.push(to_state("a"));
    place(&mut c, "s1", None, "g1", 0.0);
    set_states(&mut c, "s1", &[("a", "#111111"), ("x", "#AAAAAA")]);
    c.slide_mut("s1")
        .expect("slide")
        .triggers
        .push(to_state("x"));
    let before = c.components.clone();
    set_states(&mut c, "card", &[("x", "#333333")]);
    c.components[0].triggers[1] = to_state("x");
    c.sync_components(&before, false).expect("synced");
    assert_eq!(
        states(&c, "s1"),
        [pair("a", "#333333"), pair("x", "#AAAAAA")]
    );
    assert_eq!(
        slide(&c, "s1").triggers[1..],
        [to_state("a"), to_state("x")]
    );
    assert_eq!(errors(&c), Vec::<String>::new());
}

#[test]
fn a_state_deleted_in_the_original_stays_while_an_own_trigger_names_it() {
    let mut c = course();
    set_states(&mut c, "card", &[("one", "#111111"), ("glow", "#222222")]);
    place(&mut c, "s1", None, "g1", 0.0);
    place(&mut c, "s2", None, "g2", 0.0);
    c.slide_mut("s1")
        .expect("slide")
        .triggers
        .push(to_state("glow"));
    let before = c.components.clone();
    set_states(&mut c, "card", &[("one", "#111111")]);
    c.sync_components(&before, false).expect("synced");
    assert_eq!(states(&c, "s1").len(), 2);
    assert_eq!(states(&c, "s2").len(), 1);
    assert_eq!(errors(&c), Vec::<String>::new());
}

#[test]
fn resetting_the_look_gives_the_triggers_the_name_that_comes_back() {
    let mut c = course();
    set_states(&mut c, "card", &[("one", "#111111"), ("glow", "#222222")]);
    c.components[0].triggers.push(to_state("glow"));
    place(&mut c, "s2", None, "g2", 0.0);
    set_states(&mut c, "s2", &[("one", "#111111"), ("mine", "#AAAAAA")]);
    c.slide_mut("s2").expect("slide").triggers[1] = to_state("mine");
    assert!(c.reset_component_copy("s2", "g2", Some("box"), &[ComponentAspect::Other]));
    assert_eq!(states(&c, "s2")[1], ("glow".into(), "#222222".into()));
    assert_eq!(slide(&c, "s2").triggers[1], to_state("glow"));
    assert!(!c.component_triggers_differ(slide(&c, "s2"), "g2"));
    assert_eq!(errors(&c), Vec::<String>::new());
}

#[test]
fn narration_words_stay_with_the_file_and_caption_tracks_are_merged_by_language() {
    let mut c = course();
    let voice = json!({
        "id": "voice", "name": "voice", "group": "grp",
        "frame": {"x": 0.0, "y": 60.0, "w": 40.0, "h": 40.0},
        "kind": {
            "type": "audio", "src": "one.mp3", "captions": "one.vtt",
            "caption_tracks": [{"src": "it.vtt", "language": "it"}],
            "narration": {"text": "One", "engine": "kokoro"},
        },
    });
    c.components[0]
        .objects
        .push(serde_json::from_value(voice).expect("sound"));
    place(&mut c, "s1", None, "a", 0.0);
    place(&mut c, "s2", None, "b", 0.0);
    let part = |c: &Course, slide_id: &str| -> String {
        slide(c, slide_id).component_copies[0].parts["voice"].clone()
    };
    let (follows, own) = (part(&c, "s1"), part(&c, "s2"));
    edit(&mut c, "s2", &own, |o| {
        o["kind"]["src"] = json!("mine.mp3");
        o["kind"]["narration"]["text"] = json!("Mine");
        o["kind"]["caption_tracks"]
            .as_array_mut()
            .expect("tracks")
            .push(json!({"src": "fr.vtt", "language": "fr"}));
    });
    let before = c.components.clone();
    let mut changed = serde_json::to_value(&c.components[0].objects[2]).expect("json");
    changed["kind"]["src"] = json!("two.mp3");
    changed["kind"]["narration"] = json!({"text": "Two", "engine": "kokoro", "voice": "x"});
    changed["kind"]["caption_tracks"] = json!([
        {"src": "it2.vtt", "language": "it"}, {"src": "de.vtt", "language": "de"}
    ]);
    c.components[0].objects[2] = serde_json::from_value(changed).expect("sound");
    c.sync_components(&before, false).expect("synced");

    let first = json_of(&c, "s1", &follows);
    assert_eq!(first["kind"]["src"], "two.mp3");
    assert_eq!(first["kind"]["narration"]["text"], "Two");
    let second = json_of(&c, "s2", &own);
    assert_eq!(second["kind"]["src"], "mine.mp3");
    assert_eq!(second["kind"]["narration"]["text"], "Mine");
    assert_eq!(second["kind"]["narration"].get("voice"), None);
    let mut files: Vec<&str> = second["kind"]["caption_tracks"]
        .as_array()
        .expect("tracks")
        .iter()
        .filter_map(|track| track["src"].as_str())
        .collect();
    files.sort_unstable();
    assert_eq!(files, ["de.vtt", "fr.vtt", "it2.vtt"]);
}
