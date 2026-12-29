#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::Course;
use coursecraft_logic::{Input, Player};
use egui::{
    Event, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, Rect, TouchPhase, pos2, vec2,
};
use serde_json::{Value, json};

use crate::compose::{DrawItem, Hit, ItemOwner, Visual, compose};
use crate::focus::FocusTarget;
use crate::phone_order::ColumnChoice;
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
        "action": { "action": "jump_to_slide", "target": "next" }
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
        { "when": { "event": "click", "object": "p0" }, "action": { "action": "jump_to_slide", "target": "next" } },
        { "when": { "event": "click", "object": "last" }, "action": { "action": "jump_to_slide", "target": "next" } }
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

fn on_click(object: &str, action: Value) -> Value {
    json!({ "when": { "event": "click", "object": object }, "action": action })
}

fn full_rectangle(id: &str) -> Value {
    object(
        id,
        json!({ "type": "shape", "shape": "rectangle", "fill": "#224466" }),
        [0.0, 0.0, 1280.0, 720.0],
    )
}

fn clicked(inputs: &[Input]) -> Vec<&str> {
    inputs
        .iter()
        .filter_map(|input| match input {
            Input::Click { object } => Some(object.as_str()),
            _ => None,
        })
        .collect()
}

/// The slide's own targets, without the player's buttons.
fn focus_order(phone: &Phone) -> Vec<String> {
    phone
        .frame
        .focus()
        .list()
        .iter()
        .filter_map(|target| match target {
            FocusTarget::Object(id) => Some(id.clone()),
            _ => None,
        })
        .collect()
}

fn tree(phone: &Phone, player: &Player<'_>) -> crate::access::AccessTree {
    crate::access::build_access_tree(player, &phone.frame, phone.view.last_items(), true, true)
}

#[test]
fn a_full_background_with_a_trigger_is_clicked_beside_the_blocks_but_not_through_them() {
    let mut slide = json!({ "objects": [
        full_rectangle("back"),
        push_button("go", [100.0, 100.0, 300.0, 60.0]),
        words("note", [100.0, 300.0, 600.0, 60.0]),
    ]});
    let on = json!({ "action": "jump_to_slide", "target": "next" });
    slide["triggers"] = json!([on_click("back", on.clone()), on_click("go", on)]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let window = phone.view.last_transform().unwrap().slide_rect();
    let back = phone.at("back");
    assert!((back.max - window.max).length() < 3.0, "{back} {window}");
    let beside = pos2(window.center().x, window.bottom() - 20.0);
    assert!(beside.y > phone.at("note").bottom());
    let inputs = phone.click(&mut player, beside);
    assert_eq!(clicked(&inputs), ["back"]);
    let go = phone.at("go").center();
    let inputs = phone.click(&mut player, go);
    assert_eq!(clicked(&inputs), ["go"]);
}

#[test]
fn a_dialog_whose_full_rectangle_closes_it_can_be_left() {
    let mut slide = two_texts();
    slide["layers"] = json!([{
        "id": "more", "name": "More", "presentation": "dialog",
        "objects": [full_rectangle("shade"), words("told", [400.0, 200.0, 400.0, 100.0])],
        "triggers": [on_click("shade", json!({ "action": "hide_layer", "layer": "more" }))]
    }]);
    slide["triggers"] = json!([on_click(
        "left",
        json!({ "action": "show_layer", "layer": "more" })
    )]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let left = phone.at("left").center();
    phone.click(&mut player, left);
    phone.run(&mut player, vec![]);
    assert_eq!(player.state().visible_layers, ["more"]);
    let window = phone.view.last_transform().unwrap().slide_rect();
    phone.click(&mut player, pos2(window.center().x, window.bottom() - 10.0));
    assert!(player.state().visible_layers.is_empty());
}

/// [`long_slide`] with a card over it, `height` tall, opened by the first shape.
fn with_card(height: f32, texts: u8) -> Course {
    let mut slide = long_slide();
    let shape = json!({ "type": "shape", "shape": "rectangle", "fill": "#ffffff" });
    let mut objects = vec![object("card", shape, [100.0, 50.0, 1000.0, height])];
    for i in 0..texts {
        let y = 60.0 + f32::from(i) * (height / f32::from(texts) - 1.0);
        objects.push(words(&format!("t{i}"), [120.0, y, 500.0, 30.0]));
    }
    slide["layers"] = json!([{ "id": "info", "name": "Info", "objects": objects }]);
    slide["triggers"] = json!([on_click(
        "p0",
        json!({ "action": "show_layer", "layer": "info" })
    )]);
    course(slide)
}

#[test]
fn a_sheet_that_blocks_nothing_stays_while_the_column_scrolls() {
    let course = with_card(300.0, 2);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let first = phone.at("p0").center();
    phone.click(&mut player, first);
    phone.run(&mut player, vec![]);
    assert_eq!(phone.view.phone_stage().unwrap().sheet(), Some("info"));
    let (card, last) = (phone.at("card"), phone.at("last"));
    phone.run(&mut player, vec![key(Key::End)]);
    phone.run(&mut player, vec![]);
    assert!((phone.at("card").top() - card.top()).abs() < 0.5);
    assert!(phone.at("last").top() < last.top() - 50.0);
}

#[test]
fn a_sheet_taller_than_the_window_scrolls_before_the_column() {
    let course = with_card(600.0, 16);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let first = phone.at("p0").center();
    phone.click(&mut player, first);
    phone.run(&mut player, vec![]);
    let (card, under) = (phone.at("card"), phone.at("p0"));
    phone.run(&mut player, vec![key(Key::End)]);
    phone.run(&mut player, vec![]);
    assert!(phone.at("card").top() < card.top() - 20.0);
    assert!((phone.at("p0").top() - under.top()).abs() < 0.5);
    phone.run(&mut player, vec![key(Key::End)]);
    phone.run(&mut player, vec![]);
    assert!(phone.at("p0").top() < under.top() - 20.0);
}

#[test]
fn a_layer_that_blocks_the_slide_comes_into_view_with_the_focus() {
    let mut slide = long_slide();
    slide["layers"] = json!([{
        "id": "ask", "name": "Ask", "prevent_base_clicks": true,
        "objects": [push_button("ok", [900.0, 665.0, 200.0, 50.0])],
        "triggers": [on_click("ok", json!({ "action": "hide_layer", "layer": "ask" }))]
    }]);
    slide["triggers"] = json!([on_click(
        "p0",
        json!({ "action": "show_layer", "layer": "ask" })
    )]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let first = phone.at("p0").center();
    phone.click(&mut player, first);
    phone.run(&mut player, vec![]);
    let window = phone.view.last_transform().unwrap().slide_rect();
    assert_eq!(phone.view.phone_stage().unwrap().sheet(), None);
    assert!(window.contains_rect(phone.at("ok")), "{}", phone.at("ok"));
    let ok = FocusTarget::Object("ok".to_owned());
    assert_eq!(phone.frame.focus().focused(), Some(&ok));
}

#[test]
fn the_focus_and_a_screen_reader_follow_the_column_and_leave_out_what_it_does() {
    let mut slide = json!({ "objects": [
        push_button("low", [100.0, 500.0, 300.0, 60.0]),
        push_button("high", [100.0, 100.0, 300.0, 60.0]),
        push_button("gone", [100.0, 200.0, 300.0, 60.0]),
        push_button("moved", [100.0, 300.0, 300.0, 60.0]),
    ]});
    slide["objects"][2]["phone"] = json!({ "hide": true });
    slide["objects"][3]["phone"] = json!({ "order": 1 });
    let on = json!({ "action": "jump_to_slide", "target": "next" });
    let triggers: Vec<Value> = ["low", "high", "gone", "moved"]
        .into_iter()
        .map(|id| on_click(id, on.clone()))
        .collect();
    slide["triggers"] = json!(triggers);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    phone.run(&mut player, vec![]);
    let order = ["moved", "high", "low"];
    assert_eq!(focus_order(&phone), order);
    let read: Vec<String> = tree(&phone, &player)
        .nodes
        .into_iter()
        .filter_map(|node| match node.target {
            Some(FocusTarget::Object(id)) => Some(id),
            _ => None,
        })
        .collect();
    assert_eq!(read, order);
    let tops: Vec<f32> = order.iter().map(|id| phone.at(id).top()).collect();
    assert!(tops.is_sorted(), "{tops:?}");

    // On the whole slide everything is there, in its own order.
    phone.size = vec2(PHONE.y, PHONE.x);
    phone.run(&mut player, vec![]);
    phone.run(&mut player, vec![]);
    assert_eq!(focus_order(&phone), ["low", "high", "gone", "moved"]);
}

#[test]
fn a_screen_reader_does_not_read_a_text_hidden_on_a_phone() {
    let mut slide = two_texts();
    slide["objects"][0]["phone"] = json!({ "hide": true });
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let nodes = tree(&phone, &player).nodes;
    assert!(nodes.iter().any(|node| node.key == "object:s:right"));
    assert!(nodes.iter().all(|node| node.key != "object:s:left"));
}

#[test]
fn a_screen_reader_still_reads_a_text_beside_the_slide() {
    let mut slide = two_texts();
    slide["objects"][0]["frame"] = json!({ "x": -900, "y": 0, "w": 300, "h": 80 });
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let nodes = tree(&phone, &player).nodes;
    let place = |key: &str| nodes.iter().position(|node| node.key == key);
    let (left, right) = (place("object:s:left"), place("object:s:right"));
    assert!(left.is_some() && left > right, "{left:?} {right:?}");
}

#[test]
fn scrolling_keeps_the_word_picked_for_a_blank() {
    let mut slide = long_slide();
    slide["question"] = json!({
        "kind": "word_bank", "prompt": "Fill in", "choices": [],
        "word_bank_text": "The cat {sat} here.", "word_bank_distractors": ["ran"]
    });
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let find = |phone: &Phone, blank: bool| {
        phone
            .view
            .last_items()
            .iter()
            .find(|item| match item.visual {
                Visual::WordBankBlank { .. } => blank,
                Visual::WordBankWord { .. } => !blank,
                _ => false,
            })
            .unwrap()
            .rect
    };
    let word = find(&phone, false);
    phone.view.reveal_in_column(word, None);
    phone.run(&mut player, vec![]);
    let word = phone.screen(find(&phone, false)).center();
    phone.click(&mut player, word);

    // A finger in the margin, where nothing is pressed.
    let start = pos2(4.0, 300.0);
    let up = start - vec2(0.0, 30.0);
    let top = phone.at("p0").top();
    phone.run(&mut player, finger(TouchPhase::Start, start));
    phone.run(&mut player, finger(TouchPhase::Move, up));
    phone.run(&mut player, finger(TouchPhase::End, up));
    assert!((phone.at("p0").top() - top).abs() > 10.0, "it scrolled");

    let blank = find(&phone, true);
    phone.view.reveal_in_column(blank, None);
    phone.run(&mut player, vec![]);
    let blank = phone.screen(find(&phone, true)).center();
    phone.click(&mut player, blank);
    assert!(player.word_bank_fills().iter().any(Option::is_some));
}

#[test]
fn a_finger_that_starts_level_still_scrolls_when_it_goes_on_upright() {
    let course = course(long_slide());
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let start = phone.at("p1").center();
    let top = phone.at("p0").top();
    phone.run(&mut player, finger(TouchPhase::Start, start));
    phone.run(
        &mut player,
        finger(TouchPhase::Move, start + vec2(12.0, 2.0)),
    );
    let up = start + vec2(14.0, -40.0);
    phone.run(&mut player, finger(TouchPhase::Move, up));
    phone.run(&mut player, finger(TouchPhase::End, up));
    assert!((phone.at("p0").top() - (top - 40.0)).abs() < 1.0);
}

#[test]
fn a_dragged_item_is_dropped_where_its_target_is_on_the_slide() {
    let shape = json!({ "type": "shape", "shape": "ellipse", "fill": "#336699" });
    let course = course(json!({
        "objects": [
            words("note", [100.0, 20.0, 600.0, 50.0]),
            object("item", shape.clone(), [100.0, 300.0, 200.0, 100.0]),
            object("target", shape, [600.0, 300.0, 200.0, 100.0]),
        ],
        "question": {
            "kind": "drag_drop", "prompt": "", "choices": [],
            "drag_items": [{ "item": "item", "target": "target" }], "drop_targets": ["target"]
        }
    }));
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    assert!(phone.view.phone_stage().is_some());
    let (from, to) = (phone.at("item").center(), phone.at("target").center());
    let press = vec![Event::PointerMoved(from), button(from, true)];
    phone.run(&mut player, press);
    phone.run(&mut player, vec![Event::PointerMoved(from.lerp(to, 0.5))]);
    phone.run(&mut player, vec![Event::PointerMoved(to)]);
    let inputs = phone.run(&mut player, vec![button(to, false)]);
    let dropped = inputs.iter().find_map(|input| match input {
        Input::DragDropped { target, x, y, .. } => Some((target.clone(), *x, *y)),
        _ => None,
    });
    let (target, x, y) = dropped.expect("a drop");
    assert_eq!(target.as_deref(), Some("target"));
    assert!(
        (x - 600.0).abs() < 5.0 && (y - 300.0).abs() < 5.0,
        "{x} {y}"
    );
}

#[test]
fn the_layout_stays_while_the_learner_types() {
    let course = course(two_texts());
    let player = started(&course);
    let mut choice = ColumnChoice::default();
    let short = vec2(PHONE.x, 300.0);
    assert!(choice.decide(&player, PHONE, false));
    assert!(choice.decide(&player, short, true), "the keyboard is open");
    assert!(!choice.decide(&player, short, false));
    assert!(!choice.decide(&player, PHONE, true));

    let plain = course_with(json!({}), two_texts());
    let player = started(&plain);
    assert!(!ColumnChoice::default().decide(&player, PHONE, true));
}

#[test]
fn a_layer_in_place_of_the_slide_starts_at_its_top_and_the_slide_comes_back_as_it_was() {
    let mut slide = long_slide();
    let mut own = long_slide()["objects"].take();
    for object in own.as_array_mut().unwrap() {
        let id = format!("q-{}", object["id"].as_str().unwrap());
        object["id"] = json!(id);
    }
    slide["layers"] = json!([{
        "id": "page", "name": "Page", "hide_base_objects": true, "objects": own,
        "triggers": [on_click("q-p0", json!({ "action": "hide_layer", "layer": "page" }))]
    }]);
    let show = json!({ "action": "show_layer", "layer": "page" });
    slide["triggers"] = json!([on_click("last", show)]);
    let course = course(slide);
    let mut player = started(&course);
    let mut phone = Phone::new();
    phone.run(&mut player, vec![]);
    let top = phone.at("p0").top();
    phone.run(&mut player, vec![key(Key::End)]);
    let last = phone.at("last");
    phone.click(&mut player, last.center());
    phone.run(&mut player, vec![]);
    let first = phone.at("q-p0");
    assert!((first.top() - top).abs() < 0.5);
    phone.click(&mut player, first.center());
    phone.run(&mut player, vec![]);
    assert!((phone.at("last").top() - last.top()).abs() < 0.5);
}

/// A word bank slide of `sentence`, on a phone, with what it draws of the sentence and of the
/// words of the bank.
fn word_bank_slide(sentence: &str) -> (Course, Phone) {
    let course = course(json!({
        "id": "s", "title": "Q", "duration_ms": 5000, "objects": [],
        "question": {
            "kind": "word_bank", "prompt": "Fill in", "choices": [],
            "word_bank_text": sentence, "word_bank_distractors": []
        }
    }));
    (course, Phone::new())
}

fn drawn(phone: &Phone, bank: bool) -> Vec<Rect> {
    phone
        .view
        .last_items()
        .iter()
        .filter(|item| match item.visual {
            Visual::WordBankText { .. } | Visual::WordBankBlank { .. } => !bank,
            Visual::WordBankWord { .. } => bank,
            _ => false,
        })
        .map(|item| phone.screen(item.rect))
        .collect()
}

#[test]
fn a_right_to_left_word_bank_runs_and_wraps_from_the_right_in_the_column() {
    let words =
        "القطة {جلست} على السجادة الحمراء الكبيرة {بجانب} النافذة المفتوحة في {الصباح} الباكر";
    let (course, mut phone) = word_bank_slide(words);
    let mut player = started(&course);
    phone.run(&mut player, vec![]);
    let right = PHONE.x - drawn(&phone, false)[0].right();
    for bank in [false, true] {
        let rects = drawn(&phone, bank);
        let edge = PHONE.x - right;
        assert!((rects[0].right() - edge).abs() < 0.1, "{rects:?}");
        let mut lines = 1;
        for pair in rects.windows(2) {
            let (before, after) = (pair[0], pair[1]);
            if after.top() > before.bottom() - 1.0 {
                lines += 1;
                assert!((after.right() - edge).abs() < 0.1, "{after:?}");
            } else {
                assert!(after.right() < before.left(), "{before:?} {after:?}");
            }
        }
        assert!(bank || lines > 1, "the sentence wraps: {rects:?}");
        assert!(rects.iter().all(|r| r.left() >= right - 0.1), "{rects:?}");
    }

    // A word picked from the bank goes into the blank it is put in.
    let stage = |phone: &Phone, bank: bool, at: usize| {
        let transform = phone.view.last_transform().unwrap();
        let shown = drawn(phone, bank)[at];
        Rect::from_two_pos(
            transform.to_slide_pos(shown.min),
            transform.to_slide_pos(shown.max),
        )
    };
    let word = stage(&phone, true, 0);
    phone.view.reveal_in_column(word, None);
    phone.run(&mut player, vec![]);
    let at = drawn(&phone, true)[0].center();
    phone.click(&mut player, at);
    let blank = stage(&phone, false, 1);
    phone.view.reveal_in_column(blank, None);
    phone.run(&mut player, vec![]);
    let at = drawn(&phone, false)[1].center();
    phone.click(&mut player, at);
    assert!(player.word_bank_fills()[0].is_some());

    // And one dragged from the bank too. The second blank is the seventh part.
    let word = stage(&phone, true, 0);
    phone.view.reveal_in_column(word, None);
    phone.run(&mut player, vec![]);
    let from = drawn(&phone, true)[0].center();
    let to = drawn(&phone, false)[6].center();
    assert!(
        to.y > 0.0 && from.y < PHONE.y,
        "both are in the window: {from:?} {to:?}"
    );
    phone.run(
        &mut player,
        vec![Event::PointerMoved(from), button(from, true)],
    );
    phone.run(&mut player, vec![Event::PointerMoved(from.lerp(to, 0.5))]);
    phone.run(&mut player, vec![Event::PointerMoved(to)]);
    phone.run(&mut player, vec![button(to, false)]);
    assert!(player.word_bank_fills()[1].is_some());
}

#[test]
fn a_word_bank_of_only_blanks_and_a_left_to_right_one_start_at_their_own_edges() {
    let start = |sentence: &str| {
        let (course, mut phone) = word_bank_slide(sentence);
        let mut player = started(&course);
        phone.run(&mut player, vec![]);
        drawn(&phone, false)
    };
    let left_to_right = start("The {cat} sat.");
    let margin = left_to_right[0].left();
    assert!(left_to_right[1].left() > left_to_right[0].right());
    let blanks = start("{القطة} {جلست}");
    assert!(
        (blanks[0].right() - (PHONE.x - margin)).abs() < 0.1,
        "{blanks:?}"
    );
    assert!(blanks[1].right() < blanks[0].left(), "{blanks:?}");
}
