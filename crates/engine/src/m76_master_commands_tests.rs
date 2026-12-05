//! M76: masters take states, triggers and interactive objects; id allocation and
//! id-taking commands keep master and slide ids apart.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::Session;
use serde_json::{Value as Json, json};

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn add_button(s: &mut Session, slide: &str, id: Option<&str>) -> Result<Json, crate::EngineError> {
    let mut p = json!({
        "slide": slide,
        "kind": { "type": "button", "label": "Go" },
        "frame": { "x": 40, "y": 40, "w": 160, "h": 48 }
    });
    if let Some(id) = id {
        p["id"] = json!(id);
    }
    s.execute("object.add", &p)
}

/// Session with master `m1` and slide `slide1` using it.
fn setup() -> Session {
    let mut s = Session::blank("M76");
    ok(&mut s, "master.add", json!({ "title": "M", "id": "m1" }));
    let m = s.course.masters[0].id.clone();
    ok(
        &mut s,
        "slide.set_master",
        json!({ "slides": ["slide1"], "master": m }),
    );
    s
}

fn master_id(s: &Session) -> String {
    s.course.masters[0].id.clone()
}

#[test]
fn state_add_on_master_object_succeeds() {
    let mut s = setup();
    let m = master_id(&s);
    let id = add_button(&mut s, &m, None).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = s.course.clone();
    ok(
        &mut s,
        "object.add_state",
        json!({ "slide": m, "object": id, "state": { "name": "hover", "fill": "#112233" } }),
    );
    assert_eq!(s.course.masters[0].objects[0].states.len(), 1);
    s.undo().unwrap();
    assert_eq!(s.course, before);
}

#[test]
fn trigger_add_on_master_succeeds_and_targets_master_objects() {
    let mut s = setup();
    let m = master_id(&s);
    let id = add_button(&mut s, &m, None).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    ok(
        &mut s,
        "trigger.add",
        json!({ "slide": m, "trigger": {
            "action": { "action": "jump_to_slide", "target": "next" },
            "when": { "event": "click", "object": id } } }),
    );
    assert_eq!(s.course.masters[0].triggers.len(), 1);
}

#[test]
fn video_add_on_master_succeeds() {
    let mut s = setup();
    let m = master_id(&s);
    s.execute(
        "object.add",
        &json!({ "slide": m, "kind": { "type": "audio", "src": "a.mp3" },
                 "frame": { "x": 0, "y": 0, "w": 40, "h": 40 } }),
    )
    .unwrap();
}

#[test]
fn object_add_on_master_skips_ids_used_by_using_slides() {
    let mut s = setup();
    let m = master_id(&s);
    add_button(&mut s, "slide1", None).unwrap();
    assert_eq!(s.course.scenes[0].slides[0].objects[0].id, "button1");
    let id = add_button(&mut s, &m, None).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(id, "button1");
}

#[test]
fn object_add_on_slide_skips_ids_used_by_its_master() {
    let mut s = setup();
    let m = master_id(&s);
    let mid = add_button(&mut s, &m, None).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let sid = add_button(&mut s, "slide1", None).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_ne!(mid, sid);
}

#[test]
fn clashing_custom_id_is_refused_both_directions() {
    let mut s = setup();
    let m = master_id(&s);
    add_button(&mut s, "slide1", Some("clash")).unwrap();
    let err = add_button(&mut s, &m, Some("clash"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("clash"), "{err}");
    assert!(s.course.masters[0].objects.is_empty());

    let mut s = setup();
    let m = master_id(&s);
    add_button(&mut s, &m, Some("clash")).unwrap();
    let err = add_button(&mut s, "slide1", Some("clash"))
        .unwrap_err()
        .to_string();
    assert!(err.contains("clash"), "{err}");
    assert!(s.course.scenes[0].slides[0].objects.is_empty());
}

#[test]
fn slide_set_master_refuses_when_ids_clash() {
    let mut s = Session::blank("M76");
    ok(&mut s, "master.add", json!({ "title": "M", "id": "m1" }));
    let m = master_id(&s);
    add_button(&mut s, &m, Some("clash")).unwrap();
    add_button(&mut s, "slide1", Some("clash")).unwrap();
    let err = s
        .execute(
            "slide.set_master",
            &json!({ "slides": ["slide1"], "master": m }),
        )
        .unwrap_err()
        .to_string();
    assert!(err.contains("clash"), "{err}");
    assert_eq!(s.course.scenes[0].slides[0].master, None);
}
