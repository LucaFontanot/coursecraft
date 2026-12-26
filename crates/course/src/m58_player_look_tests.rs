//! M58: the player's layouts, own colours, corners and font: their JSON and checks.

use serde_json::{Value as Json, json};

use crate::{Course, MAX_PLAYER_RADIUS, PlayerLayout, Severity};

fn course(player: &Json, theme: &Json) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "M58",
        "player": player,
        "theme": theme,
        "scenes": [{ "id": "sc1", "title": "First", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn error_paths(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| issue.path)
        .collect()
}

#[test]
fn a_course_without_a_look_of_its_own_saves_none() {
    let course = course(&json!({}), &json!({ "player": { "bar": "#123456" } }));
    let saved = serde_json::to_value(&course.theme.player).expect("json");
    assert_eq!(saved, json!({ "bar": "#123456", "bar_text": "#FFFFFF" }));
    let colors = course.theme.player_colors();
    assert_eq!(colors.bar.0, "#123456");
    assert_eq!(colors.accent, &course.theme.accent);
    assert!(colors.ground.is_none() && colors.panel.is_none());
    assert_eq!(course.theme.player_font(), None);
}

#[test]
fn layouts_keep_their_names() {
    for (name, layout, side) in [
        ("sidebar", PlayerLayout::Sidebar, true),
        ("sidebar_right", PlayerLayout::SidebarRight, true),
        ("top_bar", PlayerLayout::TopBar, false),
    ] {
        let course = course(&json!({ "layout": name }), &json!({}));
        assert_eq!(course.player.layout, layout);
        assert_eq!(layout.has_side_menu(), side);
        assert_eq!(serde_json::to_value(layout).expect("json"), json!(name));
    }
}

#[test]
fn the_colours_can_come_from_the_theme() {
    let course = course(
        &json!({}),
        &json!({
            "background": "#102030",
            "text": "#F0F0F0",
            "player": { "colors": "theme", "accent": "#FF0000", "theme_font": true }
        }),
    );
    let colors = course.theme.player_colors();
    assert_eq!(colors.bar.0, "#102030");
    assert_eq!(colors.panel_text.map(|c| c.0.as_str()), Some("#F0F0F0"));
    assert_eq!(colors.accent, &course.theme.accent, "its own accent waits");
    assert_eq!(course.theme.player_font(), Some(course.theme.font.as_str()));
}

#[test]
fn bad_colours_and_corners_are_errors() {
    let course = course(
        &json!({}),
        &json!({ "player": { "panel": "red", "radius": MAX_PLAYER_RADIUS + 1 } }),
    );
    let paths = error_paths(&course);
    for field in ["theme/player/panel", "theme/player/radius"] {
        assert!(
            paths.iter().any(|p| p.contains(field)),
            "{field}: {paths:?}"
        );
    }
}

#[test]
fn the_players_font_is_a_used_font_in_both_weights() {
    let course = course(&json!({}), &json!({ "player": { "font": "Example Sans" } }));
    let used = crate::used_font_weights(&course);
    for weight in [400, 700] {
        assert!(
            used.contains(&("Example Sans".to_owned(), weight, false)),
            "{used:?}"
        );
    }
}

#[test]
fn size_and_backdrop_save_only_what_the_author_set() {
    let settings: crate::PlayerSettings =
        serde_json::from_value(serde_json::json!({})).expect("settings");
    let saved = serde_json::to_value(&settings).expect("json");
    assert!(saved.get("size").is_none() && saved.get("backdrop").is_none());
    let settings: crate::PlayerSettings =
        serde_json::from_value(serde_json::json!({ "size": "fill", "backdrop": "media/a.png" }))
            .expect("settings");
    assert_eq!(settings.size, crate::PlayerSize::Fill);
    let saved = serde_json::to_value(&settings).expect("json");
    assert_eq!(saved["size"], "fill");
    assert_eq!(saved["backdrop"], "media/a.png");
}
