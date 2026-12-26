//! Tests for scrolling text boxes.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::Course;
use coursecraft_logic::Input;
use egui::{Event, Key, Modifiers, RawInput};
use serde_json::json;

use super::*;
use crate::focus::{FocusManager, FocusTarget};

fn course(text: &str) -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1, "id": "c", "title": "Course",
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [{
                "id": "s1", "title": "Slide",
                "objects": [{
                    "id": "t", "frame": { "x": 100.0, "y": 100.0, "w": 300.0, "h": 90.0 },
                    "kind": { "type": "text", "text": text, "autofit": "scroll",
                        "style": { "font": "Inter", "size": 20.0, "color": "#000000" } }
                }]
            }] }]
        })
        .to_string(),
    )
    .expect("course")
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("player");
    player.handle(&Input::Start);
    player
}

fn in_frame<R>(ctx: &Context, events: Vec<Event>, mut run: impl FnMut(&mut egui::Ui) -> R) -> R {
    let mut result = None;
    let raw = RawInput {
        events,
        ..Default::default()
    };
    let output = ctx.run_ui(raw, |ui| result = Some(run(ui)));
    output.drop_without_applying_deltas();
    result.expect("the frame ran")
}

fn measured(ctx: &Context, player: &Player<'_>) -> Option<ScrolledText> {
    in_frame(ctx, Vec::new(), |ui| {
        live(ui.ctx(), player, "t").map(|(_, text)| text)
    })
}

#[test]
fn long_text_scrolls_and_short_text_does_not() {
    let ctx = Context::default();
    let short = course("One line");
    assert_eq!(measured(&ctx, &started(&short)), None);

    let long = course(&"Several words to fill the lines. ".repeat(40));
    let mut player = started(&long);
    let top = measured(&ctx, &player).expect("scrolls");
    assert!(top.content_height > 200.0, "{top:?}");
    assert!(top.thumb.is_some());
    assert!(top.offset.abs() < 0.01);

    // The runtime does not know the height; the drawing stops at the last line.
    player.handle(&Input::PanelScrolled {
        object: "t".into(),
        offset: 19_000.0,
    });
    let end = measured(&ctx, &player).expect("scrolls");
    assert!(
        (end.offset - (end.content_height - 90.0)).abs() < 0.5,
        "{end:?}"
    );
}

#[test]
fn the_end_key_scrolls_focused_text_to_its_last_line() {
    let ctx = Context::default();
    let long = course(&"Several words to fill the lines. ".repeat(40));
    let player = started(&long);
    assert!(player.keyboard_objects().contains(&"t".to_owned()));
    let mut focus = FocusManager::new();
    let key = |key| Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    };
    let mut drawer = false;
    let mut step = |focus: &mut FocusManager, events| {
        in_frame(&ctx, events, |ui| {
            focus.update(ui, &player, true, false, &mut drawer, None)
        })
    };
    step(&mut focus, Vec::new());
    step(&mut focus, vec![key(Key::Tab)]);
    assert_eq!(focus.focused(), Some(&FocusTarget::Object("t".into())));
    assert!(focus.captures_arrow(Key::ArrowUp) && focus.captures_arrow(Key::ArrowDown));
    assert!(!focus.captures_arrow(Key::ArrowLeft) && !focus.captures_arrow(Key::ArrowRight));
    let inputs = step(&mut focus, vec![key(Key::End)]);
    assert!(
        inputs.iter().any(|input| matches!(
            input,
            Input::PanelScrolled { object, offset } if object == "t" && *offset > 100.0
        )),
        "{inputs:?}"
    );
}

#[test]
fn paper_shows_the_whole_text() {
    let long = course(&"Several words to fill the lines. ".repeat(40));
    let mut items = crate::compose::compose(&started(&long));
    fit_whole_text(&mut items);
    assert!(items.iter().any(|item| matches!(
        item.visual,
        Visual::Text {
            autofit: Autofit::Shrink,
            scroll: None,
            ..
        }
    )));
}
