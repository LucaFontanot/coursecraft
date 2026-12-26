//! M58: the author's own player menu in play.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::Course;
use serde_json::{Value as Json, json};

use crate::{Effect, Input, MenuTarget, Player};

fn course(player: Json, menu: Json) -> Course {
    let question = |id: &str| {
        json!({ "id": id, "title": id, "question": {
            "kind": "multiple_choice", "prompt": "P", "points": 10,
            "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]
        } })
    };
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Menu",
        "player": player,
        "menu": menu,
        "banks": [{ "id": "bank", "title": "Bank", "slides": [question("q1"), question("q2")] }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            { "id": "s2", "title": "Two", "duration_ms": 5000 },
            { "id": "s3", "title": "Three", "duration_ms": 5000 },
            { "id": "draw", "title": "Draw", "draw": { "bank": "bank", "count": 2 } }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn slide<'p>(player: &'p Player<'_>) -> &'p str {
    player.current_slide().map_or("", |s| s.id.as_str())
}

fn go(player: &mut Player<'_>, slide: &str) -> Vec<Effect> {
    player.handle(&Input::GoTo {
        slide: slide.into(),
    })
}

fn entries() -> Json {
    json!([
        { "id": "m1", "title": "Part" },
        { "id": "m2", "slide": "s3", "level": 1 },
        { "id": "m3", "slide": "s1", "title": "Start", "level": 1 },
        { "id": "m4", "title": "Help", "url": "https://example.com" }
    ])
}

#[test]
fn without_a_tree_there_are_no_rows() {
    let c = course(json!({}), json!({ "entries": [] }));
    let mut p = started(&c);
    assert!(p.menu_rows().is_none());
    go(&mut p, "s3");
    assert_eq!(slide(&p), "s3");
}

#[test]
fn the_rows_follow_the_tree_and_not_the_scenes() {
    let c = course(json!({}), json!({ "numbered": true, "entries": entries() }));
    let p = started(&c);
    let rows = p.menu_rows().expect("rows");
    let seen: Vec<(Option<&str>, &str, bool, bool)> = rows
        .iter()
        .map(|r| (r.number.as_deref(), r.title, r.current, r.open))
        .collect();
    assert_eq!(
        seen,
        [
            (Some("1"), "Part", false, false),
            (Some("1.1"), "Three", false, true),
            (Some("1.2"), "Start", true, true),
            (Some("2"), "Help", false, true),
        ]
    );
    assert_eq!(rows[0].target, MenuTarget::Heading);
    assert_eq!(rows[3].target, MenuTarget::Link("https://example.com"));
}

#[test]
fn a_hidden_entry_is_left_out_with_what_is_under_it() {
    let c = course(
        json!({}),
        json!({ "numbered": true, "entries": [
            { "id": "m1", "title": "Part", "hidden": true },
            { "id": "m2", "slide": "s1", "level": 1 },
            { "id": "m3", "slide": "s2" }
        ] }),
    );
    let p = started(&c);
    let rows = p.menu_rows().expect("rows");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].number.as_deref(), Some("1"));
}

#[test]
fn a_draw_slide_stands_for_the_questions_it_drew() {
    let c = course(
        json!({}),
        json!({ "entries": [{ "id": "m1", "slide": "draw", "title": "Quiz", "access": "locked" }] }),
    );
    let mut p = started(&c);
    let rows = p.menu_rows().expect("rows");
    assert_eq!(rows.len(), 2);
    assert_ne!(rows[0].key, rows[1].key);
    assert!(rows.iter().all(|r| r.title != "Quiz" && !r.open));
    let MenuTarget::Slide(question) = rows[0].target else {
        panic!("a slide")
    };
    go(&mut p, &question.id);
    assert_eq!(
        slide(&p),
        "s1",
        "the access of the draw slide's entry holds"
    );
}

#[test]
fn an_entry_has_its_own_access() {
    let c = course(
        json!({ "navigation": "locked" }),
        json!({ "entries": [
            { "id": "m1", "slide": "s1" },
            { "id": "m2", "slide": "s2", "access": "restricted" },
            { "id": "m3", "slide": "s3", "access": "free" }
        ] }),
    );
    let mut p = started(&c);
    let effects = go(&mut p, "s2");
    assert!(effects.iter().any(|e| matches!(e, Effect::Warning { .. })));
    assert_eq!(slide(&p), "s1");
    go(&mut p, "s3");
    assert_eq!(slide(&p), "s3");
    p.handle(&Input::Previous);
    assert_eq!(slide(&p), "s2");
    p.handle(&Input::Previous);
    go(&mut p, "s2");
    assert_eq!(slide(&p), "s2", "a visited slide opens");
    go(&mut p, "s1");
    assert_eq!(slide(&p), "s2", "the course's own mode holds for the rest");
}

#[test]
fn a_link_opens_only_from_a_shown_entry_of_a_usable_menu() {
    let link = |player: Json, hidden: bool, id: &str| {
        let c = course(
            player,
            json!({ "entries": [
                { "id": "m1", "slide": "s1" },
                { "id": "m2", "title": "Help", "url": "https://example.com", "hidden": hidden }
            ] }),
        );
        let mut p = started(&c);
        p.handle(&Input::OpenMenuLink { entry: id.into() })
            .iter()
            .any(|e| matches!(e, Effect::OpenUrl { url, .. } if url == "https://example.com"))
    };
    assert!(link(json!({}), false, "m2"));
    assert!(!link(json!({}), true, "m2"));
    assert!(!link(json!({}), false, "m1"));
    assert!(!link(json!({}), false, "nope"));
    assert!(!link(json!({ "show_menu": false }), false, "m2"));
}

#[test]
fn the_menu_built_ins_count_the_slides_the_tree_lists() {
    let c = course(
        json!({}),
        json!({ "entries": [{ "id": "m1", "slide": "s2" }, { "id": "m2", "slide": "s3" }] }),
    );
    let text = "%Menu.SlideNumber%/%Menu.TotalSlides% %Menu.SlidesViewed%";
    let mut p = started(&c);
    assert_eq!(p.display_text(text), "0/2 0");
    p.handle(&Input::Next);
    assert_eq!(p.display_text(text), "1/2 1");
}

#[test]
fn a_slide_that_is_not_counted_has_no_number() {
    let mut c = course(json!({}), json!({ "numbered": true, "entries": entries() }));
    let slide = c.slide_mut("s3").expect("slide");
    slide.player = serde_json::from_value(json!({ "uncounted": true })).expect("player");
    let p = started(&c);
    let numbers: Vec<Option<String>> = p
        .menu_rows()
        .expect("rows")
        .into_iter()
        .map(|row| row.number)
        .collect();
    assert_eq!(
        numbers,
        [Some("1".into()), None, Some("1.1".into()), Some("2".into())]
    );
}

#[test]
fn a_slide_hidden_from_navigation_is_not_in_the_menu_of_ones_own() {
    let mut c = course(
        json!({}),
        json!({ "entries": [
            { "id": "m1", "slide": "s1" },
            { "id": "m2", "slide": "s2", "access": "locked" },
            { "id": "m3", "slide": "s3", "level": 1 },
            { "id": "m4", "slide": "draw" }
        ] }),
    );
    let keys = |c: &Course| -> Vec<String> {
        let rows = started(c).menu_rows().expect("rows");
        rows.into_iter().map(|row| row.entry.id.clone()).collect()
    };
    assert_eq!(keys(&c), ["m1", "m2", "m3", "m4", "m4"]);
    for hidden in ["s2", "draw"] {
        c.slide_mut(hidden).expect("slide").hide_from_menu = true;
    }
    assert_eq!(keys(&c), ["m1", "m3"], "what is under it stays");
    let p = started(&c);
    assert_eq!(p.display_text("%Menu.TotalSlides%"), "2");
    assert!(p.can_go_to("s2"), "as a slide that no shown entry names");
}

#[test]
fn entries_under_a_slide_hidden_from_navigation_keep_their_numbers() {
    let mut c = course(
        json!({}),
        json!({ "numbered": true, "entries": [
            { "id": "m1", "slide": "s1" },
            { "id": "m2", "slide": "s2" },
            { "id": "m3", "slide": "s3", "level": 1 }
        ] }),
    );
    c.slide_mut("s2").expect("slide").hide_from_menu = true;
    let p = started(&c);
    let numbers: Vec<Option<String>> = p
        .menu_rows()
        .expect("rows")
        .into_iter()
        .map(|row| row.number)
        .collect();
    assert_eq!(numbers, [Some("1".into()), Some("1.1".into())]);
}
