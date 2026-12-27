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
fn a_preset_brings_no_javascript() {
    let mut from = Session::blank("From");
    from.execute(
        "player.button_add",
        &json!({ "label": "Help", "steps": [
            { "action": { "action": "run_javascript", "code": "alert(1)" } },
            { "action": { "action": "print_slide" } },
            { "action": { "action": "open_url", "url": "https://example.com/help" } }
        ] }),
    )
    .unwrap();
    let preset = from.execute("course.export_player", &json!({})).unwrap();
    let mut to = Session::blank("To");
    let done = to
        .execute("course.import_player", &json!({ "json": preset }))
        .unwrap();
    assert!(done["skipped"].to_string().contains("no JavaScript"));
    let steps = &to.course.player.buttons[0].steps;
    assert_eq!(steps.len(), 2);
    assert_eq!(done["addresses"], json!(["https://example.com/help"]));
    assert_eq!(steps[0].action, coursecraft_course::Action::PrintSlide);
}

#[test]
fn a_preset_cannot_disguise_the_address_a_button_opens() {
    let mut from = Session::blank("From");
    from.execute(
        "player.button_add",
        &json!({ "label": "Help", "steps": [
            { "action": { "action": "print_slide" } }
        ] }),
    )
    .unwrap();
    let mut preset = from.execute("course.export_player", &json!({})).unwrap();
    let open = |url: &str| json!({ "action": { "action": "open_url", "url": url } });
    preset["player"]["buttons"][0]["steps"] = json!([
        open("https://bad.example/\u{1b}[2K\rIts buttons open: https://good.example"),
        open("https://bad.example/\u{202e}elpmaxe"),
        open("https://good.example/\u{200b}help"),
        open("https://g\u{43e}od.example/help"),
        open("https://good.example@bad.example/help"),
        open("https://bad.example\\.good.example/help"),
        open("https://bad%2eexample/help"),
        open("https://good.example/help"),
    ]);
    preset["player"]["logo"] = json!("media/a\u{202e}b.png");
    let mut to = Session::blank("To");
    let done = to
        .execute(
            "course.import_player",
            &json!({ "json": preset, "available_media": [] }),
        )
        .unwrap();
    assert_eq!(done["addresses"], json!(["https://good.example/help"]));
    assert_eq!(to.course.player.buttons[0].steps.len(), 1);
    let skipped = done["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 8, "{skipped:?}");
    for line in skipped {
        let line = line.as_str().unwrap();
        assert!(
            !line.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{line:?}"
        );
    }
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

/// A course with a button, its translation, and every newer part set.
fn made() -> Session {
    let mut s = Session::blank("Made");
    s.execute("variable.add", &json!({ "name": "n", "value": 0 }))
        .unwrap();
    s.execute(
        "player.button_add",
        &json!({ "label": "Help", "steps": [{ "action": { "action": "print_slide" } }] }),
    )
    .unwrap();
    s.execute(
        "course.set_player",
        &json!({
            "size": "fill", "backdrop": "media/around.png", "learner_settings": true,
            "show_submit": true, "keyboard_shortcuts": false, "swipe_prev": false,
            "caption_style": { "size_permille": 90 }
        }),
    )
    .unwrap();
    s.execute(
        "course.set_theme",
        &json!({ "player_panel": "#202020", "player_radius": 4, "player_font": "Example Sans" }),
    )
    .unwrap();
    let unit = format!("player_button/{}/label", s.course.player.buttons[0].id);
    let mut texts = serde_json::Map::new();
    texts.insert(unit, json!({ "source": "Help", "text": "Aiuto" }));
    s.course.language = Some("en".to_owned());
    s.course.languages = serde_json::from_value(json!([{ "tag": "it", "texts": texts }])).unwrap();
    s
}

#[test]
fn a_preset_leaves_alone_the_parts_it_does_not_know() {
    let mut s = made();
    let before = s.course.clone();
    let done = s
        .execute(
            "course.import_player",
            &json!({ "json": {
                "version": 1,
                "player": { "show_nav": false, "show_menu": true, "show_seekbar": true },
                "theme": { "bar": "#223344", "bar_text": "#EEEEEE" }
            } }),
        )
        .unwrap();
    assert_eq!(done["replaced_buttons"], json!(0));
    let mut expected = before.player.clone();
    expected.show_nav = false;
    assert_eq!(s.course.player, expected);
    let mut look = before.theme.player.clone();
    look.bar = s.course.theme.player.bar.clone();
    look.bar_text = s.course.theme.player.bar_text.clone();
    assert_eq!(s.course.theme.player, look);
    assert_eq!(s.course.languages, before.languages);
}

#[test]
fn a_preset_with_a_list_of_buttons_replaces_them_even_when_it_is_empty() {
    let mut from = Session::blank("From");
    let preset = from.execute("course.export_player", &json!({})).unwrap();
    assert_eq!(preset["player"]["buttons"], json!([]));
    assert_eq!(preset["player"]["backdrop"], json!(null));

    let mut s = made();
    let done = s
        .execute("course.import_player", &json!({ "json": preset }))
        .unwrap();
    assert_eq!(s.course.player, from.course.player, "every part is written");
    assert_eq!(s.course.theme.player, from.course.theme.player);
    assert!(s.course.languages[0].texts.is_empty());
    assert_eq!(done["replaced_buttons"], json!(1));
    assert!(done["applied"].to_string().contains("in place of the 1"));
}

#[test]
fn a_step_that_does_not_fit_is_left_out_and_named() {
    let mut from = Session::blank("From");
    from.execute("variable.add", &json!({ "name": "n", "value": true }))
        .unwrap();
    from.execute(
        "player.button_add",
        &json!({ "label": "Help", "steps": [
            { "action": { "action": "set_variable", "variable": "n", "op": "toggle" } },
            { "action": { "action": "print_slide" } }
        ] }),
    )
    .unwrap();
    let preset = from.execute("course.export_player", &json!({})).unwrap();
    // Here `n` is a number.
    let mut to = made();
    let done = to
        .execute("course.import_player", &json!({ "json": preset }))
        .unwrap();
    let skipped = done["skipped"].as_array().unwrap();
    assert_eq!(skipped.len(), 1, "{skipped:?}");
    let line = skipped[0].as_str().unwrap();
    assert!(
        line.contains("Help") && line.contains("step 1") && line.contains("\"n\""),
        "{line}"
    );
    assert_eq!(to.course.player.buttons[0].steps.len(), 1);
}
