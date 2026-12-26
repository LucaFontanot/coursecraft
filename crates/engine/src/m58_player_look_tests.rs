//! M58: the player's layouts, own colours, corners and font through the session.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{PlayerColorSource, PlayerLayout};
use serde_json::json;

use crate::Session;

#[test]
fn the_look_is_set_cleared_and_undone() {
    let mut s = Session::blank("Look");
    let before = s.course.clone();
    s.execute(
        "course.set_theme",
        &json!({
            "player_ground": "#101010",
            "player_panel": "#202020",
            "player_panel_text": "#F0F0F0",
            "player_accent": "#33AA55",
            "player_radius": 4,
            "player_font": "Example Sans",
            "player_colors": "theme"
        }),
    )
    .unwrap();
    let player = &s.course.theme.player;
    assert_eq!(player.panel.as_ref().map(|c| c.0.as_str()), Some("#202020"));
    assert_eq!(player.radius, Some(4));
    assert_eq!(player.font.as_deref(), Some("Example Sans"));
    assert_eq!(player.colors, PlayerColorSource::Theme);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course, before);

    s.execute(
        "course.set_theme",
        &json!({ "player_panel": "#202020", "player_radius": 4, "player_font": "Example Sans" }),
    )
    .unwrap();
    s.execute(
        "course.set_theme",
        &json!({ "player_panel": null, "player_radius": null, "player_font": null }),
    )
    .unwrap();
    assert_eq!(s.course.theme.player, before.theme.player);
}

#[test]
fn values_no_player_can_take_are_refused() {
    let mut s = Session::blank("Look");
    let before = s.course.clone();
    for params in [
        json!({ "player_panel": "red" }),
        json!({ "player_radius": 25 }),
        json!({ "player_radius": 4000 }),
        json!({ "player_radius": -1 }),
        json!({ "player_colors": "rainbow" }),
        json!({ "player_font": "x".repeat(5000) }),
    ] {
        assert!(s.execute("course.set_theme", &params).is_err(), "{params}");
        assert_eq!(s.course, before);
    }
    assert!(
        s.execute("course.set_player", &json!({ "layout": "bottom" }))
            .is_err()
    );
}

#[test]
fn a_preset_carries_the_layout_and_the_look() {
    let mut from = Session::blank("From");
    from.execute("course.set_player", &json!({ "layout": "top_bar" }))
        .unwrap();
    from.execute(
        "course.set_theme",
        &json!({ "player_radius": 0, "player_accent": "#33AA55" }),
    )
    .unwrap();
    let mut preset = from.execute("course.export_player", &json!({})).unwrap();
    let mut to = Session::blank("To");
    to.execute("course.import_player", &json!({ "json": preset.clone() }))
        .unwrap();
    assert_eq!(to.course.player.layout, PlayerLayout::TopBar);
    assert_eq!(to.course.theme.player, from.course.theme.player);

    preset["theme"]["radius"] = json!(200);
    let before = to.course.clone();
    assert!(
        to.execute("course.import_player", &json!({ "json": preset }))
            .is_err()
    );
    assert_eq!(to.course, before);
}

#[test]
fn the_size_and_the_backdrop_are_set_and_a_bad_path_is_refused() {
    let mut s = Session::blank("Size");
    s.execute(
        "course.set_player",
        &json!({ "size": "actual", "backdrop": "media/around.png" }),
    )
    .unwrap();
    assert_eq!(s.course.player.size, coursecraft_course::PlayerSize::Actual);
    assert_eq!(
        s.course.player.backdrop.as_deref(),
        Some("media/around.png")
    );
    for backdrop in ["../secret.png", "media/a.mp3"] {
        assert!(
            s.execute("course.set_player", &json!({ "backdrop": backdrop }))
                .is_err()
        );
    }
    s.execute("course.set_player", &json!({ "backdrop": null }))
        .unwrap();
    assert_eq!(s.course.player.backdrop, None);
}

#[test]
fn a_preset_carries_the_menus_look_and_not_its_entries() {
    let mut from = Session::blank("From");
    from.execute("menu.create", &json!({})).unwrap();
    from.execute("menu.set", &json!({ "numbered": true, "search": true }))
        .unwrap();
    from.execute(
        "course.set_player",
        &json!({ "size": "fill", "learner_settings": true }),
    )
    .unwrap();
    from.execute(
        "player.button_add",
        &json!({ "label": "Stop the sound", "steps": [{ "action": { "action": "stop_all_media" } }] }),
    )
    .unwrap();
    let preset = from.execute("course.export_player", &json!({})).unwrap();
    assert_eq!(preset["menu"], json!({ "numbered": true, "search": true }));

    // Without a menu of its own the course keeps none, and the author is told.
    let mut to = Session::blank("To");
    let done = to
        .execute("course.import_player", &json!({ "json": preset.clone() }))
        .unwrap();
    assert!(to.course.menu.is_none());
    assert!(done["skipped"].to_string().contains("no menu of its own"));
    assert_eq!(to.course.player.buttons, from.course.player.buttons);
    assert!(to.course.player.learner_settings);

    let mut with_menu = Session::blank("Menu");
    with_menu.execute("menu.create", &json!({})).unwrap();
    let entries = with_menu.course.menu.as_ref().unwrap().entries.clone();
    let before = with_menu.course.clone();
    with_menu
        .execute("course.import_player", &json!({ "json": preset }))
        .unwrap();
    let menu = with_menu.course.menu.as_ref().unwrap();
    assert!(menu.numbered && menu.search);
    assert_eq!(menu.entries, entries, "the entries are the course's own");
    with_menu.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(with_menu.course, before);
}

#[test]
fn a_preset_written_before_the_menu_had_a_look_still_loads() {
    let mut s = Session::blank("Old");
    s.execute("menu.create", &json!({})).unwrap();
    s.execute("menu.set", &json!({ "numbered": true })).unwrap();
    let mut preset = s.execute("course.export_player", &json!({})).unwrap();
    preset.as_object_mut().unwrap().remove("menu");
    s.execute("course.import_player", &json!({ "json": preset }))
        .unwrap();
    assert!(s.course.menu.as_ref().unwrap().numbered);
}
