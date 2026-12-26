//! Trigger actions with options of their own: how they are checked, saved and worded.

use serde_json::{Value as Json, json};

use crate::{Course, Severity, Trigger, trigger_sentence};

/// A slide with a button, a cue at 1500 ms and a layer whose cue is at 700 ms. `base` are the
/// slide's triggers and `on_layer` those of the layer.
fn course(base: &[Json], on_layer: &[Json]) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "options",
        "title": "Options",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "cue_points": [{ "id": "q1", "name": "Chorus", "at_ms": 1500 }],
                "objects": [{
                    "id": "go",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
                }],
                "layers": [{
                    "id": "l1",
                    "name": "Help",
                    "duration_ms": 2000,
                    "cue_points": [{ "id": "q2", "name": "Tip", "at_ms": 700 }],
                    "triggers": on_layer
                }],
                "triggers": base
            }]
        }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn on_click(action: Json) -> Json {
    json!({ "when": { "event": "click", "object": "go" }, "action": action })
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
fn a_seek_names_a_cue_of_its_own_timeline() {
    let good = |base: &[Json], layer: &[Json]| errors(&course(base, layer)).is_empty();
    let seek = |extra: Json| {
        let mut action = json!({ "action": "seek_timeline", "ms": 0 });
        for (key, value) in extra.as_object().expect("object") {
            action[key] = value.clone();
        }
        on_click(action)
    };
    assert!(good(&[seek(json!({ "cue": "q1" }))], &[]));
    assert!(good(&[seek(json!({ "end": true }))], &[]));
    assert!(good(
        &[seek(json!({ "cue": "q2", "timeline": { "layer": "l1" } }))],
        &[]
    ));
    // On a layer, no `timeline` is the layer's own.
    assert!(good(&[], &[seek(json!({ "cue": "q2" }))]));
    assert!(good(
        &[],
        &[seek(json!({ "cue": "q1", "timeline": "slide" }))]
    ));

    assert!(!good(&[seek(json!({ "cue": "gone" }))], &[]));
    assert!(!good(&[seek(json!({ "cue": "q2" }))], &[]));
    assert!(!good(&[], &[seek(json!({ "cue": "q1" }))]));
    assert!(!good(&[seek(json!({ "cue": "q1", "end": true }))], &[]));
}

#[test]
fn a_plain_seek_saves_as_before() {
    let old = json!({ "action": "seek_timeline", "ms": 1500, "timeline": "slide" });
    let trigger: Trigger = serde_json::from_value(on_click(old.clone())).expect("trigger");
    let saved = serde_json::to_value(&trigger).expect("json");
    assert_eq!(saved["action"], old);
}

#[test]
fn a_seek_says_the_cue_by_name() {
    for (extra, expected) in [
        (json!({ "cue": "q1" }), "Move timeline to cue \"Chorus\""),
        (json!({ "end": true }), "Move timeline to its end"),
        (
            json!({ "cue": "q2", "timeline": { "layer": "l1" } }),
            "Move the timeline of layer Help to cue \"Tip\"",
        ),
        (
            json!({ "end": true, "timeline": "slide" }),
            "Move slide timeline to its end",
        ),
    ] {
        let mut action = json!({ "action": "seek_timeline", "ms": 0 });
        for (key, value) in extra.as_object().expect("object") {
            action[key] = value.clone();
        }
        let course = course(&[on_click(action)], &[]);
        let slide = course.slide("s1").expect("slide");
        let text = trigger_sentence(&course, slide, &slide.triggers[0]);
        assert!(text.starts_with(expected), "{text}");
    }
}

#[test]
fn show_layer_says_what_happens_to_the_others() {
    let plain = json!({ "action": "show_layer", "layer": "l1" });
    let trigger: Trigger = serde_json::from_value(on_click(plain.clone())).expect("trigger");
    assert_eq!(
        serde_json::to_value(&trigger).expect("json")["action"],
        plain
    );
    for (others, expected) in [
        ("hide", "Show layer Help and hide the other layers"),
        ("keep", "Show layer Help and keep the other layers"),
    ] {
        let action = json!({ "action": "show_layer", "layer": "l1", "others": others });
        let course = course(&[on_click(action)], &[]);
        assert!(errors(&course).is_empty());
        let slide = course.slide("s1").expect("slide");
        let text = trigger_sentence(&course, slide, &slide.triggers[0]);
        assert!(text.starts_with(expected), "{text}");
    }
}

#[test]
fn open_file_names_a_file_of_the_resources() {
    let mut course = course(
        &[on_click(
            json!({ "action": "open_file", "resource": "guide" }),
        )],
        &[],
    );
    assert_eq!(errors(&course), ["resource \"guide\" does not exist"]);
    course.resources.push(
        serde_json::from_value(json!({
            "id": "guide", "title": "The guide", "target": { "kind": "file", "src": "docs/guide.pdf" }
        }))
        .expect("resource"),
    );
    assert!(errors(&course).is_empty(), "{:?}", errors(&course));
    let slide = course.slide("s1").expect("slide");
    let text = trigger_sentence(&course, slide, &slide.triggers[0]);
    assert!(text.starts_with("Open file The guide when"), "{text}");
    let saved = serde_json::to_value(&slide.triggers[0].action).expect("json");
    assert_eq!(saved, json!({ "action": "open_file", "resource": "guide" }));

    course.resources[0].target = crate::ResourceTarget::Url {
        url: "https://example.com".to_owned(),
    };
    assert!(errors(&course)[0].contains("is a link"));
}

#[test]
fn open_url_says_where_the_page_opens() {
    let open = |window: Option<Json>| {
        let mut action = json!({ "action": "open_url", "url": "https://example.com" });
        if let Some(window) = window {
            action["window"] = window;
        }
        action
    };
    for (window, words) in [
        (None, "Open URL https://example.com when"),
        (
            Some(json!("same")),
            "Open URL https://example.com in the same window when",
        ),
        (
            Some(json!({ "popup": { "width": 800, "height": 600 } })),
            "Open URL https://example.com in a window of 800 by 600 pixels when",
        ),
    ] {
        let action = open(window);
        let course = course(&[on_click(action.clone())], &[]);
        assert!(errors(&course).is_empty());
        let slide = course.slide("s1").expect("slide");
        let text = trigger_sentence(&course, slide, &slide.triggers[0]);
        assert!(text.starts_with(words), "{text}");
        let saved = serde_json::to_value(&slide.triggers[0].action).expect("json");
        assert_eq!(saved, action);
    }
    for (width, height) in [(0, 600), (800, 4_000_000)] {
        let popup = json!({ "popup": { "width": width, "height": height } });
        let course = course(&[on_click(open(Some(popup)))], &[]);
        assert_eq!(errors(&course).len(), 1);
    }
}

#[test]
fn a_restart_saves_the_question_only_when_it_asks() {
    for (saved, words) in [
        (json!({ "action": "restart_course" }), "Restart course when"),
        (
            json!({ "action": "restart_course", "confirm": true }),
            "Ask whether to restart the course when",
        ),
    ] {
        let course = course(&[on_click(saved.clone())], &[]);
        assert!(errors(&course).is_empty());
        let slide = course.slide("s1").expect("slide");
        let action = serde_json::to_value(&slide.triggers[0].action).expect("json");
        assert_eq!(action, saved);
        let text = trigger_sentence(&course, slide, &slide.triggers[0]);
        assert!(text.starts_with(words), "{text}");
    }
}
