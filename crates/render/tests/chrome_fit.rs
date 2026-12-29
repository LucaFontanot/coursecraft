//! Player chrome and its menus stay inside a small window.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::{Course, LearnerPrefs, TextSize};
use coursecraft_logic::{Input, Player};
use coursecraft_render::{FrameOutput, LanguageChoice, PlayerFrame, view::SlideView};
use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use serde_json::json;

fn course(layout: &str, language: &str) -> Course {
    let buttons: Vec<_> = (0..8)
        .map(|i| {
            json!({
                "id": format!("b{i}"), "label": format!("Own button number {i}"),
                "steps": [{ "action": { "action": "stop_all_media" } }]
            })
        })
        .collect();
    Course::from_json(&json!({
        "schema_version": 1, "id": "c", "title": "A course with a fairly long title for bars",
        "language": language,
        "player": { "layout": layout, "learner_settings": true, "buttons": buttons,
            "show_submit": true },
        "resources": [{ "id": "r", "title": "Resource one", "target": { "kind": "url", "url": "https://example.com" } }],
        "glossary": [{ "id": "g", "term": "Term", "definition": "Words" }],
        "scenes": [{ "id": "sc", "title": "S", "slides": [{
            "id": "s1", "title": "Slide one", "duration_ms": 5000,
            "objects": [], "question": {
                "kind": "multiple_choice", "prompt": "Which one?",
                "choices": [{ "id": "a", "text": "A", "correct": true }, { "id": "b", "text": "B" }]
            }
        }] }]
    }).to_string()).expect("course")
}

struct H {
    ctx: egui::Context,
    frame: PlayerFrame,
    view: SlideView,
    size: egui::Vec2,
    time: f64,
}
impl H {
    fn new(size: egui::Vec2) -> Self {
        let ctx = egui::Context::default();
        coursecraft_render::install_fonts(&ctx);
        let mut frame = PlayerFrame::new();
        frame.languages.choices = vec![
            LanguageChoice {
                tag: "en".into(),
                name: "English".into(),
            },
            LanguageChoice {
                tag: "pt-BR".into(),
                name: "Português (Brasil)".into(),
            },
            LanguageChoice {
                tag: "hi".into(),
                name: "हिन्दी".into(),
            },
            LanguageChoice {
                tag: "zh-Hant".into(),
                name: "繁體中文".into(),
            },
            LanguageChoice {
                tag: "ar".into(),
                name: "العربية".into(),
            },
        ];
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
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            events,
            ..Default::default()
        };
        let mut out = FrameOutput::default();
        let (frame, view) = (&mut self.frame, &mut self.view);
        let full = self.ctx.run_ui(raw, |ui| {
            out = frame.show(ui, player, view, None);
        });
        full.drop_without_applying_deltas();
        out
    }
    fn window(&self) -> Rect {
        Rect::from_min_size(Pos2::ZERO, self.size)
    }
}

#[test]
fn chrome_and_menus_stay_inside_a_320_by_480_window() {
    for layout in ["classic", "top_bar", "sidebar", "sidebar_right"] {
        for language in ["en", "ar"] {
            let course = course(layout, language);
            let mut player = Player::new(&course).unwrap();
            player.handle(&Input::Start);
            let mut h = H::new(vec2(320.0, 480.0));
            h.frame.set_learner_prefs(LearnerPrefs {
                text: TextSize::Largest,
                high_contrast: false,
                less_motion: Some(true),
            });
            for _ in 0..5 {
                h.run(&player, Vec::new());
            }
            let window = h.window();
            let mut checked = 0;
            // Open the settings list through its chrome button by clicking.
            if let Some(settings) = h
                .frame
                .chrome_rect(&coursecraft_render::focus::ChromeButton::Settings)
            {
                checked += 1;
                assert!(
                    window.contains_rect(settings),
                    "{layout}/{language} settings button {settings:?}"
                );
                let at = settings.center();
                let click = |pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                h.run(
                    &player,
                    vec![Event::PointerMoved(at), click(true), click(false)],
                );
                for _ in 0..3 {
                    h.run(&player, Vec::new());
                }
                assert!(
                    h.frame.settings_open(),
                    "{layout}/{language} settings opened"
                );
                for setting in coursecraft_render::focus::LearnerSetting::ALL {
                    let rect = h
                        .frame
                        .chrome_rect(&coursecraft_render::focus::ChromeButton::Setting(setting))
                        .unwrap_or_else(|| panic!("{layout}/{language} row {setting:?} missing"));
                    assert!(
                        window.contains_rect(rect),
                        "{layout}/{language} row {setting:?} at {rect:?}"
                    );
                }
            }
            // Open the language list.
            if let Some(lang) = h
                .frame
                .chrome_rect(&coursecraft_render::focus::ChromeButton::Language)
            {
                checked += 1;
                assert!(
                    window.contains_rect(lang),
                    "{layout}/{language} language button {lang:?}"
                );
                let at = lang.center();
                let click = |pressed| Event::PointerButton {
                    pos: at,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                h.run(
                    &player,
                    vec![Event::PointerMoved(at), click(true), click(false)],
                );
                for _ in 0..3 {
                    h.run(&player, Vec::new());
                }
                assert!(
                    h.frame.languages.is_open(),
                    "{layout}/{language} language menu opened"
                );
            }
            assert!(checked > 0, "{layout}/{language}: no chrome at all");
        }
    }
}
