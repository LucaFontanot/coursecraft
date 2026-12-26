//! M58: the learner's own settings on the player bar.

use coursecraft_course::{Course, LearnerPrefs, TextSize};
use coursecraft_logic::{Input, Player};
use egui::{Color32, Event, Key, Pos2, Rect, Vec2, pos2, vec2};
use serde_json::json;

use super::tests::with_releases;
use super::{ChromePalette, FrameOutput, PlayerFrame, bar_colors};
use crate::access::build_access_tree;
use crate::focus::{ChromeButton, FocusTarget, LearnerSetting};
use crate::view::SlideView;

const WIDE: Vec2 = vec2(1280.0, 720.0);
const PHONE: Vec2 = vec2(360.0, 640.0);

fn course(offered: bool) -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m58",
        "title": "Settings",
        "player": { "learner_settings": offered },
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

    /// Run `events` and the frames right after them.
    fn pressed(&mut self, events: Vec<Event>) {
        self.run(events);
        for _ in 0..4 {
            self.run(Vec::new());
        }
    }

    fn click(&mut self, at: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::default(),
        };
        self.pressed(vec![Event::PointerMoved(at), button(true), button(false)]);
    }

    fn rect(&self, button: &ChromeButton) -> Option<Rect> {
        self.frame.chrome_rect(button)
    }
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

fn row(setting: LearnerSetting) -> ChromeButton {
    ChromeButton::Setting(setting)
}

/// The settings opened with the pointer.
fn opened(course: &Course, size: Vec2) -> Screen<'_> {
    let mut screen = Screen::new(course, size);
    let button = screen.rect(&ChromeButton::Settings).expect("the button");
    screen.click(button.center());
    assert!(screen.frame.settings_open());
    screen
}

#[test]
fn a_course_without_them_has_no_button_and_drops_a_kept_choice() {
    let course = course(false);
    let mut screen = Screen::new(&course, WIDE);
    assert!(screen.rect(&ChromeButton::Settings).is_none());
    screen.frame.set_learner_prefs(LearnerPrefs {
        text: TextSize::Largest,
        high_contrast: true,
        less_motion: Some(true),
    });
    screen.pressed(Vec::new());
    assert_eq!(screen.frame.learner_prefs(), LearnerPrefs::default());
    assert!(!screen.player.learner_look().high_contrast);
}

#[test]
fn each_row_changes_what_the_player_draws() {
    let course = course(true);
    let mut screen = opened(&course, WIDE);
    let mut press = |setting| {
        let at = screen.rect(&row(setting)).expect("a row").center();
        screen.click(at);
        assert!(screen.frame.settings_open(), "a press keeps the list open");
        (
            screen.frame.learner_prefs(),
            bar_colors(&screen.player).0,
            screen.player.reduced_motion(),
        )
    };
    assert_eq!(press(LearnerSetting::TextSize).0.text, TextSize::Large);
    let (prefs, bar, _) = press(LearnerSetting::HighContrast);
    assert!(prefs.high_contrast);
    assert_eq!(bar, Color32::BLACK);
    let (prefs, _, reduced) = press(LearnerSetting::LessMotion);
    assert_eq!(prefs.less_motion, Some(true));
    assert!(reduced, "the runtime samples with less motion");
    assert_eq!(press(LearnerSetting::LessMotion).0.less_motion, Some(false));
    assert_eq!(
        ChromePalette::for_player(&screen.player),
        ChromePalette::HIGH_CONTRAST
    );
}

#[test]
fn the_device_starts_the_motion_and_the_learner_has_the_last_word() {
    let mut frame = PlayerFrame::new();
    frame.reduced_motion = true;
    assert!(frame.less_motion());
    frame.set_learner_prefs(LearnerPrefs {
        less_motion: Some(false),
        ..LearnerPrefs::default()
    });
    assert!(!frame.less_motion());
}

#[test]
fn a_phone_keeps_the_button_and_the_list_stays_in_the_window() {
    let course = course(true);
    let mut screen = opened(&course, PHONE);
    screen.frame.set_learner_prefs(LearnerPrefs {
        text: TextSize::Largest,
        ..LearnerPrefs::default()
    });
    let at = screen
        .rect(&row(LearnerSetting::Shortcuts))
        .expect("the last row");
    screen.click(at.center());
    assert!(screen.frame.shortcuts_open());
    let window = Rect::from_min_size(pos2(0.0, 0.0), PHONE);
    for setting in LearnerSetting::ALL {
        let rect = screen.rect(&row(setting)).expect("a row");
        assert!(window.contains_rect(rect), "{setting:?} at {rect:?}");
    }
    assert!(screen.rect(&ChromeButton::Settings).is_some());
}

#[test]
fn the_keyboard_opens_reads_and_closes_them() {
    let course = course(true);
    let mut screen = Screen::new(&course, WIDE);
    let button = FocusTarget::Chrome(ChromeButton::Settings);
    for _ in 0..30 {
        if screen.frame.focus_mut().focused() == Some(&button) {
            break;
        }
        screen.pressed(key(Key::Tab));
    }
    assert_eq!(screen.frame.focus_mut().focused(), Some(&button));
    screen.pressed(key(Key::Enter));
    assert!(screen.frame.settings_open());
    for _ in 0..4 {
        screen.pressed(key(Key::Tab));
    }
    assert_eq!(
        screen.frame.focus_mut().focused(),
        Some(&FocusTarget::Chrome(row(LearnerSetting::Shortcuts)))
    );
    screen.pressed(key(Key::Enter));
    assert!(screen.frame.shortcuts_open());
    let lines = screen.frame.shortcut_lines(&screen.player);
    assert!(lines.contains(&"Next (→)") && lines.contains(&"Play (Space)"));
    assert!(!lines.contains(&"Captions on/off (C)"), "no captions here");
    screen.pressed(key(Key::Escape));
    assert!(!screen.frame.settings_open());
    assert_eq!(screen.frame.focus_mut().focused(), Some(&button));
}

#[test]
fn a_course_without_the_players_keys_lists_only_those_that_always_work() {
    let mut course = course(true);
    course.player.keyboard_shortcuts = false;
    let screen = opened(&course, WIDE);
    let lines = screen.frame.shortcut_lines(&screen.player);
    assert_eq!(
        lines,
        [
            "Next control (Tab)",
            "Use the control (Enter)",
            "Close (Esc)"
        ]
    );
}

#[test]
fn a_screen_reader_hears_what_is_on() {
    let course = course(true);
    let mut screen = opened(&course, WIDE);
    let at = screen
        .rect(&row(LearnerSetting::HighContrast))
        .expect("a row");
    screen.click(at.center());
    let tree = build_access_tree(
        &screen.player,
        &screen.frame,
        screen.view.last_items(),
        true,
        true,
    );
    let node = |setting| {
        let target = Some(FocusTarget::Chrome(row(setting)));
        tree.nodes
            .iter()
            .find(|node| node.target == target)
            .expect("a node")
    };
    assert_eq!(node(LearnerSetting::HighContrast).pressed, Some(true));
    assert_eq!(node(LearnerSetting::LessMotion).pressed, Some(false));
    assert_eq!(
        node(LearnerSetting::TextSize).value.as_deref(),
        Some("100%")
    );
    assert_eq!(node(LearnerSetting::Shortcuts).expanded, Some(false));
}

#[test]
fn a_bar_on_one_slide_only_keeps_the_choice_on_the_others() {
    let mut course = course(true);
    course.player.show_bar = false;
    course.scenes[0].slides[0].player = Some(coursecraft_course::SlidePlayerOverrides {
        show_bar: Some(true),
        ..Default::default()
    });
    let mut screen = opened(&course, WIDE);
    let at = screen
        .rect(&row(LearnerSetting::HighContrast))
        .expect("a row");
    screen.click(at.center());
    assert!(screen.frame.learner_prefs().high_contrast);
    screen.player.handle(&Input::Jump {
        slide: "s2".to_owned(),
    });
    screen.pressed(Vec::new());
    assert!(screen.rect(&ChromeButton::Settings).is_none(), "no bar");
    assert!(screen.frame.learner_prefs().high_contrast);
    assert!(screen.player.learner_look().high_contrast);

    drop(screen);
    course.scenes[0].slides[0].player = None;
    assert!(!course.offers_learner_settings(), "no slide shows the bar");
}
