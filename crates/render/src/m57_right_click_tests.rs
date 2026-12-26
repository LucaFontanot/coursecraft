//! M57: the slide view turns a right click and a long press into `Input::RightClick`.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use egui::{Event, Modifiers, PointerButton, TouchDeviceId, TouchId, TouchPhase};
use serde_json::json;

use crate::SlideView;

fn course(event: &str) -> Course {
    serde_json::from_value(json!({
        "schema_version": coursecraft_course::SCHEMA_VERSION,
        "id": "m57-right-click",
        "title": "Right click",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [{
                "id": "s1",
                "title": "Slide",
                "duration_ms": 5000,
                "objects": [{
                    "id": "go",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 100.0, "y": 100.0, "w": 200.0, "h": 100.0 }
                }],
                "triggers": [{
                    "when": { "event": event, "object": "go" },
                    "action": { "action": "submit_results" }
                }]
            }]
        }]
    }))
    .expect("course")
}

fn frame(
    ctx: &egui::Context,
    view: &mut SlideView,
    player: &Player<'_>,
    events: Vec<Event>,
    time_s: f64,
) -> Vec<Input> {
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(1280.0, 720.0),
        )),
        time: Some(time_s),
        events,
        ..Default::default()
    };
    let mut inputs = Vec::new();
    let out = ctx.run_ui(raw, |ui| {
        inputs = view.show(ui, player, None);
    });
    out.drop_without_applying_deltas();
    inputs
}

fn button(button: PointerButton, pressed: bool) -> Event {
    Event::PointerButton {
        pos: egui::pos2(200.0, 150.0),
        button,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn touch(phase: TouchPhase) -> Event {
    Event::Touch {
        device_id: TouchDeviceId(0),
        id: TouchId(0),
        phase,
        pos: egui::pos2(200.0, 150.0),
        force: None,
    }
}

fn right_click() -> Input {
    Input::RightClick {
        object: "go".into(),
    }
}

/// The clicks of a press at 1 s that is let go at `end_s`.
fn clicks(event: &str, which: PointerButton, by_touch: bool, end_s: f64) -> Vec<Input> {
    let course = course(event);
    let mut player = Player::new(&course).expect("player");
    player.handle(&Input::Start);
    let ctx = egui::Context::default();
    let mut view = SlideView::new();
    let moved = Event::PointerMoved(egui::pos2(200.0, 150.0));
    frame(&ctx, &mut view, &player, vec![moved.clone()], 0.5);
    let mut down = vec![moved];
    let mut up = Vec::new();
    if by_touch {
        down.push(touch(TouchPhase::Start));
        up.push(touch(TouchPhase::End));
    }
    down.push(button(which, true));
    up.push(button(which, false));
    let mut inputs = frame(&ctx, &mut view, &player, down, 1.0);
    inputs.extend(frame(&ctx, &mut view, &player, up, end_s));
    inputs.retain(|input| matches!(input, Input::Click { .. } | Input::RightClick { .. }));
    inputs
}

#[test]
fn the_right_button_sends_a_right_click_when_a_trigger_listens() {
    let secondary = PointerButton::Secondary;
    assert_eq!(
        clicks("right_click", secondary, false, 1.1),
        [right_click()]
    );
    assert!(clicks("click", secondary, false, 1.1).is_empty());
}

#[test]
fn a_long_press_is_a_right_click_only_by_touch_and_only_when_a_trigger_listens() {
    let primary = PointerButton::Primary;
    let click = Input::Click {
        object: "go".into(),
    };
    assert_eq!(clicks("right_click", primary, true, 2.0), [right_click()]);
    assert_eq!(
        clicks("right_click", primary, true, 1.2),
        std::slice::from_ref(&click)
    );
    assert_eq!(
        clicks("right_click", primary, false, 2.0),
        std::slice::from_ref(&click)
    );
    assert_eq!(clicks("click", primary, true, 2.0), [click]);
}
