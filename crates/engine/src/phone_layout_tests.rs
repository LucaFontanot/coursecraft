//! The settings of the phone layout through the session.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{PhoneLayout, PhoneObject};
use serde_json::json;

use crate::Session;

/// A course with one shape on its first slide, and the ids of both.
fn made() -> (Session, String, String) {
    let mut s = Session::blank("Phone");
    let slide = s.course.scenes[0].slides[0].id.clone();
    let mut shape: coursecraft_course::Object = serde_json::from_value(json!({
        "id": "box", "kind": { "type": "shape", "shape": "rectangle", "fill": "#336699" },
        "frame": { "x": 100, "y": 100, "w": 300, "h": 200 }
    }))
    .unwrap();
    shape.name = "Box".to_owned();
    s.course.scenes[0].slides[0].objects.push(shape);
    (s, slide, "box".to_owned())
}

#[test]
fn a_course_without_the_setting_is_written_as_before() {
    let (s, _, _) = made();
    let json = s.course.to_json().unwrap();
    assert!(!json.contains("phone"), "{json}");
}

#[test]
fn the_course_setting_is_set_and_undone() {
    let (mut s, _, _) = made();
    let before = s.course.clone();
    s.execute("course.set_player", &json!({ "phone_layout": "column" }))
        .unwrap();
    assert_eq!(s.course.player.phone_layout, PhoneLayout::Column);
    assert!(
        s.execute("course.set_player", &json!({ "phone_layout": "wide" }))
            .is_err()
    );
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course, before);
}

#[test]
fn a_slide_has_its_own_setting_and_follows_the_course_again() {
    let (mut s, slide, _) = made();
    s.execute(
        "slide.set_player_overrides",
        &json!({ "slide": slide, "phone_layout": "column" }),
    )
    .unwrap();
    let settings = s.course.player_for(&s.course.scenes[0].slides[0]);
    assert_eq!(settings.phone_layout, PhoneLayout::Column);
    assert!(
        s.execute(
            "slide.set_player_overrides",
            &json!({ "slide": slide, "phone_layout": true }),
        )
        .is_err()
    );
    s.execute(
        "slide.set_player_overrides",
        &json!({ "slide": slide, "phone_layout": null }),
    )
    .unwrap();
    assert!(s.course.scenes[0].slides[0].player.is_none());

    s.execute(
        "slide.set_player_overrides",
        &json!({ "slide": slide, "phone_layout": "column" }),
    )
    .unwrap();
    s.execute(
        "course.clear_slide_player_overrides",
        &json!({ "field": "phone_layout" }),
    )
    .unwrap();
    assert!(s.course.scenes[0].slides[0].player.is_none());
}

#[test]
fn an_object_has_its_own_settings_and_an_empty_one_is_not_kept() {
    let (mut s, slide, object) = made();
    let before = s.course.clone();
    s.execute(
        "object.update",
        &json!({ "slide": slide, "object": object, "phone": { "keep_with_next": true, "order": 2 } }),
    )
    .unwrap();
    assert_eq!(
        s.course.scenes[0].slides[0].objects[0].phone,
        Some(PhoneObject {
            hide: false,
            keep_with_next: true,
            order: Some(2),
        })
    );
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course, before);
    for bad in [
        json!({ "order": 0 }),
        json!({ "order": 1000 }),
        json!({ "wide": true }),
    ] {
        assert!(
            s.execute(
                "object.update",
                &json!({ "slide": slide, "object": object, "phone": bad }),
            )
            .is_err()
        );
    }
    s.execute(
        "object.update",
        &json!({ "slide": slide, "object": object, "phone": { "hide": false } }),
    )
    .unwrap();
    assert_eq!(s.course, before);
}

#[test]
fn a_preset_carries_the_setting_and_an_older_one_leaves_it_alone() {
    let (mut from, _, _) = made();
    from.execute("course.set_player", &json!({ "phone_layout": "column" }))
        .unwrap();
    let mut preset = from.execute("course.export_player", &json!({})).unwrap();
    let (mut to, _, _) = made();
    to.execute("course.import_player", &json!({ "json": preset.clone() }))
        .unwrap();
    assert_eq!(to.course.player.phone_layout, PhoneLayout::Column);

    preset["player"]
        .as_object_mut()
        .unwrap()
        .remove("phone_layout");
    to.execute("course.import_player", &json!({ "json": preset }))
        .unwrap();
    assert_eq!(to.course.player.phone_layout, PhoneLayout::Column);
}
