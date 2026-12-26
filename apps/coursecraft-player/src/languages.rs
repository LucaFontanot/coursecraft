//! A course in several languages: which one the learner starts in, and the
//! change to another. See "Several languages" in `docs/spec/triggers.md`.

use std::collections::BTreeMap;

use coursecraft_course::{Course, same_language_tag};
use coursecraft_format::languages::course_in_language;
use coursecraft_logic::Effect;
use coursecraft_render::LanguageChoice;

use crate::app::Playing;

/// The most languages read from the browser's list.
#[cfg(target_arch = "wasm32")]
const MAX_WANTED: u32 = 16;

/// The course's languages, each made once, when it is first shown.
#[derive(Debug)]
pub struct Languages {
    /// The course as published, before master objects were put in its slides:
    /// the translations are kept by the ids it has there.
    authored: Course,
    shown: BTreeMap<String, &'static Course>,
}

impl Languages {
    /// `None` for a course in one language.
    #[must_use]
    pub fn new(authored: Course) -> Option<Self> {
        (!authored.languages.is_empty()).then(|| Self {
            authored,
            shown: BTreeMap::new(),
        })
    }

    /// The course in `tag`, ready for play; `main` when that is its language.
    fn course(&mut self, tag: &str, main: &'static Course) -> Option<&'static Course> {
        if same_language_tag(main.main_language(), tag) {
            return Some(main);
        }
        let tag = self.authored.course_language(tag)?.tag.clone();
        if let Some(&course) = self.shown.get(&tag) {
            return Some(course);
        }
        let mut course = course_in_language(&self.authored, &tag)?;
        course.build_id.clone_from(&main.build_id);
        if course.masters_need_play() {
            course = course.for_play().into_owned();
        }
        // At most one course for each language the package has.
        let course: &'static Course = Box::leak(Box::new(course));
        self.shown.insert(tag, course);
        Some(course)
    }
}

impl Playing {
    /// Offer the learner the languages of `authored` and show the first one:
    /// the one saved with the progress, the main one for progress saved
    /// without one, else the first of `wanted` the course has. Call this before
    /// the course starts.
    pub fn offer_languages(&mut self, authored: Course, wanted: &[String]) {
        let state = self.player.state();
        let first = state.language.clone().or_else(|| {
            state
                .visited
                .is_empty()
                .then(|| authored.best_language(wanted).to_owned())
        });
        let choices = authored
            .language_choices()
            .into_iter()
            .map(|(tag, name)| LanguageChoice {
                tag: tag.to_owned(),
                name: name.to_owned(),
            })
            .collect();
        let Some(languages) = Languages::new(authored) else {
            return;
        };
        self.languages = Some(languages);
        self.frame.languages.choices = choices;
        if let Some(first) = first {
            self.show_language(&first, None);
        }
    }

    /// Show the course in another of its languages. Nothing the learner did is
    /// lost; what is reported stays in the main language.
    pub fn show_language(&mut self, tag: &str, ctx: Option<&egui::Context>) {
        let main = self.player.report_course();
        let Some(course) = self
            .languages
            .as_mut()
            .and_then(|languages| languages.course(tag, main))
        else {
            return;
        };
        let effects = match self.player.change_language(course) {
            Ok(effects) => effects,
            Err(issues) => {
                log::warn!(
                    "the course cannot be shown in {tag}: {}",
                    crate::app::format_issues(issues)
                );
                return;
            }
        };
        if let Some(index) = self
            .frame
            .languages
            .choices
            .iter()
            .position(|choice| same_language_tag(&choice.tag, tag))
        {
            self.frame.languages.current = index;
        }
        if effects.is_empty() {
            return;
        }
        self.view.cancel_pointer_gesture();
        #[cfg(target_arch = "wasm32")]
        self.show_page_language(course);
        self.apply_language_effects(&effects, ctx);
        if let Some(ctx) = ctx {
            ctx.request_repaint();
        }
    }

    fn apply_language_effects(&mut self, effects: &[Effect], ctx: Option<&egui::Context>) {
        // Before the start there is no progress to save and nothing plays.
        if !self.player.state().started {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        self.save_language(effects);
        let followups = self
            .media
            .apply_signals(&self.player, effects, Some(&self.media_source));
        for signal in followups {
            if let Some(input) = self.media.current_input(signal) {
                self.handle_input(&input, ctx);
            }
        }
    }

    /// Remember the choice with the progress.
    #[cfg(target_arch = "wasm32")]
    fn save_language(&self, effects: &[Effect]) {
        let (course, state) = (self.player.report_course(), self.player.state());
        if let Some(lms) = &self.lms {
            crate::lms::after_input(lms, course, state, effects, self.start_ms);
        }
        if let Some(xapi) = &self.xapi {
            crate::lrs::after_input(xapi, course, state, effects);
        }
        if let Some(web_resume) = &self.web_resume {
            crate::web_resume::after_input(web_resume, course, state, effects);
        }
    }

    /// The page's own texts follow the course; the access layer sets the
    /// page's language and direction itself.
    #[cfg(target_arch = "wasm32")]
    fn show_page_language(&mut self, course: &Course) {
        crate::errors::set_strings(course);
        let title = self.player.display_text(&course.title);
        if let Some(layer) = &self.a11y {
            layer.set_title(&title);
        }
    }

    /// The languages the learner wants, most wanted first: the one the LMS
    /// holds for them, then the browser's.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn wanted_languages(&self) -> Vec<String> {
        self.lms
            .as_ref()
            .and_then(crate::lms::learner_language)
            .into_iter()
            .chain(browser_languages())
            .collect()
    }
}

#[cfg(target_arch = "wasm32")]
fn browser_languages() -> Vec<String> {
    use eframe::wasm_bindgen::{JsCast as _, JsValue};
    let read = |object: &JsValue, key: &str| {
        js_sys::Reflect::get(object, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
    };
    let Some(window) = web_sys::window() else {
        return Vec::new();
    };
    let navigator = read(window.as_ref(), "navigator");
    if navigator.is_undefined() || navigator.is_null() {
        return Vec::new();
    }
    if let Ok(list) = read(&navigator, "languages").dyn_into::<js_sys::Array>() {
        let tags: Vec<String> = (0..list.length().min(MAX_WANTED))
            .filter_map(|index| list.get(index).as_string())
            .collect();
        if !tags.is_empty() {
            return tags;
        }
    }
    read(&navigator, "language")
        .as_string()
        .into_iter()
        .collect()
}

/// The language of the desktop user's session, as a tag.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn session_languages() -> Vec<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .filter_map(|value| session_tag(&value))
        .collect()
}

/// `it_IT.UTF-8` is `it-IT`; the `C` locale names no language.
#[cfg(not(target_arch = "wasm32"))]
fn session_tag(value: &str) -> Option<String> {
    let tag = value.split(['.', '@']).next()?.trim();
    (!tag.is_empty() && tag != "C" && tag != "POSIX").then(|| tag.replace('_', "-"))
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;
    use coursecraft_logic::Input;

    fn course() -> Course {
        let mut course: Course = serde_json::from_value(serde_json::json!({
            "schema_version": coursecraft_course::SCHEMA_VERSION, "id": "two", "title": "Safety", "language": "en",
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [
                { "id": "s1", "title": "First", "objects": [] },
                { "id": "s2", "title": "Second", "objects": [] }
            ] }],
            "languages": [{ "tag": "it" }]
        }))
        .unwrap();
        for unit in coursecraft_format::languages::language_texts(&course, "it").unwrap() {
            let text = if unit.source == "First" {
                "Primo"
            } else {
                "Altro"
            };
            coursecraft_format::languages::set_translation(&mut course, "it", &unit.id, Some(text))
                .unwrap();
        }
        course
    }

    fn playing(wanted: &[&str]) -> Playing {
        let course = course();
        let mut playing = Playing::from_course(course.clone(), false).unwrap();
        let wanted: Vec<String> = wanted.iter().map(|tag| (*tag).to_owned()).collect();
        playing.offer_languages(course, &wanted);
        playing
    }

    #[test]
    fn the_first_language_is_the_first_wanted_one_the_course_has() {
        for (wanted, shown) in [
            (&["de", "it-IT", "en"][..], "it"),
            (&["en-GB", "it"][..], "en"),
            (&["de"][..], "en"),
            (&[][..], "en"),
        ] {
            let playing = playing(wanted);
            assert_eq!(playing.player.course().main_language(), shown, "{wanted:?}");
        }
    }

    #[test]
    fn a_change_keeps_the_slide_and_a_restart_keeps_the_language() {
        let mut playing = playing(&[]);
        playing.handle_input(&Input::Start, None);
        playing.handle_input(&Input::Next, None);
        playing.show_language("it", None);
        assert_eq!(playing.frame.languages.current, 1);
        assert_eq!(playing.player.state().slide, 1);
        assert_eq!(playing.player.course().main_language(), "it");
        assert_eq!(playing.player.report_course().main_language(), "en");
        playing.show_language("xx", None);
        assert_eq!(playing.player.course().main_language(), "it");

        let main = playing.player.report_course();
        let fresh = coursecraft_logic::Player::new(main).unwrap();
        playing.finish_restart(fresh, None);
        assert_eq!(playing.player.course().main_language(), "it");
        playing.show_language("en", None);
        assert_eq!(playing.player.state().language, None);
    }

    #[test]
    fn a_course_in_one_language_offers_nothing() {
        let mut one = course();
        one.languages.clear();
        let mut playing = Playing::from_course(one.clone(), false).unwrap();
        playing.offer_languages(one, &["it".to_owned()]);
        assert!(playing.languages.is_none());
        assert!(!playing.frame.languages.offered());
    }

    #[test]
    fn a_session_locale_is_read_as_a_tag() {
        assert_eq!(session_tag("it_IT.UTF-8").as_deref(), Some("it-IT"));
        assert_eq!(session_tag("C.UTF-8"), None);
        assert_eq!(session_tag(""), None);
    }
}
