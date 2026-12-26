//! `object.move_to_layer`: objects between the base layer and the layers.

use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn session() -> Session {
    let mut s = Session::blank("Layers");
    for id in ["one", "two"] {
        ok(&mut s, "layer.add", json!({ "slide": "slide1", "id": id }));
    }
    for (id, layer) in [("a", None), ("b", None), ("c", Some("one"))] {
        ok(
            &mut s,
            "object.add",
            json!({
                "slide": "slide1", "layer": layer, "id": id,
                "kind": { "type": "button", "label": id },
                "frame": { "x": 100.0, "y": 100.0, "w": 160.0, "h": 60.0 },
            }),
        );
    }
    s
}

fn click(s: &mut Session, layer: Option<&str>, object: &str, action: Json) {
    ok(
        s,
        "trigger.add",
        json!({
            "slide": "slide1", "layer": layer,
            "trigger": { "action": action, "when": { "event": "click", "object": object } },
        }),
    );
}

fn slide_json(s: &Session) -> Json {
    serde_json::to_value(s.course.slide("slide1").expect("slide1")).expect("json")
}

fn ids(list: &Json) -> Vec<&str> {
    list.as_array()
        .map(|a| a.iter().filter_map(|o| o["id"].as_str()).collect())
        .unwrap_or_default()
}

#[test]
fn an_object_takes_its_triggers_timing_and_effects_to_a_layer() {
    let mut s = session();
    click(
        &mut s,
        None,
        "a",
        json!({ "action": "show_layer", "layer": "two" }),
    );
    click(&mut s, None, "b", json!({ "action": "exit_course" }));
    let before = s.course.slide("slide1").expect("slide1").clone();
    let slide = s.course.slide_mut("slide1").expect("slide1");
    let object = slide
        .objects
        .iter_mut()
        .find(|o| o.id == "a")
        .expect("object a");
    object.timing.start_ms = 1500;
    object.timing.end_ms = Some(9000);
    let moved_object = object.clone();
    slide.duration_ms = 10_000;
    slide.layers[0].duration_ms = 5_000;
    let steps = s.undo_len();

    let out = ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "object": "a", "layer": "one" }),
    );
    assert_eq!(
        out,
        json!({ "objects": ["a"], "triggers": 1, "loose_connectors": 0, "dialog_texts": 0 })
    );
    assert_eq!(s.undo_len(), steps + 1);
    let slide = s.course.slide("slide1").expect("slide1");
    let layer = slide.layer("one").expect("layer");
    assert!(slide.objects.iter().all(|o| o.id != "a"));
    assert_eq!(layer.objects.last(), Some(&moved_object));
    assert_eq!(
        layer.duration_ms, 9_000,
        "the layer lasts as long as needed"
    );
    assert_eq!(layer.triggers, before.triggers[..1]);
    assert_eq!(slide.triggers, before.triggers[1..]);
}

#[test]
fn a_trigger_keeps_what_it_left_to_its_layer() {
    let mut s = session();
    click(&mut s, Some("one"), "c", json!({ "action": "hide_layer" }));
    ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "object": "c", "layer": "two" }),
    );
    let slide = slide_json(&s);
    assert_eq!(
        slide["layers"][1]["triggers"][0]["action"],
        json!({ "action": "hide_layer" }),
        "this layer, whichever it is"
    );
    ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "object": "c" }),
    );
    let slide = slide_json(&s);
    assert_eq!(
        slide["triggers"][0]["action"],
        json!({ "action": "hide_layer", "layer": "two" })
    );
}

#[test]
fn a_group_moves_whole_with_its_record() {
    let mut s = session();
    let group = ok(
        &mut s,
        "object.group",
        json!({ "slide": "slide1", "objects": ["a", "b"] }),
    );
    assert!(!group.is_null());
    let out = ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "objects": ["b"], "layer": "one" }),
    );
    assert_eq!(out["objects"], json!(["a", "b"]));
    let slide = slide_json(&s);
    assert!(ids(&slide["objects"]).is_empty());
    assert_eq!(ids(&slide["layers"][0]["objects"]), ["c", "a", "b"]);
    let members = &slide["layers"][0]["objects"];
    assert!(members[1]["group"].is_string());
    assert_eq!(members[1]["group"], members[2]["group"]);
}

#[test]
fn undo_puts_everything_back_and_a_move_to_the_same_layer_is_no_step() {
    let mut s = session();
    click(&mut s, None, "a", json!({ "action": "exit_course" }));
    let before = slide_json(&s);
    ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "objects": ["a", "c"], "layer": "two" }),
    );
    s.undo().expect("undo");
    assert_eq!(slide_json(&s), before);
    let steps = s.undo_len();
    ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "object": "a" }),
    );
    assert_eq!(s.undo_len(), steps);
}

#[test]
fn an_object_the_question_needs_stays_on_the_base_layer() {
    let mut s = session();
    let slide = s.course.slide_mut("slide1").expect("slide1");
    slide.question = Some(
        serde_json::from_value(json!({
            "kind": "true_false",
            "prompt": "True?",
            "prompt_object": "a",
            "choices": [
                { "id": "true", "text": "True", "correct": true },
                { "id": "false", "text": "False" },
            ],
        }))
        .expect("question"),
    );
    let before = slide_json(&s);
    let p = json!({ "slide": "slide1", "object": "a", "layer": "one" });
    assert!(s.execute("object.move_to_layer", &p).is_err());
    assert_eq!(slide_json(&s), before);
    for bad in [
        json!({ "slide": "slide1", "object": "nobody", "layer": "one" }),
        json!({ "slide": "slide1", "object": "b", "layer": "nowhere" }),
    ] {
        assert!(s.execute("object.move_to_layer", &bad).is_err());
    }
}

#[test]
fn a_layer_lasts_as_long_as_the_effects_of_a_moved_group() {
    let mut s = session();
    ok(
        &mut s,
        "object.group",
        json!({ "slide": "slide1", "objects": ["a", "b"] }),
    );
    let slide = s.course.slide_mut("slide1").expect("slide1");
    slide.duration_ms = 20_000;
    slide.layers[0].duration_ms = 1_000;
    let group = slide.objects[0].group.clone().expect("group");
    slide.groups = vec![
        serde_json::from_value(json!({
            "id": group,
            "entrance": { "effect": { "type": "fade" }, "duration_ms": 3_000 },
            "exit": { "effect": { "type": "fade" }, "duration_ms": 2_000 },
        }))
        .expect("group"),
    ];
    ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "object": "a", "layer": "one" }),
    );
    let slide = s.course.slide("slide1").expect("slide1");
    assert_eq!(slide.layers[0].duration_ms, 5_000);
}

#[test]
fn the_objects_a_freeform_question_is_picked_with_stay_on_the_base_layer() {
    let mut s = session();
    for question in [
        json!({
            "kind": "freeform", "prompt": "Pick", "choices": [],
            "correct_when": { "all": [
                { "not": { "object_state": { "object": "a", "state": "selected" } } },
            ] },
        }),
        json!({
            "kind": "freeform", "prompt": "Pick", "choices": [],
            "object_feedback": [{ "object": "a", "layer": "two" }],
        }),
    ] {
        let slide = s.course.slide_mut("slide1").expect("slide1");
        slide.question = Some(serde_json::from_value(question).expect("question"));
        let p = json!({ "slide": "slide1", "object": "a", "layer": "one" });
        let error = s
            .execute("object.move_to_layer", &p)
            .expect_err("the question needs it");
        assert!(error.to_string().contains("question"), "{error}");
    }
}

#[test]
fn what_a_moved_object_leaves_behind_is_counted() {
    let mut s = session();
    let connector: coursecraft_course::Object = serde_json::from_value(json!({
        "id": "line",
        "kind": {
            "type": "path",
            "points": [{ "x": 0.0, "y": 0.0 }, { "x": 1.0, "y": 1.0 }],
            "connector": "straight",
            "start_glue": { "object": "a", "site": 0 },
            "end_glue": { "object": "b", "site": 0 },
            "outline": { "color": "#111827", "width": 2.0 },
        },
        "frame": { "x": 0.0, "y": 0.0, "w": 100.0, "h": 100.0 },
    }))
    .expect("connector");
    let slide = s.course.slide_mut("slide1").expect("slide1");
    slide.objects.push(connector);
    slide.layers[0].dialog_label = Some("c".to_owned());
    let out = ok(
        &mut s,
        "object.move_to_layer",
        json!({ "slide": "slide1", "objects": ["a", "c"], "layer": "two" }),
    );
    assert_eq!(out["loose_connectors"], 1);
    assert_eq!(out["dialog_texts"], 1);
}
