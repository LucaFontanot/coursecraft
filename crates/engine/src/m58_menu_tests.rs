//! M58: the author's own player menu through the session.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{MenuEntry, NavMode};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

/// A blank course with `slide1` to `slide3` in one scene and a menu made from it: the
/// scene's heading, when it has a title, is taken out.
fn session() -> Session {
    let mut s = Session::blank("Menu");
    ok(&mut s, "slide.add", json!({ "title": "Two" }));
    ok(&mut s, "slide.add", json!({ "title": "Three" }));
    ok(&mut s, "menu.create", json!({}));
    let heading = entries(&s)
        .iter()
        .find(|entry| entry.is_heading())
        .map(|entry| entry.id.clone());
    if let Some(id) = heading {
        ok(&mut s, "menu.entry_remove", json!({ "id": id }));
    }
    assert_eq!(entries(&s).len(), 3);
    assert!(entries(&s).iter().all(|entry| entry.level == 0));
    s
}

fn entries(s: &Session) -> &[MenuEntry] {
    s.course
        .menu
        .as_ref()
        .map_or(&[], |menu| menu.entries.as_slice())
}

fn id_at(s: &Session, index: usize) -> String {
    entries(s)[index].id.clone()
}

fn levels(s: &Session) -> Vec<u8> {
    entries(s).iter().map(|entry| entry.level).collect()
}

fn ids(s: &Session) -> Vec<String> {
    entries(s).iter().map(|entry| entry.id.clone()).collect()
}

#[test]
fn a_menu_is_made_once_and_taken_away() {
    let mut s = session();
    assert!(s.execute("menu.create", &json!({})).is_err());
    ok(
        &mut s,
        "menu.set",
        json!({ "numbered": true, "search": true }),
    );
    assert!(
        s.course
            .menu
            .as_ref()
            .is_some_and(|m| m.numbered && m.search)
    );
    ok(&mut s, "menu.remove", json!({}));
    assert!(s.course.menu.is_none());
    assert!(s.execute("menu.set", &json!({ "numbered": true })).is_err());
    s.undo().unwrap();
    assert_eq!(entries(&s).len(), 3, "undo brings it back");
}

#[test]
fn headings_links_and_slides_are_added_and_edited() {
    let mut s = session();
    let added = ok(
        &mut s,
        "menu.entry_add",
        json!({ "title": "Part one", "at": 0 }),
    );
    assert_eq!(added["id"], json!(id_at(&s, 0)));
    ok(
        &mut s,
        "menu.entry_add",
        json!({ "title": "Help", "url": "https://example.com" }),
    );
    assert_eq!(
        entries(&s).last().and_then(|entry| entry.url.as_deref()),
        Some("https://example.com")
    );
    let slide = id_at(&s, 1);
    ok(
        &mut s,
        "menu.entry_update",
        json!({ "id": slide, "title": "Start", "access": "restricted", "hidden": true }),
    );
    let entry = entries(&s)[1].clone();
    assert_eq!(entry.title, "Start");
    assert_eq!(entry.access, Some(NavMode::Restricted));
    assert!(entry.hidden);
    ok(
        &mut s,
        "menu.entry_update",
        json!({ "id": slide, "access": null }),
    );
    assert_eq!(entries(&s)[1].access, None, "null follows the course");
}

#[test]
fn a_wrong_entry_is_refused_and_changes_nothing() {
    let mut s = session();
    let before = s.course.clone();
    let id = id_at(&s, 0);
    for (command, params) in [
        ("menu.entry_add", json!({ "slide": "gone" })),
        (
            "menu.entry_add",
            json!({ "title": "x", "url": "javascript:alert(1)" }),
        ),
        ("menu.entry_add", json!({ "title": "x", "at": 99 })),
        ("menu.entry_move", json!({ "id": id, "to": 99 })),
        ("menu.entry_move", json!({ "id": "nope", "to": 0 })),
        ("menu.entry_indent", json!({ "id": id, "by": 1 })),
        ("menu.entry_indent", json!({ "id": id, "by": -1 })),
        ("menu.entry_indent", json!({ "id": id, "by": 100 })),
        ("menu.set", json!({})),
    ] {
        assert!(s.execute(command, &params).is_err(), "{command} {params}");
        assert_eq!(s.course, before, "{command} {params}");
    }
}

#[test]
fn an_entry_moves_with_what_is_under_it() {
    let mut s = session();
    let [first, second, third] = [id_at(&s, 0), id_at(&s, 1), id_at(&s, 2)];
    ok(
        &mut s,
        "menu.entry_indent",
        json!({ "id": second, "by": 1 }),
    );
    assert_eq!(levels(&s), [0, 1, 0]);
    ok(&mut s, "menu.entry_move", json!({ "id": first, "to": 1 }));
    assert_eq!(ids(&s), [third.clone(), first.clone(), second.clone()]);
    assert_eq!(levels(&s), [0, 0, 1]);
    // At the top an entry is at the first level.
    ok(&mut s, "menu.entry_move", json!({ "id": second, "to": 0 }));
    assert_eq!(ids(&s), [second, third, first]);
    assert_eq!(levels(&s), [0, 0, 0]);
}

#[test]
fn a_deleted_slide_takes_its_entry_and_undo_brings_it_back() {
    let mut s = session();
    let first = id_at(&s, 0);
    let second = id_at(&s, 1);
    ok(
        &mut s,
        "menu.entry_indent",
        json!({ "id": second, "by": 1 }),
    );
    let slide = entries(&s)[0].slide.clone().unwrap();
    ok(&mut s, "slide.delete", json!({ "slide": slide }));
    assert!(!ids(&s).contains(&first));
    assert_eq!(levels(&s), [0, 0], "what was under it moves up");
    s.undo().unwrap();
    assert_eq!(levels(&s), [0, 1, 0]);
    assert_eq!(id_at(&s, 0), first);
}

#[test]
fn missing_slides_go_next_to_their_neighbours() {
    let mut s = session();
    let second = id_at(&s, 1);
    let slide = entries(&s)[1].slide.clone();
    ok(&mut s, "menu.entry_remove", json!({ "id": second }));
    assert_eq!(ok(&mut s, "menu.add_missing", json!({}))["added"], json!(1));
    assert_eq!(entries(&s)[1].slide, slide);
    assert_eq!(ok(&mut s, "menu.add_missing", json!({}))["added"], json!(0));
}

#[test]
fn the_menu_goes_with_its_last_entry() {
    let mut s = session();
    for id in ids(&s) {
        ok(&mut s, "menu.entry_remove", json!({ "id": id }));
    }
    assert!(s.course.menu.is_none());
}
