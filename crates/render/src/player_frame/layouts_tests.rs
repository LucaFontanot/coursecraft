//! M58: the player layouts: the side menu at either side, the bar at the top with tabs,
//! and a player without its bar; the author's font.

use coursecraft_course::{Course, PlayerLayout, PlayerSize};
use coursecraft_logic::{Input, Player};
use egui::{Event, Key, Pos2, Rect, Vec2, pos2, vec2};
use serde_json::json;

use super::tests::with_releases;
use super::{FrameOutput, PlayerFrame};
use crate::drawer::DrawerTab;
use crate::focus::ChromeButton;
use crate::view::SlideView;

const WIDE: Vec2 = vec2(1280.0, 720.0);
const PHONE: Vec2 = vec2(360.0, 640.0);

fn course(layout: PlayerLayout) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Layouts",
        "resources": [{ "id": "r1", "title": "Site",
            "target": { "kind": "url", "url": "https://example.com" } }],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One", "duration_ms": 5000 },
            { "id": "s2", "title": "Two", "duration_ms": 5000 }
        ] }]
    });
    let mut course = Course::from_json(&raw.to_string()).expect("course");
    course.player.layout = layout;
    course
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
        screen.settle();
        screen
    }

    fn run(&mut self, events: Vec<Event>) -> FrameOutput {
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
        output
    }

    fn settle(&mut self) -> FrameOutput {
        for _ in 0..5 {
            self.run(Vec::new());
        }
        self.run(Vec::new())
    }

    fn press(&mut self, key: Key) {
        self.run(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::default(),
        }]);
        self.settle();
    }

    fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        self.run(vec![Event::PointerMoved(at), button(true), button(false)]);
        self.settle();
    }

    fn tab(&self, tab: DrawerTab) -> Option<Rect> {
        self.frame.chrome_rect(&ChromeButton::BarTab(tab))
    }
}

#[test]
fn the_side_menu_can_be_at_the_right_and_swaps_sides_in_a_right_to_left_course() {
    for (language, at_right) in [("en", true), ("ar", false)] {
        let mut course = course(PlayerLayout::SidebarRight);
        course.language = Some(language.to_owned());
        let mut screen = Screen::new(&course, WIDE);
        let slide = screen.settle().slide_rect;
        let menu = screen.frame.drawer_rect().expect("the menu column");
        if at_right {
            assert!((menu.right() - WIDE.x).abs() < 0.5, "{menu:?}");
            assert!(slide.right() <= menu.left() + 0.5);
        } else {
            assert!(menu.left().abs() < 0.5, "{menu:?}");
            assert!(slide.left() >= menu.right() - 0.5);
        }
    }
}

#[test]
fn a_menu_at_the_right_opens_from_the_right_on_a_phone() {
    let course = course(PlayerLayout::SidebarRight);
    let mut screen = Screen::new(&course, PHONE);
    assert!(screen.frame.drawer_rect().is_none(), "no column");
    screen.press(Key::M);
    let drawer = screen.frame.drawer_rect().expect("the drawer");
    assert!((drawer.right() - PHONE.x).abs() < 0.5, "{drawer:?}");
}

#[test]
fn the_top_bar_runs_over_the_slide_with_a_tab_for_each_list() {
    let course = course(PlayerLayout::TopBar);
    let mut screen = Screen::new(&course, WIDE);
    let slide = screen.settle().slide_rect;
    let bar = screen.frame.strip_rect().expect("the bar");
    assert!(bar.top() < 20.0, "{bar:?}");
    assert!(slide.top() >= bar.bottom(), "{slide:?} under {bar:?}");
    assert!(screen.frame.chrome_rect(&ChromeButton::Outline).is_none());
    let menu = screen.tab(DrawerTab::Menu).expect("Menu");
    let resources = screen.tab(DrawerTab::Resources).expect("Resources");
    assert!(menu.right() <= resources.left());
    assert!(screen.tab(DrawerTab::Glossary).is_none(), "it has no terms");

    screen.click(resources.center());
    assert!(screen.frame.drawer_open());
    assert_eq!(screen.frame.drawer_view().tab, DrawerTab::Resources);
    screen.press(Key::Escape);
    assert!(!screen.frame.drawer_open());
    screen.press(Key::M);
    assert!(screen.frame.drawer_open());
    assert_eq!(
        screen.frame.drawer_view().tab,
        DrawerTab::Menu,
        "the menu's key opens the menu"
    );
}

#[test]
fn a_phone_shows_a_menu_button_on_the_top_bar() {
    let course = course(PlayerLayout::TopBar);
    let screen = Screen::new(&course, PHONE);
    assert!(screen.tab(DrawerTab::Menu).is_none());
    assert!(screen.frame.chrome_rect(&ChromeButton::Outline).is_some());
}

#[test]
fn tabs_are_read_from_the_right_in_a_right_to_left_course() {
    let mut course = course(PlayerLayout::TopBar);
    course.language = Some("ar".to_owned());
    let screen = Screen::new(&course, WIDE);
    let menu = screen.tab(DrawerTab::Menu).expect("Menu");
    let resources = screen.tab(DrawerTab::Resources).expect("Resources");
    assert!(resources.right() <= menu.left());
}

#[test]
fn lists_open_under_a_button_at_the_top_and_over_one_at_the_bottom() {
    let full = Rect::from_min_size(pos2(0.0, 0.0), WIDE);
    let button = |y: f32| Rect::from_min_size(pos2(600.0, y), vec2(36.0, 36.0));
    assert!(super::popup_top(full, button(12.0), 200.0) >= 48.0);
    assert!(super::popup_top(full, button(660.0), 200.0) + 200.0 <= 660.0);
}

#[test]
fn without_the_bar_the_slide_has_the_whole_window() {
    let mut course = course(PlayerLayout::TopBar);
    course.player.show_bar = false;
    let mut screen = Screen::new(&course, WIDE);
    let slide = screen.settle().slide_rect;
    assert!(screen.frame.strip_rect().is_none());
    assert!((slide.height() - WIDE.y).abs() < 0.5);
}

#[test]
fn a_font_the_player_cannot_find_does_not_stop_it() {
    let mut course = course(PlayerLayout::Classic);
    course.theme.player.font = Some("No Such Font".to_owned());
    course.theme.player.radius = Some(24);
    let screen = Screen::new(&course, WIDE);
    assert!(screen.frame.strip_rect().is_some());
}

#[test]
fn the_actual_size_never_grows_the_slide_and_shrinks_it_in_a_small_window() {
    let mut course = course(PlayerLayout::Classic);
    course.slide_size = coursecraft_course::Size { w: 640, h: 360 };
    let large = Screen::new(&course, WIDE).settle().slide_rect;
    assert!(large.width() > 640.0, "fit fills the window");

    course.player.size = PlayerSize::Actual;
    let actual = Screen::new(&course, WIDE).settle().slide_rect;
    assert!((actual.width() - 640.0).abs() < 0.5 && (actual.height() - 360.0).abs() < 0.5);
    let phone = Screen::new(&course, PHONE).settle().slide_rect;
    assert!((phone.width() - PHONE.x).abs() < 0.5);

    course.player.size = PlayerSize::Fill;
    let fill = Screen::new(&course, WIDE).settle().slide_rect;
    assert_eq!(fill, large, "the whole slide shows");
}
