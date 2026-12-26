//! M58: the author's own player menu: its JSON, its outline and its checks.

use serde_json::{Value as Json, json};

use crate::{
    Course, MAX_MENU_ENTRIES, MAX_MENU_LEVEL, MenuEntry, MenuNumbers, PlayerMenu, Severity,
};

fn course(player: &Json, menu: Option<Json>) -> Course {
    let mut raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "M58",
        "player": player,
        "scenes": [
            { "id": "sc1", "title": "First", "slides": [
                { "id": "s1", "title": "One", "duration_ms": 5000 },
                { "id": "s2", "title": "Two", "duration_ms": 5000, "hide_from_menu": true }
            ] },
            { "id": "sc2", "title": "", "slides": [
                { "id": "s3", "title": "Three", "duration_ms": 5000 }
            ] }
        ]
    });
    if let Some(menu) = menu {
        raw["menu"] = menu;
    }
    Course::from_json(&raw.to_string()).expect("course")
}

fn outline(levels: &[(&str, u8)]) -> PlayerMenu {
    PlayerMenu {
        entries: levels
            .iter()
            .map(|(id, level)| MenuEntry {
                id: (*id).to_owned(),
                title: (*id).to_owned(),
                level: *level,
                ..MenuEntry::default()
            })
            .collect(),
        ..PlayerMenu::default()
    }
}

fn levels(menu: &PlayerMenu) -> Vec<(&str, u8)> {
    menu.entries
        .iter()
        .map(|entry| (entry.id.as_str(), entry.level))
        .collect()
}

fn menu_errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error && issue.path.contains("menu"))
        .map(|issue| issue.message)
        .collect()
}

#[test]
fn a_course_without_a_menu_of_its_own_saves_nothing_about_it() {
    let course = course(&json!({}), None);
    assert!(course.menu.is_none());
    assert!(course.menu_tree().is_none());
    let saved = serde_json::to_value(&course).expect("json");
    assert!(saved.get("menu").is_none());
}

#[test]
fn a_menu_saves_only_what_the_author_set() {
    let menu = json!({ "entries": [
        { "id": "m1", "title": "Part" },
        { "id": "m2", "slide": "s1", "access": "locked", "hidden": true, "level": 1 },
        { "id": "m3", "title": "Help", "url": "https://example.com" }
    ] });
    let course = course(&json!({}), Some(menu.clone()));
    let saved = serde_json::to_value(&course).expect("json");
    assert_eq!(saved.get("menu"), Some(&menu));
    assert!(
        menu_errors(&course).is_empty(),
        "{:?}",
        menu_errors(&course)
    );
}

#[test]
fn a_menu_without_entries_is_the_list_of_scenes() {
    let course = course(&json!({}), Some(json!({ "entries": [] })));
    assert!(course.menu.is_some());
    assert!(course.menu_tree().is_none());
}

#[test]
fn the_first_menu_says_what_the_scenes_say() {
    let mut course = course(&json!({}), None);
    let menu = course.menu_from_scenes();
    let rows: Vec<(&str, Option<&str>, bool, u8)> = menu
        .entries
        .iter()
        .map(|e| (e.title.as_str(), e.slide.as_deref(), e.hidden, e.level))
        .collect();
    assert_eq!(
        rows,
        [
            ("First", None, false, 0),
            ("", Some("s1"), false, 1),
            ("", Some("s2"), false, 1),
            ("", Some("s3"), false, 0),
        ],
        "a scene without a title has no heading"
    );
    course.menu = Some(menu);
    assert!(menu_errors(&course).is_empty());
    assert!(course.slides_missing_from_menu().is_empty());
    let menu = course.menu.as_ref().expect("menu");
    assert_eq!(course.menu_entry_title(&menu.entries[1]), "One");
}

#[test]
fn a_hidden_entry_takes_what_is_under_it_along() {
    let mut menu = outline(&[("a", 0), ("a1", 1), ("a11", 2), ("a2", 1), ("b", 0)]);
    menu.entries[1].hidden = true;
    let shown: Vec<&str> = menu.visible().map(|entry| entry.id.as_str()).collect();
    assert_eq!(shown, ["a", "a2", "b"]);
}

#[test]
fn what_was_under_a_removed_entry_moves_up() {
    let mut menu = outline(&[
        ("a", 0),
        ("a1", 1),
        ("a11", 2),
        ("a2", 1),
        ("b", 0),
        ("b1", 1),
    ]);
    menu.remove_entries(|entry| entry.id == "a" || entry.id == "a1");
    assert_eq!(levels(&menu), [("a11", 0), ("a2", 0), ("b", 0), ("b1", 1)]);
}

#[test]
fn an_entry_ends_where_the_next_of_its_level_starts() {
    let menu = outline(&[("a", 0), ("a1", 1), ("a11", 2), ("a2", 1), ("b", 0)]);
    assert_eq!(menu.end_of(0), 4);
    assert_eq!(menu.end_of(1), 3);
    assert_eq!(menu.end_of(4), 5);
    assert_eq!(menu.end_of(99), 5);
}

#[test]
fn gaps_in_the_levels_close() {
    let mut menu = outline(&[("a", 3), ("b", 200), ("c", 2)]);
    menu.close_gaps();
    assert_eq!(levels(&menu), [("a", 0), ("b", 1), ("c", 2)]);
}

#[test]
fn numbers_follow_the_outline() {
    let mut numbers = MenuNumbers::default();
    let all: Vec<String> = [0, 1, 1, 0, 1, 2]
        .into_iter()
        .map(|level| numbers.next(level))
        .collect();
    assert_eq!(all, ["1", "1.1", "1.2", "2", "2.1", "2.1.1"]);
}

#[test]
fn a_deleted_slide_leaves_the_menu() {
    let mut course = course(
        &json!({}),
        Some(json!({ "entries": [
            { "id": "m1", "slide": "s1" },
            { "id": "m2", "slide": "s3", "level": 1 }
        ] })),
    );
    course.drop_menu_references(|slide| slide == "s1");
    assert_eq!(
        course.menu.as_ref().map(levels),
        Some(vec![("m2", 0)]),
        "what was under it moves up"
    );
    course.drop_menu_references(|slide| slide == "s3");
    assert!(course.menu.is_none(), "an empty menu goes");
}

#[test]
fn slides_the_menu_lacks_are_found() {
    let course = course(
        &json!({}),
        Some(json!({ "entries": [{ "id": "m1", "slide": "s1" }] })),
    );
    assert_eq!(course.slides_missing_from_menu(), ["s3"], "s2 is hidden");
}

#[test]
fn wrong_entries_are_errors() {
    for (entries, about) in [
        (json!([{ "id": "m1" }]), "needs a title"),
        (json!([{ "id": "m1", "slide": "gone" }]), "not in a scene"),
        (
            json!([{ "id": "m1", "title": "x", "url": "javascript:alert(1)" }]),
            "http, https or mailto",
        ),
        (
            json!([{ "id": "m1", "slide": "s1", "url": "https://example.com" }]),
            "not both",
        ),
        (
            json!([{ "id": "m1", "title": "x", "access": "free" }]),
            "has an access",
        ),
        (
            json!([{ "id": "m1", "slide": "s1" }, { "id": "m1", "slide": "s3" }]),
            "duplicated",
        ),
        (
            json!([{ "id": "m1", "slide": "s1" }, { "id": "m2", "slide": "s3", "level": 2 }]),
            "one level under",
        ),
        (
            json!([{ "id": "m1", "slide": "s1", "level": 255 }]),
            "one level under",
        ),
    ] {
        let course = course(&json!({}), Some(json!({ "entries": entries })));
        let errors = menu_errors(&course);
        assert!(
            errors.iter().any(|message| message.contains(about)),
            "{about}: {errors:?}"
        );
    }
}

#[test]
fn a_menu_of_hostile_size_is_one_error() {
    let mut course = course(&json!({}), None);
    course.menu = Some(PlayerMenu {
        entries: vec![
            MenuEntry {
                level: MAX_MENU_LEVEL,
                ..MenuEntry::default()
            };
            MAX_MENU_ENTRIES + 1
        ],
        ..PlayerMenu::default()
    });
    assert_eq!(menu_errors(&course).len(), 1);
}

#[test]
fn a_slide_with_no_way_out_but_a_locked_menu_is_warned_about() {
    let warned = |access: &str| {
        let course = course(
            &json!({ "show_nav": false }),
            Some(json!({ "entries": [
                { "id": "m1", "slide": "s1" },
                { "id": "m2", "slide": "s3", "access": access }
            ] })),
        );
        let first = course.slide("s1").expect("slide").clone();
        !crate::validate::player_buttons::menu_leads_on(&course, &first)
    };
    assert!(!warned("free"));
    assert!(warned("locked"));
    assert!(warned("restricted"));
}

#[test]
fn a_heading_goes_with_the_last_slide_under_it() {
    let mut course = course(
        &json!({}),
        Some(json!({ "entries": [
            { "id": "h1", "title": "Part" },
            { "id": "h2", "title": "Chapter", "level": 1 },
            { "id": "m1", "slide": "s1", "level": 2 },
            { "id": "h3", "title": "With a link" },
            { "id": "m2", "slide": "s1", "level": 1 },
            { "id": "m3", "title": "Help", "url": "https://example.com", "level": 1 },
            { "id": "h4", "title": "Empty already" },
            { "id": "h5", "title": "Last" },
            { "id": "m4", "slide": "s3", "level": 1 }
        ] })),
    );
    course.drop_menu_references(|slide| slide == "s1");
    assert_eq!(
        course.menu.as_ref().map(levels),
        Some(vec![("h3", 0), ("m3", 1), ("h4", 0), ("h5", 0), ("m4", 1)])
    );
    let scoped = course
        .scoped_for_publish(&crate::PublishScope::Scene("sc1".to_owned()))
        .expect("scope");
    assert_eq!(
        scoped.menu.as_ref().map(levels),
        Some(vec![("h3", 0), ("m3", 1), ("h4", 0)])
    );
}

#[test]
fn the_checker_says_which_slides_the_menu_does_not_show() {
    let warnings = |entries: Json| -> Vec<String> {
        course(&json!({}), Some(json!({ "entries": entries })))
            .validate()
            .into_iter()
            .filter(|issue| issue.severity == Severity::Warning && issue.path.contains("menu"))
            .map(|issue| issue.message)
            .collect()
    };
    let all = json!([{ "id": "m1", "slide": "s1" }, { "id": "m3", "slide": "s3" }]);
    assert!(warnings(all).is_empty(), "s2 is hidden from navigation");
    let one = warnings(json!([{ "id": "m1", "slide": "s1" }]));
    assert!(
        one.iter()
            .any(|message| message.contains("1 of its slides")),
        "{one:?}"
    );
    let hidden = warnings(json!([{ "id": "m2", "slide": "s2" }]));
    assert!(
        hidden.iter().any(|message| message.contains("is empty")),
        "{hidden:?}"
    );
}
