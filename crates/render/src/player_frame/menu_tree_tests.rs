//! M58: the author's own menu in the drawer: rows, search, focus and screen reader.

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use egui::{Event, Pos2, Rect, pos2, vec2};
use serde_json::{Value as Json, json};

use super::PlayerFrame;
use super::tests::with_releases;
use crate::access::{AccessRole, announcement, build_access_tree};
use crate::drawer::{DrawerTab, DrawerView, visible_menu_rows};
use crate::focus::{ChromeButton, FocusManager, FocusTarget};
use crate::view::SlideView;

fn course(menu: Json) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Menu",
        "menu": menu,
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            { "id": "s2", "title": "Two", "duration_ms": 5000 },
            { "id": "s3", "title": "Three", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

fn tree() -> Json {
    json!({ "numbered": true, "search": true, "entries": [
        { "id": "m1", "title": "Part" },
        { "id": "m2", "slide": "s3", "level": 1 },
        { "id": "m3", "slide": "s1", "level": 1 },
        { "id": "m4", "title": "Help", "url": "https://example.com" },
        { "id": "m5", "slide": "s2", "access": "locked" }
    ] })
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn keys(player: &Player<'_>, query: &str) -> Vec<String> {
    visible_menu_rows(player, query)
        .expect("a tree")
        .into_iter()
        .map(|row| row.key)
        .collect()
}

fn run(
    ctx: &egui::Context,
    frame: &mut PlayerFrame,
    view: &mut SlideView,
    player: &Player<'_>,
    time: &mut f64,
    events: Vec<Event>,
) -> Vec<Input> {
    *time += 0.1;
    let raw = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1280.0, 720.0))),
        time: Some(*time),
        events: with_releases(events),
        ..Default::default()
    };
    let mut inputs = Vec::new();
    ctx.run_ui(raw, |ui| {
        inputs = frame.show(ui, player, view, None).inputs;
    })
    .drop_without_applying_deltas();
    inputs
}

fn click(pos: Pos2) -> Vec<Event> {
    let button = |pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::default(),
    };
    vec![Event::PointerMoved(pos), button(true), button(false)]
}

#[test]
fn a_search_keeps_a_match_with_what_is_over_and_under_it() {
    let course = course(tree());
    let player = started(&course);
    assert_eq!(keys(&player, "  "), ["m1", "m2", "m3", "m4", "m5"]);
    assert_eq!(keys(&player, "THREE"), ["m1", "m2"]);
    assert_eq!(keys(&player, "part"), ["m1", "m2", "m3"]);
    assert!(keys(&player, "nothing like it").is_empty());
}

#[test]
fn a_search_does_nothing_where_the_menu_has_no_search_field() {
    let mut menu = tree();
    menu["search"] = json!(false);
    let course = course(menu);
    assert_eq!(keys(&started(&course), "three").len(), 5);
}

#[test]
fn headings_are_not_stops_of_the_keyboard() {
    let course = course(tree());
    let player = started(&course);
    let mut focus = FocusManager::new();
    focus.rebuild(&player, true, true, true);
    let rows: Vec<&ChromeButton> = focus
        .list()
        .iter()
        .filter_map(|target| match target {
            FocusTarget::Chrome(
                button @ (ChromeButton::MenuRow(_)
                | ChromeButton::MenuSearch
                | ChromeButton::DrawerRow(_)),
            ) => Some(button),
            _ => None,
        })
        .collect();
    let row = |key: &str| ChromeButton::MenuRow(key.to_owned());
    assert_eq!(
        rows,
        [
            &ChromeButton::MenuSearch,
            &row("m2"),
            &row("m3"),
            &row("m4"),
            &row("m5"),
        ]
    );
}

#[test]
fn rows_open_slides_and_links_and_a_locked_one_does_nothing() {
    let course = course(tree());
    let player = started(&course);
    let ctx = egui::Context::default();
    crate::install_fonts(&ctx);
    let (mut frame, mut view, mut time) = (PlayerFrame::new(), SlideView::new(), 0.0);
    frame.open_drawer();
    for _ in 0..6 {
        run(&ctx, &mut frame, &mut view, &player, &mut time, Vec::new());
    }
    let mut press = |key: &str| {
        let at = frame
            .chrome_rect(&ChromeButton::MenuRow(key.to_owned()))
            .expect("a row")
            .center();
        run(&ctx, &mut frame, &mut view, &player, &mut time, click(at))
    };
    assert!(press("m5").is_empty(), "locked");
    assert!(press("m3").is_empty(), "on screen already");
    assert_eq!(press("m4"), [Input::OpenMenuLink { entry: "m4".into() }]);
    assert_eq!(press("m2"), [Input::GoTo { slide: "s3".into() }]);
}

#[test]
fn a_screen_reader_reads_the_outline_in_order() {
    let course = course(tree());
    let player = started(&course);
    let ctx = egui::Context::default();
    crate::install_fonts(&ctx);
    let (mut frame, mut view, mut time) = (PlayerFrame::new(), SlideView::new(), 0.0);
    frame.open_drawer();
    for _ in 0..6 {
        run(&ctx, &mut frame, &mut view, &player, &mut time, Vec::new());
    }
    assert_eq!(frame.drawer_view().effective_tab(&course), DrawerTab::Menu);
    let tree = build_access_tree(&player, &frame, view.last_items(), false, false);
    let rows: Vec<(AccessRole, String, bool)> = tree
        .nodes
        .iter()
        .filter(|node| node.key.contains("menu-row"))
        .map(|node| (node.role, node.label.clone(), node.disabled))
        .collect();
    assert_eq!(
        rows,
        [
            (AccessRole::Text, "1 Part".to_owned(), false),
            (AccessRole::Button, "1.1 Three".to_owned(), false),
            (AccessRole::Button, "1.2 One".to_owned(), false),
            (AccessRole::Link, "2 Help".to_owned(), false),
            (AccessRole::Button, "3 Two".to_owned(), true),
        ]
    );
}

#[test]
fn a_screen_reader_does_not_read_a_fixed_menu_under_an_enlarged_picture() {
    let mut raw: Json =
        serde_json::from_str(&course(tree()).to_json().expect("json")).expect("a value");
    raw["player"] = json!({ "layout": "sidebar" });
    raw["scenes"][0]["slides"][0]["objects"] = json!([{
        "id": "pic",
        "kind": { "type": "image", "src": "a.png", "alt": "A picture", "zoomable": true },
        "frame": { "x": 0, "y": 0, "w": 100, "h": 100 }
    }]);
    let course = Course::from_json(&raw.to_string()).expect("course");
    let mut player = started(&course);
    let ctx = egui::Context::default();
    crate::install_fonts(&ctx);
    let (mut frame, mut view, mut time) = (PlayerFrame::new(), SlideView::new(), 0.0);
    let mut rows = |player: &Player<'_>| {
        for _ in 0..6 {
            run(&ctx, &mut frame, &mut view, player, &mut time, Vec::new());
        }
        assert!(frame.drawer_rect().is_some(), "the menu stays on screen");
        build_access_tree(player, &frame, view.last_items(), false, false)
            .nodes
            .iter()
            .filter(|node| node.key.contains("menu-row"))
            .count()
    };
    assert_eq!(rows(&player), 5);
    player.handle(&Input::Click {
        object: "pic".into(),
    });
    assert_eq!(player.zoomed_object(), Some("pic"));
    assert_eq!(rows(&player), 0);
}

#[test]
fn a_search_that_finds_nothing_says_so_in_the_menu_and_the_glossary() {
    let mut course = course(tree());
    course.glossary = serde_json::from_value(json!([
        { "id": "g1", "term": "Term", "definition": "What it means" }
    ]))
    .expect("glossary");
    course
        .strings
        .insert("nothingFound".to_owned(), "No match".to_owned());
    let player = started(&course);
    let ctx = egui::Context::default();
    crate::install_fonts(&ctx);
    for (tab, search) in [
        (DrawerTab::Menu, ChromeButton::MenuSearch),
        (DrawerTab::Glossary, ChromeButton::GlossarySearch),
    ] {
        let (mut frame, mut view, mut time) = (PlayerFrame::new(), SlideView::new(), 0.0);
        frame.open_drawer();
        let mut read = |query: &str| {
            frame.drawer_view = DrawerView {
                tab,
                query: query.to_owned(),
                menu_query: query.to_owned(),
                ..DrawerView::default()
            };
            for _ in 0..6 {
                run(&ctx, &mut frame, &mut view, &player, &mut time, Vec::new());
            }
            assert!(frame.chrome_rect(&search).is_some());
            build_access_tree(&player, &frame, view.last_items(), false, false)
        };
        let found = read("t");
        assert!(found.nodes.iter().all(|node| node.label != "No match"));
        let nothing = read("zzz");
        let said = nothing.nodes.iter().filter(|node| node.label == "No match");
        assert_eq!(said.count(), 1);
        assert_eq!(
            announcement(Some(&found), &nothing, &player).as_deref(),
            Some("No match")
        );
        assert_eq!(announcement(Some(&nothing), &nothing, &player), None);
    }
}
