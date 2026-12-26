#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, pos2, vec2,
};
use serde_json::{Value, json};

use crate::compose::{DrawItem, Hit, ItemOwner, Visual, compose};
use crate::player_frame::{PlayerFrame, tests::with_releases};
use crate::view::SlideView;

const PHONE: egui::Vec2 = egui::Vec2 { x: 390.0, y: 700.0 };

struct Phone {
    ctx: egui::Context,
    frame: PlayerFrame,
    view: SlideView,
    size: egui::Vec2,
    time: f64,
}

impl Phone {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let mut frame = PlayerFrame::new();
        frame.reduced_motion = true;
        Self {
            ctx,
            frame,
            view: SlideView::new(),
            size: PHONE,
            time: 0.0,
        }
    }

    /// Show one frame and give the player what came of it.
    fn run(&mut self, player: &mut Player<'_>, events: Vec<Event>) -> Vec<Input> {
        self.time += 0.1;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events: with_releases(events),
            ..Default::default()
        };
        let mut inputs = Vec::new();
        let (frame, view) = (&mut self.frame, &mut self.view);
        let shown: &Player<'_> = player;
        let full = self.ctx.run_ui(raw, |ui| {
            inputs = frame.show(ui, shown, view, None).inputs;
        });
        full.drop_without_applying_deltas();
        for input in &inputs {
            player.handle(input);
        }
        inputs
    }

    fn item(&self, id: &str) -> &DrawItem {
        self.view
            .last_items()
            .iter()
            .find(|i| !i.is_state_extra && i.owner == ItemOwner::Object(id.to_owned()))
            .unwrap_or_else(|| panic!("{id} is drawn"))
    }

    fn screen(&self, rect: Rect) -> Rect {
        self.view.last_transform().unwrap().to_screen_rect(rect)
    }

    fn at(&self, id: &str) -> Rect {
        self.screen(self.item(id).rect)
    }

    /// Press and release at `pos`, a frame each.
    fn click(&mut self, player: &mut Player<'_>, pos: Pos2) -> Vec<Input> {
        let mut inputs = self.run(player, vec![Event::PointerMoved(pos), button(pos, true)]);
        inputs.extend(self.run(player, vec![button(pos, false)]));
        inputs
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    }
}

fn key(key: Key) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    }
}

/// What a finger sends: the touch, and the pointer egui makes of it.
fn finger(phase: TouchPhase, pos: Pos2) -> Vec<Event> {
    let touch = Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    };
    let pointer = match phase {
        TouchPhase::Start => button(pos, true),
        TouchPhase::Move => Event::PointerMoved(pos),
        TouchPhase::End | TouchPhase::Cancel => button(pos, false),
    };
    vec![touch, pointer]
}

fn course_with(player: Value, slide: Value) -> Course {
    let mut slide = slide;
    slide["id"] = json!("s");
    slide["title"] = json!("A slide");
    let raw = json!({
        "schema_version": 1, "id": "c", "title": "C",
        "slide_size": { "w": 1280, "h": 720 },
        "player": player,
        "scenes": [{ "id": "sc", "title": "S", "slides": [slide] }]
    });
    Course::from_json(&raw.to_string()).unwrap()
}

fn course(slide: Value) -> Course {
    course_with(json!({ "phone_layout": "column" }), slide)
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).unwrap();
    player.handle(&Input::Start);
    player
}

fn object(id: &str, kind: Value, [x, y, w, h]: [f32; 4]) -> Value {
    json!({ "id": id, "name": id, "kind": kind, "frame": { "x": x, "y": y, "w": w, "h": h } })
}

fn words(id: &str, frame: [f32; 4]) -> Value {
    let text = "A sentence that is long enough to need more than one line on a small phone";
    object(
        id,
        json!({ "type": "text", "text": text, "style": { "size": 14 } }),
        frame,
    )
}

fn push_button(id: &str, frame: [f32; 4]) -> Value {
    object(id, json!({ "type": "button", "label": "Go" }), frame)
}

fn two_texts() -> Value {
    json!({ "objects": [
        words("left", [40.0, 100.0, 560.0, 60.0]),
        words("right", [680.0, 100.0, 560.0, 60.0]),
    ]})
}

/// Six shapes in two columns and a button: taller than the phone as one column.
fn long_slide() -> Value {
    let shape = json!({ "type": "shape", "shape": "ellipse", "fill": "#336699" });
    let mut objects: Vec<Value> = (0..6u8)
        .map(|i| {
            let x = if i % 2 == 0 { 40.0 } else { 700.0 };
            let y = 10.0 + f32::from(i / 2) * 215.0;
            object(&format!("p{i}"), shape.clone(), [x, y, 500.0, 210.0])
        })
        .collect();
    objects.push(push_button("last", [500.0, 665.0, 200.0, 50.0]));
    json!({ "objects": objects })
}

#[test]
fn without_the_setting_a_phone_shows_the_whole_slide() {
    let plain = course_with(json!({}), two_texts());
    let mut player = started(&plain);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    assert!(phone.view.phone_stage().is_none());
    for id in ["left", "right"] {
        let composed = compose(&player);
        let own = composed
            .iter()
            .find(|i| i.owner == ItemOwner::Object(id.to_owned()))
            .unwrap();
        assert_eq!(phone.item(id).rect, own.rect);
    }
    let rect = phone.view.last_transform().unwrap().slide_rect();
    assert!((rect.width() / rect.height() - 1280.0 / 720.0).abs() < 0.01);
}

#[test]
fn texts_beside_each_other_stand_under_each_other_at_a_readable_size() {
    let course = course(two_texts());
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let (left, right) = (phone.at("left"), phone.at("right"));
    assert!((left.width() - (PHONE.x - 32.0)).abs() < 1.0, "{left}");
    assert!(right.top() >= left.bottom() + 11.0, "{left} {right}");
    let Visual::Text { runs, .. } = &phone.item("left").visual else {
        panic!("a text");
    };
    let scale = phone.view.last_transform().unwrap().scale();
    assert!(runs.iter().all(|run| run.size * scale >= 13.9));
}

#[test]
fn turning_the_phone_shows_the_whole_slide_and_changes_nothing_of_the_player() {
    let course = course(two_texts());
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    assert!(phone.view.phone_stage().is_some());
    let before = player.state().clone();
    phone.size = vec2(PHONE.y, PHONE.x);
    phone.run(&mut player, vec![]);
    assert!(phone.view.phone_stage().is_none());
    phone.size = PHONE;
    phone.run(&mut player, vec![]);
    assert!(phone.view.phone_stage().is_some());
    assert_eq!(player.state(), &before);
}

#[test]
fn the_wheel_and_the_keys_scroll_the_column_and_stop_at_its_ends() {
    let course = course(long_slide());
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let top = phone.at("p0").top();
    let middle = pos2(200.0, 300.0);
    phone.run(
        &mut player,
        vec![
            Event::PointerMoved(middle),
            Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: vec2(0.0, -50.0),
                phase: TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            },
        ],
    );
    assert!((phone.at("p0").top() - (top - 50.0)).abs() < 1.0);
    phone.run(&mut player, vec![key(Key::End)]);
    let bottom = phone.view.last_transform().unwrap().slide_rect().bottom();
    assert!((phone.at("last").bottom() - (bottom - 16.0)).abs() < 1.5);
    let end = phone.at("p0").top();
    phone.run(&mut player, vec![key(Key::PageDown)]);
    assert!((phone.at("p0").top() - end).abs() < 0.5);
    phone.run(&mut player, vec![key(Key::Home)]);
    assert!((phone.at("p0").top() - top).abs() < 0.5);
}

#[test]
fn a_finger_scrolls_without_pressing_and_a_level_one_does_not_scroll() {
    let mut slide = long_slide();
    slide["triggers"] = json!([{
        "when": { "event": "click", "object": "p1" },
        "action": { "action": "next_slide" }
    }]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let start = phone.at("p1").center();
    let top = phone.at("p0").top();
    let mut inputs = phone.run(&mut player, finger(TouchPhase::Start, start));
    let up = start - vec2(0.0, 40.0);
    inputs.extend(phone.run(&mut player, finger(TouchPhase::Move, up)));
    inputs.extend(phone.run(&mut player, finger(TouchPhase::End, up)));
    assert!((phone.at("p0").top() - (top - 40.0)).abs() < 1.0);
    assert!(
        !inputs.iter().any(|i| matches!(i, Input::Click { .. })),
        "{inputs:?}"
    );

    let level = start + vec2(60.0, 5.0);
    phone.run(&mut player, finger(TouchPhase::Start, start));
    phone.run(&mut player, finger(TouchPhase::Move, level));
    phone.run(&mut player, finger(TouchPhase::End, level));
    assert!((phone.at("p0").top() - (top - 40.0)).abs() < 1.0);
}

#[test]
fn the_focus_brings_what_it_moves_to_into_view() {
    let mut slide = long_slide();
    slide["triggers"] = json!([
        { "when": { "event": "click", "object": "p0" }, "action": { "action": "next_slide" } },
        { "when": { "event": "click", "object": "last" }, "action": { "action": "next_slide" } }
    ]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let window = phone.view.last_transform().unwrap().slide_rect();
    assert!(phone.at("last").top() > window.bottom());
    for _ in 0..12 {
        phone.run(&mut player, vec![key(Key::Tab)]);
        phone.run(&mut player, vec![]);
        if phone.frame.focus().focused() == Some(&crate::focus::FocusTarget::Object("last".into()))
        {
            break;
        }
    }
    assert!(
        window.contains_rect(phone.at("last")),
        "{}",
        phone.at("last")
    );
}

#[test]
fn answers_are_tall_enough_for_a_finger_and_are_picked_where_they_stand() {
    let course = course(json!({
        "objects": [],
        "question": {
            "kind": "multiple_choice", "prompt": "Which one is it?",
            "choices": [
                { "id": "a", "text": "Alpha", "correct": true },
                { "id": "b", "text": "Beta" }
            ]
        }
    }));
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let row = |phone: &Phone, id: &str| {
        let item = phone
            .view
            .last_items()
            .iter()
            .find(|i| i.hit == Hit::Choice(id.to_owned()))
            .unwrap();
        phone.screen(item.rect)
    };
    let (a, b) = (row(&phone, "a"), row(&phone, "b"));
    assert!(a.height() >= 43.9 && b.top() > a.bottom());
    phone.click(&mut player, b.center());
    assert!(player.state().selected.contains("b"));
}

#[test]
fn a_click_on_a_hotspot_picture_counts_where_it_is_on_the_slide() {
    let course = course(json!({
        "objects": [
            object("map", json!({ "type": "image", "src": "media/a.png" }), [100.0, 200.0, 800.0, 400.0]),
            words("note", [100.0, 640.0, 600.0, 50.0]),
        ],
        "question": {
            "kind": "hotspot", "prompt": "Find it", "choices": [], "hotspot_image": "map",
            "regions": [{ "id": "r", "shape": "rect", "x": 700, "y": 500, "w": 100, "h": 60, "correct": true }]
        }
    }));
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    assert!(phone.view.phone_stage().is_some());
    let map = phone.at("map");
    // Three quarters across and down the picture.
    phone.click(&mut player, map.min + map.size() * 0.75);
    let [(x, y)] = player.state().hotspot_markers[..] else {
        panic!("one marker: {:?}", player.state().hotspot_markers);
    };
    assert!(
        (x - 700.0).abs() < 2.0 && (y - 500.0).abs() < 2.0,
        "{x} {y}"
    );
}

#[test]
fn a_dialog_layer_stands_over_the_column_which_keeps_still() {
    let mut slide = long_slide();
    slide["layers"] = json!([{
        "id": "more", "name": "More", "presentation": "dialog",
        "objects": [words("told", [400.0, 200.0, 400.0, 100.0])]
    }]);
    slide["triggers"] = json!([{
        "when": { "event": "click", "object": "p0" },
        "action": { "action": "show_layer", "layer": "more" }
    }]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let before = phone.at("p0");
    phone.click(&mut player, before.center());
    phone.run(&mut player, vec![]);
    let window = phone.view.last_transform().unwrap().slide_rect();
    assert_eq!(phone.view.phone_stage().unwrap().sheet(), Some("more"));
    assert!((phone.at("told").center().y - window.center().y).abs() < 1.5);
    phone.run(&mut player, vec![key(Key::End)]);
    phone.run(&mut player, vec![]);
    assert!((phone.at("p0").top() - before.top()).abs() < 0.5);
}

#[test]
fn a_screen_reader_finds_the_objects_where_they_are_drawn() {
    let course = course(two_texts());
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let tree = crate::access::build_access_tree(
        &player,
        &phone.frame,
        phone.view.last_items(),
        true,
        true,
    );
    let node = tree
        .nodes
        .iter()
        .find(|node| node.key == "object:s:right")
        .unwrap();
    assert_eq!(node.rect, phone.item("right").rect);
}

#[test]
fn an_object_hidden_on_a_phone_is_not_drawn_and_a_reviewer_sees_the_whole_slide() {
    let mut slide = two_texts();
    slide["objects"][0]["phone"] = json!({ "hide": true });
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let left = ItemOwner::Object("left".to_owned());
    assert!(phone.view.last_items().iter().all(|i| i.owner != left));
    phone.frame.whole_slides = true;
    phone.run(&mut player, vec![]);
    assert!(phone.view.last_items().iter().any(|i| i.owner == left));
}
