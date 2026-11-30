//! `icon.insert`, `icon.set` and `icon.search` (course-model.md › Icons).

use coursecraft_course::{IconBackgroundShape, IconStyle, ObjectKind};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn icon_kind(s: &Session, id: &str) -> ObjectKind {
    s.course
        .slide("slide1")
        .and_then(|slide| slide.object(id))
        .map(|(object, _)| object.kind.clone())
        .unwrap_or_else(|| panic!("no object {id}"))
}

fn insert(s: &mut Session, p: Json) -> String {
    ok(s, "icon.insert", p)["id"]
        .as_str()
        .unwrap_or_default()
        .to_owned()
}

#[test]
fn insert_copies_the_library_path_centred_and_named() {
    let mut s = Session::blank("Icons");
    let before = s.undo_len();
    let result = ok(
        &mut s,
        "icon.insert",
        json!({ "slide": "slide1", "name": "arrow_forward", "style": "round", "fill": "#FFFFFF" }),
    );
    let id = result["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("icon"), "{id}");
    assert_eq!(result["style"], "round");
    assert_eq!(s.undo_len(), before + 1);
    let (object, _) = s.course.slide("slide1").unwrap().object(&id).unwrap();
    assert_eq!(object.name, "arrow forward");
    let size = s.course.slide_size;
    assert!((object.frame.w - 96.0).abs() < f32::EPSILON);
    assert!((object.frame.x - ((size.w as f32 - 96.0) * 0.5).round()).abs() < 1.0);
    let ObjectKind::Icon {
        name,
        style,
        path,
        fill,
        ..
    } = &object.kind
    else {
        panic!("expected an icon");
    };
    let library = coursecraft_icons::get("arrow_forward")
        .and_then(|i| i.glyph(coursecraft_icons::Style::Round))
        .unwrap();
    assert_eq!(name, "arrow_forward");
    assert_eq!(*style, IconStyle::Round);
    assert_eq!(path, library.path);
    assert_eq!(fill.0, "#FFFFFF");
    assert!(s.course.first_error().is_none());
}

#[test]
fn insert_honours_frame_layer_id_and_rejects_unknown_icons() {
    let mut s = Session::blank("Icons");
    let id = insert(
        &mut s,
        json!({ "slide": "slide1", "name": "home", "id": "home-icon",
                "frame": { "x": 5, "y": 6, "w": 40, "h": 30 } }),
    );
    assert_eq!(id, "home-icon");
    let (object, _) = s.course.slide("slide1").unwrap().object(&id).unwrap();
    assert!((object.frame.x - 5.0).abs() < f32::EPSILON);
    assert!((object.frame.h - 30.0).abs() < f32::EPSILON);
    let before = s.undo_len();
    assert!(
        s.execute(
            "icon.insert",
            &json!({ "slide": "slide1", "name": "no_such_icon" })
        )
        .is_err()
    );
    assert!(
        s.execute("icon.insert", &json!({ "slide": "nope", "name": "home" }))
            .is_err()
    );
    assert_eq!(s.undo_len(), before);
}

#[test]
fn set_changes_style_glyph_colours_and_background_in_one_undo_step() {
    let mut s = Session::blank("Icons");
    let id = insert(&mut s, json!({ "slide": "slide1", "name": "home" }));
    let original = icon_kind(&s, &id);
    let before = s.undo_len();
    let result = ok(
        &mut s,
        "icon.set",
        json!({
            "slide": "slide1", "object": id, "name": "star", "style": "outlined",
            "fill": "#0070C0",
            "outline": { "color": "#000000", "width": 1.5 },
            "background": { "shape": "rounded", "fill": "#FFFFFF", "padding": 0.25 }
        }),
    );
    assert_eq!(result["changed"], 1);
    assert_eq!(s.undo_len(), before + 1);
    let ObjectKind::Icon {
        name,
        style,
        path,
        fill,
        outline,
        background,
        ..
    } = icon_kind(&s, &id)
    else {
        panic!("expected an icon");
    };
    assert_eq!(name, "star");
    assert_eq!(style, IconStyle::Outlined);
    let star = coursecraft_icons::get("star")
        .and_then(|i| i.glyph(coursecraft_icons::Style::Outlined))
        .unwrap();
    assert_eq!(path, star.path);
    assert_eq!(fill.0, "#0070C0");
    assert!(outline.is_some_and(|o| (o.width - 1.5).abs() < f32::EPSILON));
    assert_eq!(
        background.map(|b| b.shape),
        Some(IconBackgroundShape::Rounded)
    );

    // `null` clears; undo restores everything at once.
    ok(
        &mut s,
        "icon.set",
        json!({ "slide": "slide1", "object": id, "outline": null, "background": null }),
    );
    let ObjectKind::Icon {
        outline,
        background,
        ..
    } = icon_kind(&s, &id)
    else {
        panic!("expected an icon");
    };
    assert!(outline.is_none() && background.is_none());
    s.undo().unwrap();
    s.undo().unwrap();
    assert_eq!(icon_kind(&s, &id), original);
}

#[test]
fn set_without_a_change_adds_no_undo_step() {
    let mut s = Session::blank("Icons");
    let id = insert(&mut s, json!({ "slide": "slide1", "name": "home" }));
    let before = s.undo_len();
    let result = ok(
        &mut s,
        "icon.set",
        json!({ "slide": "slide1", "object": id, "style": "filled", "fill": "#1F1F1F" }),
    );
    assert_eq!(result["changed"], 0);
    assert_eq!(s.undo_len(), before);
}

#[test]
fn set_rejects_bad_targets_and_values() {
    let mut s = Session::blank("Icons");
    let id = insert(&mut s, json!({ "slide": "slide1", "name": "home" }));
    let shape = ok(
        &mut s,
        "object.add",
        json!({ "slide": "slide1", "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
                "frame": { "x": 0, "y": 0, "w": 10, "h": 10 } }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let before = s.undo_len();
    for p in [
        json!({ "slide": "slide1", "object": shape, "fill": "#000000" }),
        json!({ "slide": "slide1", "object": id, "name": "no_such_icon" }),
        json!({ "slide": "slide1", "object": id, "fill": "blue" }),
        json!({ "slide": "slide1", "object": id, "outline": { "color": "#000000", "width": 500.0 } }),
        json!({ "slide": "slide1", "object": id, "background": { "fill": "#FFFFFF", "padding": 2.0 } }),
    ] {
        assert!(s.execute("icon.set", &p).is_err(), "{p}");
    }
    assert_eq!(s.undo_len(), before);
    // Several objects: non-icons are skipped.
    let result = ok(
        &mut s,
        "icon.set",
        json!({ "slide": "slide1", "objects": [id, shape], "fill": "#00FF00" }),
    );
    assert_eq!(result["changed"], 1);
}

#[test]
fn search_lists_icons_with_styles_and_categories() {
    let mut s = Session::blank("Icons");
    let result = ok(
        &mut s,
        "icon.search",
        json!({ "query": "arrow forward", "limit": 3 }),
    );
    assert_eq!(result["icons"][0]["name"], "arrow_forward");
    assert!(result["icons"].as_array().unwrap().len() <= 3);
    assert!(result["total"].as_u64().unwrap() >= 1);
    assert!(
        result["icons"][0]["styles"]
            .as_array()
            .unwrap()
            .contains(&json!("filled"))
    );
    assert!(
        result["categories"]
            .as_array()
            .unwrap()
            .contains(&json!("navigation"))
    );
    assert!(
        s.execute("icon.search", &json!({ "category": "nope" }))
            .is_err()
    );
    let nav = ok(
        &mut s,
        "icon.search",
        json!({ "category": "navigation", "limit": 500 }),
    );
    assert!(nav["total"].as_u64().unwrap() > 20);
}
