//! The M60 effects in the model: defaults stay out of the file, limits hold on load.

use crate::{Course, MAX_SHADOWS_PER_OBJECT, Severity};
use serde_json::{Value, json};

fn course_with(extra: Value) -> Course {
    let mut object = json!({
        "id": "o",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 50 }
    });
    if let Some(map) = extra.as_object() {
        for (key, value) in map {
            object[key] = value.clone();
        }
    }
    let text = json!({
        "schema_version": 1, "id": "c-m60", "title": "M60",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [{
            "id": "slide1", "title": "Slide", "background": "#FFFFFF", "duration_ms": 3000,
            "objects": [object]
        }] }]
    });
    Course::from_json(&text.to_string()).expect("loads")
}

fn object(course: &Course) -> &crate::Object {
    course
        .slide("slide1")
        .and_then(|slide| slide.object("o"))
        .expect("object")
        .0
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.message)
        .collect()
}

#[test]
fn one_plain_shadow_saves_as_it_always_did() {
    let plain = json!({ "color": "#00000080", "offset_x": 2.0, "offset_y": 4.0, "blur": 8.0 });
    let course = course_with(json!({ "shadow": plain }));
    let saved = serde_json::to_value(object(&course).shadow.as_ref()).expect("saves");
    assert_eq!(saved, plain);
}

#[test]
fn several_shadows_round_trip_and_the_extra_ones_are_dropped() {
    let more: Vec<Value> = (0..20)
        .map(|i| json!({ "color": "#FF0000", "offset_x": i, "blur": 1e9, "inner": i == 0 }))
        .collect();
    let course = course_with(json!({
        "shadow": { "color": "#000000", "inner": true, "more": more }
    }));
    let shadow = object(&course).shadow.clone().expect("shadow");
    assert!(shadow.inner);
    assert_eq!(shadow.layers().len(), MAX_SHADOWS_PER_OBJECT);
    assert_eq!(shadow.more.len(), MAX_SHADOWS_PER_OBJECT - 1);
    assert!(shadow.more[0].inner && !shadow.more[1].inner);
    assert_eq!(shadow.more[0].blur, 100.0, "clamped like the first one");
    assert!(errors(&course).is_empty(), "{:?}", errors(&course));
    let again = Course::from_json(&course.to_json().expect("saves")).expect("reloads");
    assert_eq!(again, course);
}

#[test]
fn a_bad_colour_in_a_further_shadow_is_reported() {
    let course = course_with(json!({
        "shadow": { "color": "#000000", "more": [{ "color": "nope" }] }
    }));
    assert!(
        errors(&course).iter().any(|m| m.contains("nope")),
        "{:?}",
        errors(&course)
    );
}
