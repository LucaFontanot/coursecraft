use super::*;
use crate::focus::{ChromeButton, ExternalFocus, FocusTarget};
use coursecraft_course::Course;
use egui::{Event, pos2};

struct Harness {
    ctx: egui::Context,
    frame: PlayerFrame,
    view: SlideView,
    size: Vec2,
    time: f64,
}

impl Harness {
    fn new(size: Vec2, languages: &[(&str, &str)]) -> Self {
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let mut frame = PlayerFrame::new();
        frame.languages.choices = languages
            .iter()
            .map(|(tag, name)| LanguageChoice {
                tag: (*tag).to_owned(),
                name: (*name).to_owned(),
            })
            .collect();
        Self {
            ctx,
            frame,
            view: SlideView::new(),
            size,
            time: 0.0,
        }
    }

    fn run(&mut self, player: &Player<'_>, events: Vec<Event>) -> FrameOutput {
        self.time += 0.1;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut output = FrameOutput::default();
        let (frame, view) = (&mut self.frame, &mut self.view);
        let full = self.ctx.run_ui(raw, |ui| {
            output = frame.show(ui, player, view, None);
        });
        full.drop_without_applying_deltas();
        output
    }

    fn popup(&self) -> Rect {
        self.frame.languages.popup.expect("the menu is painted")
    }
}

const TWO: &[(&str, &str)] = &[("en", "English"), ("it", "Italiano")];

fn player(start: bool) -> Player<'static> {
    let json = include_str!("../../../../examples/hello-course/course.json");
    let course: &'static Course = Box::leak(Box::new(Course::from_json(json).expect("course")));
    let mut player = Player::new(course).expect("player");
    if start {
        player.handle(&Input::Start);
    }
    player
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

fn key(key: egui::Key) -> Vec<Event> {
    vec![Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::default(),
    }]
}

#[test]
fn a_course_in_one_language_has_no_button() {
    let player = player(true);
    let mut harness = Harness::new(vec2(1280.0, 720.0), &[]);
    harness.run(&player, Vec::new());
    assert!(!harness.frame.chrome_visibility().language);
    harness.frame.awaiting_start = true;
    harness.run(&player, Vec::new());
    assert_eq!(harness.frame.languages.gate_button_rect(), None);
}

#[test]
fn a_click_on_a_language_reports_it_once() {
    let player = player(true);
    let mut harness = Harness::new(vec2(1280.0, 720.0), TWO);
    harness.run(&player, Vec::new());
    let button = harness
        .frame
        .chrome_rect(&ChromeButton::Language)
        .expect("the strip has the button");
    harness.run(&player, click(button.center()));
    harness.run(&player, Vec::new());
    let popup = harness.popup();
    // The second of two rows.
    let row = pos2(popup.center().x, popup.bottom() - popup.height() * 0.25);
    let output = harness.run(&player, click(row));
    assert_eq!(output.language.as_deref(), Some("it"));
    assert!(
        output.inputs.is_empty(),
        "the slide does not hear the click"
    );
    assert!(!harness.frame.languages.is_open());
    assert_eq!(harness.run(&player, Vec::new()).language, None);
}

#[test]
fn the_menu_works_by_keyboard() {
    let player = player(true);
    let mut harness = Harness::new(vec2(1280.0, 720.0), TWO);
    harness.run(&player, Vec::new());
    let activate = || ExternalFocus::Activated(FocusTarget::Chrome(ChromeButton::Language));
    harness.frame.focus_mut().external(activate());
    harness.run(&player, Vec::new());
    assert!(harness.frame.languages.is_open());
    assert_eq!(harness.frame.languages.announced_name(), "English");
    harness.run(&player, key(egui::Key::ArrowDown));
    assert_eq!(harness.frame.languages.announced_name(), "Italiano");
    let output = harness.run(&player, key(egui::Key::Enter));
    assert_eq!(output.language.as_deref(), Some("it"));

    harness.frame.focus_mut().external(activate());
    harness.run(&player, Vec::new());
    let output = harness.run(&player, key(egui::Key::Escape));
    assert_eq!(output.language, None);
    assert!(!harness.frame.languages.is_open());
}

#[test]
fn the_start_gate_offers_the_languages_too() {
    let player = player(false);
    let mut harness = Harness::new(vec2(360.0, 640.0), TWO);
    harness.frame.awaiting_start = true;
    harness.run(&player, Vec::new());
    let button = harness
        .frame
        .languages
        .gate_button_rect()
        .expect("the gate has the button");
    let output = harness.run(&player, click(button.center()));
    assert!(!output.start);
    harness.run(&player, Vec::new());
    harness.run(&player, key(egui::Key::ArrowDown));
    let output = harness.run(&player, key(egui::Key::Enter));
    assert!(!output.start, "Enter picks while the menu is open");
    assert_eq!(output.language.as_deref(), Some("it"));
}

#[test]
fn a_long_list_stays_inside_a_small_window() {
    let names: Vec<(String, String)> = (0..40)
        .map(|index| (format!("x{index}"), format!("Language {index}")))
        .collect();
    let choices: Vec<(&str, &str)> = names
        .iter()
        .map(|(tag, name)| (tag.as_str(), name.as_str()))
        .collect();
    let player = player(true);
    let size = vec2(480.0, 320.0);
    let mut harness = Harness::new(size, &choices);
    harness.frame.languages.show_menu();
    harness.run(&player, Vec::new());
    let full = Rect::from_min_size(pos2(0.0, 0.0), size);
    assert!(full.contains_rect(harness.popup()));
}
