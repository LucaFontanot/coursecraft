//! Standalone web resume storage using browser `localStorage`.
//!
//! Used only for courses published with `standard: "web"` (never on LMS
//! launches). All storage operations are fallible and ignore errors such as
//! private browsing or quota exhaustion.

#[cfg(target_arch = "wasm32")]
use std::cell::RefCell;
#[cfg(test)]
use std::collections::BTreeMap;
#[cfg(target_arch = "wasm32")]
use std::rc::Rc;

use coursecraft_course::{Course, Issue, ResumeMode};
use coursecraft_logic::{Effect, Player, PlayerState, decode_suspend, encode_suspend};
#[cfg(target_arch = "wasm32")]
use eframe::wasm_bindgen::{JsCast as _, JsValue, closure::Closure};

/// Key-value storage backend for standalone web resume data.
pub trait SuspendStorage {
    /// Read the stored suspend string for `key`, if available.
    fn get(&self, key: &str) -> Option<String>;
    /// Save `value` under `key`, ignoring storage errors.
    fn set(&mut self, key: &str, value: &str);
    /// Remove `key` from storage, ignoring storage errors.
    fn remove(&mut self, key: &str);
}

impl<T: SuspendStorage + ?Sized> SuspendStorage for Box<T> {
    fn get(&self, key: &str) -> Option<String> {
        (**self).get(key)
    }

    fn set(&mut self, key: &str, value: &str) {
        (**self).set(key, value);
    }

    fn remove(&mut self, key: &str) {
        (**self).remove(key);
    }
}

/// Storage key for a course's web resume state.
#[must_use]
pub fn storage_key(course: &Course) -> String {
    format!("coursecraft:resume:{}", course.id)
}

/// Whether the start gate must ask a returning learner to resume or start over:
/// the course asks, and the restored player has left the slide the course starts
/// on or holds an answer. Ask before the first input.
#[must_use]
pub fn asks_to_resume(player: &Player<'_>) -> bool {
    player.course().player.resume == ResumeMode::Ask && player.has_progress()
}

/// In-memory [`SuspendStorage`] implementation for tests.
#[cfg(test)]
#[derive(Debug, Default, Clone)]
pub struct MemoryStorage {
    entries: BTreeMap<String, String>,
}

#[cfg(test)]
impl MemoryStorage {
    /// Read an entry directly for assertions.
    #[must_use]
    pub fn raw(&self, key: &str) -> Option<&str> {
        self.entries.get(key).map(String::as_str)
    }
}

#[cfg(test)]
impl SuspendStorage for MemoryStorage {
    fn get(&self, key: &str) -> Option<String> {
        self.entries.get(key).cloned()
    }

    fn set(&mut self, key: &str, value: &str) {
        self.entries.insert(key.to_owned(), value.to_owned());
    }

    fn remove(&mut self, key: &str) {
        self.entries.remove(key);
    }
}

/// Browser `localStorage` backend (wasm only).
#[cfg(target_arch = "wasm32")]
#[derive(Debug, Default, Clone, Copy)]
pub struct LocalStorage;

#[cfg(target_arch = "wasm32")]
impl LocalStorage {
    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }
}

#[cfg(target_arch = "wasm32")]
impl SuspendStorage for LocalStorage {
    fn get(&self, key: &str) -> Option<String> {
        Self::storage()?.get_item(key).ok().flatten()
    }

    fn set(&mut self, key: &str, value: &str) {
        if let Some(storage) = Self::storage() {
            let _ = storage.set_item(key, value);
        }
    }

    fn remove(&mut self, key: &str) {
        if let Some(storage) = Self::storage() {
            let _ = storage.remove_item(key);
        }
    }
}

/// Coordinates loading, saving, and clearing web resume data for one course.
#[derive(Debug)]
pub struct WebResume<S: SuspendStorage> {
    storage: S,
    key: String,
    last_state: Option<PlayerState>,
    last_saved: Option<String>,
    last_watched_count: usize,
}

impl<S: SuspendStorage> WebResume<S> {
    /// Create a resume coordinator for `course` backed by `storage`.
    #[must_use]
    pub fn new(storage: S, course: &Course) -> Self {
        Self {
            storage,
            key: storage_key(course),
            last_state: None,
            last_saved: None,
            last_watched_count: 0,
        }
    }

    /// Load a player from saved suspend data if present and valid, else start fresh.
    ///
    /// # Errors
    /// Returns validation issues if `course` itself is invalid.
    pub fn load_player<'c>(&self, course: &'c Course, seed: u32) -> Result<Player<'c>, Vec<Issue>> {
        if course.player.resume != ResumeMode::Never
            && let Some(raw) = self.storage.get(&self.key)
            && !raw.is_empty()
            && let Ok(decoded) = decode_suspend(course, &raw)
            && let Ok(player) = Player::resume(course, decoded)
        {
            return Ok(player);
        }
        Player::with_draw_seed(course, seed)
    }

    /// Update cached state and persist to storage when the slide, the learner's language or
    /// the watched video count changes, or when the time left in a quiz starts, passes a
    /// whole minute or ends.
    pub fn after_input(&mut self, course: &Course, state: &PlayerState, effects: &[Effect]) {
        // Most inputs leave the state alone; copy it only when it changed, and
        // into the old copy so its buffers are reused.
        match &mut self.last_state {
            Some(last) if *last == *state => {}
            Some(last) => last.clone_from(state),
            None => self.last_state = Some(state.clone()),
        }
        let current_watched: usize = state.videos_watched.values().map(|s| s.len()).sum();
        let watched_changed = current_watched != self.last_watched_count;
        let worth_saving = effects.iter().any(|effect| {
            matches!(
                effect,
                Effect::SlideEntered { .. }
                    | Effect::QuizTime { .. }
                    | Effect::QuestionTime { .. }
                    | Effect::LanguageChanged { .. }
            )
        });
        if worth_saving || watched_changed {
            self.last_watched_count = current_watched;
            self.save(course, state);
        }
    }

    /// Persist the latest known state (used on `pagehide`).
    pub fn save_current(&mut self, course: &Course) {
        if let Some(state) = self.last_state.clone() {
            self.save(course, &state);
        }
    }

    /// Clear any saved resume data for this course.
    pub fn clear(&mut self) {
        self.storage.remove(&self.key);
        self.last_saved = None;
        self.last_state = None;
        self.last_watched_count = 0;
    }

    fn save(&mut self, course: &Course, state: &PlayerState) {
        // Nothing reads it back, and an older version's data must not return later.
        if course.player.resume == ResumeMode::Never {
            self.storage.remove(&self.key);
            return;
        }
        let encoded = encode_suspend(course, state);
        if self.last_saved.as_deref() != Some(encoded.as_str()) {
            self.storage.set(&self.key, &encoded);
            self.last_saved = Some(encoded);
        }
    }
}

/// Shared handle to the browser `localStorage` resume coordinator.
#[cfg(target_arch = "wasm32")]
pub type WebResumeHandle = Rc<RefCell<WebResume<LocalStorage>>>;

/// Initialize a standalone web player, resuming from `localStorage` if valid.
///
/// # Errors
/// Returns joined validation issues if the course cannot be played.
#[cfg(target_arch = "wasm32")]
pub fn init_web_player(
    course: &'static Course,
) -> Result<(Player<'static>, WebResumeHandle, f64), String> {
    let resume = WebResume::new(LocalStorage, course);
    let mut player = resume
        .load_player(course, crate::lms::fresh_seed())
        .map_err(crate::app::format_issues)?;
    player.set_host_info(coursecraft_logic::HostInfo {
        learner_name: None,
        date: Some(crate::lms::today_date()),
    });
    let handle = Rc::new(RefCell::new(resume));
    register_page_hide(&handle, course);
    Ok((player, handle, crate::lms::now_ms()))
}

/// Record effects and save to `localStorage` after a slide change.
#[cfg(target_arch = "wasm32")]
pub fn after_input(
    handle: &WebResumeHandle,
    course: &Course,
    state: &PlayerState,
    effects: &[Effect],
) {
    if let Ok(mut guard) = handle.try_borrow_mut() {
        guard.after_input(course, state, effects);
    }
}

/// Clear saved `localStorage` resume data for this course.
#[cfg(target_arch = "wasm32")]
pub fn clear(handle: &WebResumeHandle) {
    if let Ok(mut guard) = handle.try_borrow_mut() {
        guard.clear();
    }
}

/// Whether a `visibilitychange` event must save the resume state: only when the page became
/// hidden. Mobile browsers often skip `pagehide` when they suspend or kill a background tab.
#[must_use]
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
fn should_save_on_visibility(hidden: bool) -> bool {
    hidden
}

#[cfg(target_arch = "wasm32")]
fn register_page_hide(handle: &WebResumeHandle, course: &'static Course) {
    let Some(win) = web_sys::window() else {
        return;
    };
    let handle_clone = Rc::clone(handle);
    let closure = Closure::<dyn FnMut(JsValue)>::wrap(Box::new(move |_event| {
        if let Ok(mut guard) = handle_clone.try_borrow_mut() {
            guard.save_current(course);
        }
    }));
    let js_fn: &js_sys::Function = closure.as_ref().unchecked_ref();
    let _ = win.add_event_listener_with_callback("pagehide", js_fn);
    // Intentional leak: listener must remain active until the browser tears down the page.
    closure.forget();

    let Some(doc) = win.document() else {
        return;
    };
    let handle_clone = Rc::clone(handle);
    let doc_clone = doc.clone();
    let visibility = Closure::<dyn FnMut(JsValue)>::wrap(Box::new(move |_event| {
        if should_save_on_visibility(doc_clone.hidden())
            && let Ok(mut guard) = handle_clone.try_borrow_mut()
        {
            guard.save_current(course);
        }
    }));
    let js_fn: &js_sys::Function = visibility.as_ref().unchecked_ref();
    let _ = doc.add_event_listener_with_callback("visibilitychange", js_fn);
    // Intentional leak: same lifetime as the `pagehide` listener.
    visibility.forget();
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_course::{Course, Value};
    use coursecraft_logic::Input;

    const HELLO: &str = include_str!("../../../examples/hello-course/course.json");

    #[test]
    fn web_resume_round_trip_restores_slide_and_variables() {
        let course = Course::from_json(HELLO).expect("hello course");
        let mut storage = MemoryStorage::default();
        let key = storage_key(&course);

        {
            let mut resume = WebResume::new(storage.clone(), &course);
            let mut player = resume.load_player(&course, 1).expect("load player");
            let fx = player.handle(&Input::Start);
            resume.after_input(&course, player.state(), &fx);

            let fx = player.handle(&Input::Next);
            resume.after_input(&course, player.state(), &fx);
            let second_slide = player.current_slide().expect("on second slide").id.clone();
            assert_ne!(second_slide, course.scenes[0].slides[0].id);

            storage = resume.storage;
            assert!(storage.raw(&key).is_some(), "saved after slide change");
        }

        let resume2 = WebResume::new(storage, &course);
        let mut resumed = resume2.load_player(&course, 99).expect("resume player");
        resumed.handle(&Input::Start);
        assert_eq!(
            resumed.current_slide().map(|s| s.id.as_str()),
            Some(course.scenes[0].slides[1].id.as_str())
        );
    }

    #[test]
    fn web_resume_saves_the_time_left_in_a_quiz_every_minute() {
        let course = Course::from_json(
            r#"{ "schema_version": 1, "id": "timed", "title": "Timed",
                "quiz": { "passing_percent": 50, "time_limit_s": 600 },
                "scenes": [{ "id": "sc", "title": "Scene", "slides": [
                    { "id": "q", "title": "Question", "objects": [],
                      "question": { "kind": "multiple_choice", "prompt": "Pick", "points": 10,
                        "choices": [{ "id": "a", "text": "A", "correct": true },
                                    { "id": "b", "text": "B" }] } }] }] }"#,
        )
        .expect("course");
        let mut resume = WebResume::new(MemoryStorage::default(), &course);
        let mut player = resume.load_player(&course, 1).expect("load");
        for input in [Input::Start, Input::Tick { ms: 60_000 }] {
            let fx = player.handle(&input);
            resume.after_input(&course, player.state(), &fx);
        }
        // The page closes without a last save.
        let resume = WebResume::new(resume.storage, &course);
        let resumed = resume.load_player(&course, 1).expect("resume");
        assert_eq!(
            resumed.value("Quiz.TimeRemaining"),
            Some(Value::Number(540.0))
        );
    }

    #[test]
    fn web_resume_corrupt_data_starts_fresh() {
        let course = Course::from_json(HELLO).expect("hello course");
        let key = storage_key(&course);

        for bad in ["", "not-cc1", "cc1:!!!corrupted!!!"] {
            let mut storage = MemoryStorage::default();
            storage.set(&key, bad);
            let resume = WebResume::new(storage, &course);
            let mut player = resume.load_player(&course, 1).expect("fresh fallback");
            player.handle(&Input::Start);
            assert_eq!(
                player.current_slide().map(|s| s.id.as_str()),
                Some(course.scenes[0].slides[0].id.as_str())
            );
        }
    }

    #[test]
    fn web_resume_clear_removes_saved_data_and_starts_fresh() {
        let course = Course::from_json(HELLO).expect("hello course");
        let key = storage_key(&course);
        let mut resume = WebResume::new(MemoryStorage::default(), &course);
        let mut player = resume.load_player(&course, 1).expect("load");
        let fx = player.handle(&Input::Start);
        resume.after_input(&course, player.state(), &fx);
        let fx = player.handle(&Input::Next);
        resume.after_input(&course, player.state(), &fx);
        assert!(resume.storage.raw(&key).is_some());

        resume.clear();
        assert!(resume.storage.raw(&key).is_none());

        let mut fresh = resume.load_player(&course, 1).expect("fresh");
        fresh.handle(&Input::Start);
        assert_eq!(
            fresh.current_slide().map(|s| s.id.as_str()),
            Some(course.scenes[0].slides[0].id.as_str())
        );
    }

    #[test]
    fn web_resume_visibility_change_saves_only_when_hidden() {
        assert!(should_save_on_visibility(true));
        assert!(!should_save_on_visibility(false));

        let course = Course::from_json(HELLO).expect("hello course");
        let key = storage_key(&course);
        let mut resume = WebResume::new(MemoryStorage::default(), &course);
        let mut player = resume.load_player(&course, 1).expect("load");
        let fx = player.handle(&Input::Start);
        resume.after_input(&course, player.state(), &fx);
        let fx = player.handle(&Input::Next);
        resume.after_input(&course, player.state(), &fx);
        // Simulate a state that was never written (for example, a skipped pagehide).
        resume.storage.remove(&key);
        resume.last_saved = None;
        assert!(resume.storage.raw(&key).is_none());

        // Page became visible: nothing is written.
        if should_save_on_visibility(false) {
            resume.save_current(&course);
        }
        assert!(resume.storage.raw(&key).is_none());
        // Page became hidden: the latest state is written.
        if should_save_on_visibility(true) {
            resume.save_current(&course);
        }
        assert!(resume.storage.raw(&key).is_some());
    }

    #[test]
    fn web_resume_page_hide_saves_latest_state() {
        let course = Course::from_json(HELLO).expect("hello course");
        let var_name = course
            .variables
            .first()
            .map(|v| v.name.clone())
            .expect("hello course has a variable");

        let mut resume = WebResume::new(MemoryStorage::default(), &course);
        let mut player = resume.load_player(&course, 1).expect("load");
        let fx = player.handle(&Input::Start);
        resume.after_input(&course, player.state(), &fx);

        let mut state_with_var = player.state().clone();
        state_with_var
            .variables
            .insert(var_name.clone(), Value::Number(42.0));
        resume.after_input(&course, &state_with_var, &[]);
        resume.save_current(&course);

        let mut resumed = resume.load_player(&course, 2).expect("resume");
        resumed.handle(&Input::Start);
        assert_eq!(
            resumed.state().variables.get(&var_name),
            Some(&Value::Number(42.0))
        );
    }

    /// Storage holding a learner on the second slide.
    fn on_the_second_slide(course: &Course) -> MemoryStorage {
        let mut resume = WebResume::new(MemoryStorage::default(), course);
        let mut player = Player::new(course).expect("player");
        for input in [Input::Start, Input::Next] {
            let effects = player.handle(&input);
            resume.after_input(course, player.state(), &effects);
        }
        resume.storage
    }

    #[test]
    fn a_course_that_never_resumes_ignores_and_forgets_saved_progress() {
        let mut course = Course::from_json(HELLO).expect("hello course");
        let storage = on_the_second_slide(&course);
        course.player.resume = ResumeMode::Never;
        let key = storage_key(&course);
        assert!(storage.raw(&key).is_some());
        let mut resume = WebResume::new(storage.clone(), &course);
        let mut player = resume.load_player(&course, 1).expect("player");
        assert_eq!(player.state().slide, 0);
        let effects = player.handle(&Input::Start);
        resume.after_input(&course, player.state(), &effects);
        assert!(resume.storage.raw(&key).is_none());
    }

    #[test]
    fn the_start_gate_asks_only_when_there_is_progress_to_resume() {
        let mut course = Course::from_json(HELLO).expect("hello course");
        let storage = on_the_second_slide(&course);
        for (mode, asks) in [
            (ResumeMode::Always, false),
            (ResumeMode::Never, false),
            (ResumeMode::Ask, true),
        ] {
            course.player.resume = mode;
            let resume = WebResume::new(storage.clone(), &course);
            let player = resume.load_player(&course, 1).expect("player");
            assert_eq!(asks_to_resume(&player), asks, "{mode:?}");
        }
        course.player.resume = ResumeMode::Ask;
        let fresh = Player::new(&course).expect("player");
        assert!(!asks_to_resume(&fresh), "a first launch only shows Play");

        // A course that starts on a later slide: neither a first launch nor a
        // learner still on that slide has anything to resume.
        let mut later = course.clone();
        later.start_slide = course.slides().nth(1).map(|s| s.id.clone());
        assert!(later.start_slide.is_some());
        let mut player = Player::new(&later).expect("player");
        assert_eq!(player.state().slide, 1);
        assert!(!asks_to_resume(&player));
        player.handle(&Input::Start);
        assert!(!asks_to_resume(&player));
        player.handle(&Input::Previous);
        assert!(asks_to_resume(&player));
    }

    #[test]
    fn m112_f2_15_web_resume_flushes_on_watched_count_change() {
        let json = serde_json::json!({
            "schema_version": 1,
            "id": "m112-f2-15-web-resume",
            "title": "Web Resume Guard",
            "player": { "next_requires": { "kind": "videos_watched" } },
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [{
                    "id": "s1",
                    "title": "S1",
                    "duration_ms": 5000,
                    "objects": [{
                        "id": "v1",
                        "kind": { "type": "video", "src": "assets/v1.mp4", "autoplay": true },
                        "frame": { "x": 0.0, "y": 0.0, "w": 320.0, "h": 180.0 }
                    }]
                }]
            }]
        });
        let course = Course::from_json(&json.to_string()).expect("course");
        let key = storage_key(&course);
        let mut resume = WebResume::new(MemoryStorage::default(), &course);
        let mut player = resume.load_player(&course, 1).expect("load");
        let fx = player.handle(&Input::Start);
        resume.after_input(&course, player.state(), &fx);
        assert!(
            resume
                .storage
                .raw(&key)
                .is_some_and(|s| s.starts_with("cc2:"))
        );

        // Watch to completion via MediaTime (no SlideEntered effect).
        for t in (1000..=5000).step_by(1000) {
            let fx = player.handle(&Input::MediaTime {
                object: "v1".into(),
                at_ms: t as f64,
                duration_ms: Some(5000),
                since_ms: Some(1000),
            });
            resume.after_input(&course, player.state(), &fx);
        }
        let saved = resume.storage.raw(&key).expect("saved immediately");
        assert!(
            saved.starts_with("cc3:"),
            "expected immediate cc3: flush after video watched, got: {saved}"
        );

        let mut resumed = resume.load_player(&course, 1).expect("resume");
        resumed.handle(&Input::Start);
        assert!(resumed.can_next(), "watched video must survive reload");
    }
}
