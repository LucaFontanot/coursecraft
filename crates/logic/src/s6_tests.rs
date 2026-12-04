//! M69 S6: `prevent_base_clicks` gates base question inputs and base markers
//! (N118(c)); lightbox entry shows a locked question's outcome layer (N3).

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, Player};

fn click(o: &str) -> Input {
    Input::Click { object: o.into() }
}

fn warnings(fx: &[Effect]) -> usize {
    fx.iter()
        .filter(|e| matches!(e, Effect::Warning { .. }))
        .count()
}

/// One slide with `question`, extra base objects, an "open" button that shows
/// the blocking layer "modal" and a "close" button on the layer that hides it.
fn modal_course(question: Option<Json>, extra: Json) -> Course {
    let mut objects = vec![
        json!({ "id": "open", "kind": { "type": "button", "label": "Open" },
        "frame": { "x": 600.0, "y": 600.0, "w": 40.0, "h": 40.0 } }),
    ];
    if let Some(list) = extra.as_array() {
        objects.extend(list.iter().cloned());
    }
    let mut slide = json!({
        "id": "s", "title": "S", "objects": objects,
        "layers": [{ "id": "modal", "name": "Modal", "prevent_base_clicks": true,
            "objects": [{ "id": "close", "kind": { "type": "button", "label": "Close" },
                "frame": { "x": 700.0, "y": 600.0, "w": 40.0, "h": 40.0 } }],
            "triggers": [{ "action": { "action": "hide_layer", "layer": "modal" },
                "when": { "event": "click", "object": "close" } }] }],
        "triggers": [{ "action": { "action": "show_layer", "layer": "modal" },
            "when": { "event": "click", "object": "open" } }]
    });
    if let (Some(q), Some(map)) = (question, slide.as_object_mut()) {
        map.insert("question".into(), q);
    }
    let course = json!({ "schema_version": 1, "id": "s6", "title": "S6",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [slide] }] });
    Course::from_json(&course.to_string()).expect("valid course")
}

/// `pre` runs before the layer opens. Each of `inputs` must be silently ignored
/// while the layer shows, and at least one must change state once it hides.
fn assert_gated(course: &Course, pre: &[Input], inputs: &[Input]) {
    let mut p = Player::new(course).expect("player");
    p.handle(&Input::Start);
    for input in pre {
        p.handle(input);
    }
    p.handle(&click("open"));
    assert!(p.base_clicks_prevented());
    let before = p.state().clone();
    for input in inputs {
        let fx = p.handle(input);
        assert!(fx.is_empty(), "{input:?} under a modal: {fx:?}");
        assert_eq!(warnings(&fx), 0);
        assert_eq!(p.state(), &before, "{input:?} changed state");
    }
    p.handle(&click("close"));
    assert!(!p.base_clicks_prevented());
    let after_close = p.state().clone();
    for input in inputs {
        p.handle(input);
    }
    assert_ne!(p.state(), &after_close, "inputs work once the layer hides");
}

#[test]
fn n118c_choice_and_text_and_sequence_and_match_inputs_are_ignored() {
    let mc = modal_course(
        Some(
            json!({ "kind": "multiple_choice", "prompt": "P", "points": 10, "attempts": 2,
            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] }),
        ),
        json!([]),
    );
    assert_gated(&mc, &[], &[Input::SelectChoice { choice: "a".into() }]);

    let fill = modal_course(
        Some(
            json!({ "kind": "fill_in", "prompt": "P", "points": 10, "attempts": 2,
            "choices": [], "accepted": ["Paris"] }),
        ),
        json!([]),
    );
    assert_gated(
        &fill,
        &[],
        &[Input::TextEntered {
            text: "Paris".into(),
        }],
    );

    let seq = modal_course(
        Some(
            json!({ "kind": "sequence", "prompt": "P", "points": 10, "attempts": 2,
            "choices": [{ "id": "a", "text": "a" }, { "id": "b", "text": "b" }, { "id": "c", "text": "c" }] }),
        ),
        json!([]),
    );
    // The shuffled start order is deterministic (draw seed 0): c, b, a.
    assert_gated(
        &seq,
        &[],
        &[Input::SequenceMoved {
            choice: "a".into(),
            to: 0,
        }],
    );

    let matching = modal_course(
        Some(
            json!({ "kind": "matching", "prompt": "P", "points": 10, "attempts": 2,
            "choices": [], "pairs": [
                { "id": "p1", "left": "Sun", "right": "Star" },
                { "id": "p2", "left": "Moon", "right": "Satellite" }] }),
        ),
        json!([]),
    );
    assert_gated(
        &matching,
        &[],
        &[Input::MatchSelected {
            left: "p1".into(),
            right: Some("p2".into()),
        }],
    );
}

#[test]
fn n118c_hotspot_and_drag_drop_inputs_are_ignored() {
    let hotspot = modal_course(
        Some(
            json!({ "kind": "hotspot", "prompt": "P", "points": 10, "attempts": 2,
            "choices": [], "hotspot_image": "photo", "markers": 2,
            "regions": [{ "id": "r", "shape": "rect", "x": 0.0, "y": 0.0, "w": 100.0, "h": 100.0, "correct": true }] }),
        ),
        json!([{ "id": "photo", "kind": { "type": "image", "src": "x.png", "alt": "x" },
            "frame": { "x": 0.0, "y": 0.0, "w": 500.0, "h": 500.0 } }]),
    );
    assert_gated(&hotspot, &[], &[Input::HotspotClicked { x: 10.0, y: 10.0 }]);
    // Removing a marker placed before the layer opened is ignored too.
    assert_gated(
        &hotspot,
        &[Input::HotspotClicked { x: 10.0, y: 10.0 }],
        &[Input::HotspotMarkerRemoved { index: 0 }],
    );

    let drag = modal_course(
        Some(
            json!({ "kind": "drag_drop", "prompt": "P", "points": 10, "attempts": 2,
            "choices": [], "drag_items": [{ "item": "card", "target": "box" }],
            "drop_targets": ["box"] }),
        ),
        json!([
            { "id": "card", "kind": { "type": "shape", "shape": "rectangle", "fill": "#112233" },
              "frame": { "x": 0.0, "y": 0.0, "w": 40.0, "h": 40.0 } },
            { "id": "box", "kind": { "type": "shape", "shape": "rectangle", "fill": "#334455" },
              "frame": { "x": 200.0, "y": 0.0, "w": 80.0, "h": 80.0 } }
        ]),
    );
    assert_gated(
        &drag,
        &[],
        &[Input::DragDropped {
            item: "card".into(),
            target: Some("box".into()),
            x: 210.0,
            y: 10.0,
        }],
    );
}

#[test]
fn n118c_base_marker_toggle_is_ignored_under_a_modal_layer() {
    let c = modal_course(
        None,
        json!([{ "id": "m1", "name": "One", "kind": { "type": "marker", "title": "One" },
            "frame": { "x": 10.0, "y": 10.0, "w": 32.0, "h": 32.0 } }]),
    );
    assert_gated(
        &c,
        &[],
        &[Input::MarkerToggled {
            object: "m1".into(),
        }],
    );
}

fn lightbox_quiz() -> Course {
    let course = json!({ "schema_version": 1, "id": "s6lb", "title": "S6",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [
            { "id": "base", "title": "Base", "objects": [
                { "id": "open", "kind": { "type": "button", "label": "Open" },
                  "frame": { "x": 0.0, "y": 0.0, "w": 40.0, "h": 40.0 } },
                { "id": "to-q", "kind": { "type": "button", "label": "Go" },
                  "frame": { "x": 0.0, "y": 60.0, "w": 40.0, "h": 40.0 } }],
              "triggers": [
                { "action": { "action": "lightbox_slide", "slide": "q" },
                  "when": { "event": "click", "object": "open" } },
                { "action": { "action": "jump_to_slide", "target": { "id": "q" } },
                  "when": { "event": "click", "object": "to-q" } }] },
            { "id": "q", "title": "Q", "duration_ms": 1000,
              "objects": [{ "id": "submit", "kind": { "type": "button", "label": "Submit" },
                  "frame": { "x": 0.0, "y": 0.0, "w": 40.0, "h": 40.0 } }],
              "triggers": [{ "action": { "action": "submit_question" },
                  "when": { "event": "click", "object": "submit" } }],
              "question": { "kind": "multiple_choice", "prompt": "P", "points": 10, "attempts": 1,
                "correct_layer": "good", "incorrect_layer": "bad",
                "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] },
              "layers": [{ "id": "good", "name": "Good" }, { "id": "bad", "name": "Bad" }] }
        ] }] });
    Course::from_json(&course.to_string()).expect("valid course")
}

/// Answer slide `q` with `pick` on the normal slide, go back to the base.
fn answered_quiz<'c>(c: &'c Course, pick: &str) -> Player<'c> {
    let mut p = Player::new(c).expect("player");
    p.handle(&Input::Start);
    p.handle(&click("to-q"));
    p.handle(&Input::SelectChoice {
        choice: pick.into(),
    });
    p.handle(&click("submit"));
    p.handle(&Input::GoTo {
        slide: "base".into(),
    });
    p
}

#[test]
fn n3_lightbox_entry_shows_the_locked_questions_outcome_layer() {
    let c = lightbox_quiz();
    for (pick, layer) in [("a", "good"), ("b", "bad")] {
        let mut p = answered_quiz(&c, pick);
        let fx = p.handle(&click("open"));
        assert!(p.lightbox_open());
        assert_eq!(p.state().visible_layers, vec![layer.to_owned()], "{pick}");
        assert!(
            fx.iter()
                .any(|e| matches!(e, Effect::LayerShown { layer: l } if l == layer)),
            "{fx:?}"
        );
        let shown = fx
            .iter()
            .filter(|e| matches!(e, Effect::LayerShown { .. }))
            .count();
        assert_eq!(shown, 1, "LayerShown exactly once: {fx:?}");
    }
}

#[test]
fn n3_lightbox_entry_shows_no_layer_for_an_unanswered_question() {
    let c = lightbox_quiz();
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    p.handle(&click("open"));
    assert!(p.lightbox_open());
    assert!(p.state().visible_layers.is_empty());
}

/// Two answerable questions. `q1` has the "open" button that lightboxes `q2`,
/// `base` has "review" (answer review). `q2` has `attempts` tries.
fn review_course(attempts: u32) -> Course {
    let q = |id: &str, extra: Json| {
        let mut slide = json!({ "id": id, "title": id, "duration_ms": 1000,
            "objects": [{ "id": format!("submit-{id}"), "kind": { "type": "button", "label": "S" },
                "frame": { "x": 0.0, "y": 0.0, "w": 40.0, "h": 40.0 } }],
            "triggers": [{ "action": { "action": "submit_question" },
                "when": { "event": "click", "object": format!("submit-{id}") } }],
            "question": { "kind": "multiple_choice", "prompt": "P", "points": 10,
                "attempts": attempts, "correct_layer": "good", "incorrect_layer": "bad",
                "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }] },
            "layers": [{ "id": "good", "name": "Good" }, { "id": "bad", "name": "Bad" }] });
        if let (Some(m), Some(e)) = (slide.as_object_mut(), extra.as_object()) {
            for (k, v) in e {
                if k == "objects" || k == "triggers" {
                    if let (Some(a), Some(b)) =
                        (m.get_mut(k).and_then(Json::as_array_mut), v.as_array())
                    {
                        a.extend(b.iter().cloned());
                    }
                } else {
                    m.insert(k.clone(), v.clone());
                }
            }
        }
        slide
    };
    let q1 = q(
        "q1",
        json!({ "objects": [{ "id": "open", "kind": { "type": "button", "label": "O" },
            "frame": { "x": 100.0, "y": 0.0, "w": 40.0, "h": 40.0 } }],
        "triggers": [{ "action": { "action": "lightbox_slide", "slide": "q2" },
            "when": { "event": "click", "object": "open" } }] }),
    );
    let q2 = q("q2", json!({}));
    let base = json!({ "id": "base", "title": "Base", "objects": [
            { "id": "review", "kind": { "type": "button", "label": "R" },
              "frame": { "x": 0.0, "y": 0.0, "w": 40.0, "h": 40.0 } },
            { "id": "to-q1", "kind": { "type": "button", "label": "G" },
              "frame": { "x": 0.0, "y": 60.0, "w": 40.0, "h": 40.0 } }],
        "triggers": [
            { "action": { "action": "review_quiz" }, "when": { "event": "click", "object": "review" } },
            { "action": { "action": "jump_to_slide", "target": { "id": "q1" } },
              "when": { "event": "click", "object": "to-q1" } }] });
    let course = json!({ "schema_version": 1, "id": "s6rv", "title": "S6",
        "scenes": [{ "id": "sc", "title": "Sc", "slides": [base, q1, q2] }] });
    Course::from_json(&course.to_string()).expect("valid course")
}

fn answer(p: &mut Player<'_>, slide: &str, pick: &str) {
    p.handle(&Input::GoTo {
        slide: slide.into(),
    });
    p.handle(&Input::SelectChoice {
        choice: pick.into(),
    });
    p.handle(&click(&format!("submit-{slide}")));
}

#[test]
fn n3_lightbox_entry_in_review_shows_no_layer() {
    let c = review_course(1);
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    answer(&mut p, "q1", "a");
    answer(&mut p, "q2", "b");
    p.handle(&Input::GoTo {
        slide: "base".into(),
    });
    p.handle(&click("review"));
    assert!(p.is_reviewing());
    let fx = p.handle(&click("open"));
    assert!(p.lightbox_open(), "{fx:?}");
    assert!(p.state().visible_layers.is_empty());
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::LayerShown { .. })),
        "{fx:?}"
    );
}

#[test]
fn n3_lightbox_entry_with_attempts_left_shows_no_layer() {
    let c = review_course(2);
    let mut p = Player::new(&c).expect("player");
    p.handle(&Input::Start);
    answer(&mut p, "q2", "b");
    p.handle(&Input::GoTo { slide: "q1".into() });
    let fx = p.handle(&click("open"));
    assert!(p.lightbox_open(), "{fx:?}");
    assert!(p.state().visible_layers.is_empty());
    assert!(
        !fx.iter().any(|e| matches!(e, Effect::LayerShown { .. })),
        "{fx:?}"
    );
}
