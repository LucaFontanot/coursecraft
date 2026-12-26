//! M58: the author's own buttons on the bar, behind More, and in the menu panel.

use coursecraft_course::{Course, PlayerLayout};
use coursecraft_logic::{Input, Player};
use egui::{Event, Key, Pos2, Rect, Vec2, pos2, vec2};
use serde_json::{Value as Json, json};

use super::tests::with_releases;
use super::{FrameOutput, PlayerFrame};
use crate::focus::{ChromeButton, FocusTarget};
use crate::view::SlideView;

const WIDE: Vec2 = vec2(1280.0, 720.0);
const PHONE: Vec2 = vec2(360.0, 640.0);

fn course(place: &str) -> Course {
    let button = |n: usize| -> Json {
        json!({ "id": format!("b{n}"), "label": format!("Button {n}"), "place": place,
            "steps": [{ "action": { "action": "stop_all_media" } }] })
    };
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Buttons",
        "player": { "buttons": [button(1), button(2), button(3)] },
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            { "id": "s2", "title": "Two", "duration_ms": 5000 }
        ] }]
    });
    Course::from_json(&raw.to_string()).expect("course")
}

struct Screen<'c> {
    ctx: egui::Context,
    frame: PlayerFrame,
    view: SlideView,
    player: Player<'c>,
    size: Vec2,
    time: f64,
}

impl<'c> Screen<'c> {
    fn new(course: &'c Course, size: Vec2) -> Self {
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let mut player = Player::new(course).expect("player");
        player.handle(&Input::Start);
        let mut screen = Self {
            ctx,
            frame: PlayerFrame::new(),
            view: SlideView::new(),
            player,
            size,
            time: 0.0,
        };
        for _ in 0..5 {
            screen.run(Vec::new());
        }
        screen
    }

    fn run(&mut self, events: Vec<Event>) -> Vec<Input> {
        self.time += 0.1;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
            time: Some(self.time),
            events: with_releases(events),
            ..Default::default()
        };
        let mut output = FrameOutput::default();
        let (frame, view, player) = (&mut self.frame, &mut self.view, &self.player);
        self.ctx
            .run_ui(raw, |ui| output = frame.show(ui, player, view, None))
            .drop_without_applying_deltas();
        output.inputs
    }

    /// The own buttons pressed by `events` and the frames right after them.
    fn pressed(&mut self, events: Vec<Event>) -> Vec<String> {
        let mut inputs = self.run(events);
        for _ in 0..4 {
            inputs.extend(self.run(Vec::new()));
        }
        inputs
            .into_iter()
            .filter_map(|input| match input {
                Input::CustomButton { button } => Some(button),
                _ => None,
            })
            .collect()
    }

    fn click(&mut self, at: Pos2) -> Vec<String> {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        self.pressed(vec![Event::PointerMoved(at), button(true), button(false)])
    }

    fn rect(&self, button: &ChromeButton) -> Option<Rect> {
        self.frame.chrome_rect(button)
    }
}

fn own(n: usize) -> ChromeButton {
    ChromeButton::Custom(format!("b{n}"))
}

fn key(key: Key) -> Vec<Event> {
    vec![Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    }]
}

#[test]
fn a_wide_bar_shows_every_button_and_a_press_runs_it() {
    let course = course("bar");
    let mut screen = Screen::new(&course, WIDE);
    assert!(screen.rect(&ChromeButton::MoreButtons).is_none());
    let second = screen.rect(&own(2)).expect("the second button");
    assert!(screen.rect(&own(1)).expect("the first").right() < second.left());
    assert_eq!(screen.click(second.center()), ["b2"]);
}

#[test]
fn a_phone_puts_the_buttons_behind_more() {
    let course = course("bar");
    let mut screen = Screen::new(&course, PHONE);
    let more = screen.rect(&ChromeButton::MoreButtons).expect("More");
    assert!(screen.rect(&own(1)).is_none());
    assert!(screen.click(more.center()).is_empty());
    assert!(screen.frame.more_buttons_open());
    let third = screen.rect(&own(3)).expect("a row of the list");
    assert_eq!(screen.click(third.center()), ["b3"]);
    assert!(!screen.frame.more_buttons_open(), "a press shuts the list");
}

#[test]
fn escape_shuts_the_list_and_gives_the_focus_back_to_more() {
    let course = course("bar");
    let mut screen = Screen::new(&course, PHONE);
    let more = FocusTarget::Chrome(ChromeButton::MoreButtons);
    for _ in 0..30 {
        if screen.frame.focus_mut().focused() == Some(&more) {
            break;
        }
        screen.pressed(key(Key::Tab));
    }
    assert_eq!(screen.frame.focus_mut().focused(), Some(&more));
    screen.pressed(key(Key::Enter));
    assert!(screen.frame.more_buttons_open());
    screen.pressed(key(Key::Tab));
    assert_eq!(
        screen.frame.focus_mut().focused(),
        Some(&FocusTarget::Chrome(own(1)))
    );
    screen.pressed(key(Key::Escape));
    assert!(!screen.frame.more_buttons_open());
    assert_eq!(screen.frame.focus_mut().focused(), Some(&more));
}

#[test]
fn a_tab_button_is_in_the_panel_and_on_the_bar_where_there_is_none() {
    let mut course = course("tab");
    {
        let screen = Screen::new(&course, WIDE);
        assert!(screen.rect(&own(1)).is_none(), "the menu is shut");
    }
    course.player.layout = PlayerLayout::Sidebar;
    {
        let mut screen = Screen::new(&course, WIDE);
        let first = screen.rect(&own(1)).expect("in the side menu");
        assert_eq!(screen.click(first.center()), ["b1"]);
    }
    course.player.layout = PlayerLayout::TopBar;
    let screen = Screen::new(&course, WIDE);
    let strip = screen.frame.strip_rect().expect("a bar");
    let first = screen.rect(&own(1)).expect("on the bar");
    assert!(strip.contains(first.center()));
}

#[test]
fn a_course_that_reads_from_the_right_mirrors_the_buttons() {
    let mut course = course("bar");
    course.language = Some("ar".to_owned());
    let screen = Screen::new(&course, WIDE);
    let first = screen.rect(&own(1)).expect("the first");
    let second = screen.rect(&own(2)).expect("the second");
    assert!(first.left() > second.right());
}
