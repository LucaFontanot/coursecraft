//! The learner's own volume, mute, playback speed and settings (text size, contrast, motion), kept on the device: one
//! entry per course id, in the browser's `localStorage` or, for the desktop
//! player, in one small JSON file beside the caption choices. They never go to
//! an LMS and never enter the course.

use coursecraft_course::{Course, LearnerPrefs};
use coursecraft_logic::{PLAYBACK_RATES, Player};
use coursecraft_render::PlayerFrame;
use serde::{Deserialize, Serialize};

/// What is remembered. Whole percents, so a saved choice compares exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayerPrefs {
    /// The volume when not muted, 1..=100.
    pub volume: u8,
    /// Muted; `volume` is then the level unmuting goes back to.
    pub muted: bool,
    /// The playback speed, 100 for normal speed.
    pub speed: u16,
    /// Text size, contrast and motion.
    #[serde(skip_serializing_if = "is_default")]
    pub learner: LearnerPrefs,
}

fn is_default(prefs: &LearnerPrefs) -> bool {
    *prefs == LearnerPrefs::default()
}

impl Default for PlayerPrefs {
    fn default() -> Self {
        Self {
            volume: 100,
            muted: false,
            speed: 100,
            learner: LearnerPrefs::default(),
        }
    }
}

/// `value` as whole percents. Hostile floats become 0.
fn percent(value: f32) -> u16 {
    if value.is_finite() {
        (value * 100.0).round().clamp(0.0, 1000.0) as u16
    } else {
        0
    }
}

impl PlayerPrefs {
    /// The learner's choices as the player has them now. A control this course
    /// does not offer says nothing about the choice, so its value in `stored`
    /// stays: a later version of the course may show the control again.
    #[must_use]
    pub fn current(
        frame: &PlayerFrame,
        player: &Player<'_>,
        stored: Self,
        can_speed: bool,
    ) -> Self {
        let settings = &player.course().player;
        let mut prefs = stored;
        if settings.show_bar && settings.show_volume {
            prefs.volume = percent(frame.audible_volume()).clamp(1, 100) as u8;
            prefs.muted = frame.volume() <= 0.0;
        }
        if settings.show_bar && settings.show_speed && can_speed {
            prefs.speed = percent(player.speed());
        }
        if player.course().offers_learner_settings() {
            prefs.learner = frame.learner_prefs();
        }
        prefs
    }

    /// Values a stored entry can hold, whatever was read.
    #[must_use]
    fn sanitized(self) -> Self {
        let known = PLAYBACK_RATES
            .iter()
            .any(|rate| percent(*rate) == self.speed);
        Self {
            volume: self.volume.clamp(1, 100),
            muted: self.muted,
            speed: if known { self.speed } else { 100 },
            learner: self.learner,
        }
    }

    /// Set the frame's volume and the player's speed to the saved choice. A
    /// course that does not show a control does not get its value, so a learner
    /// is never left muted with no way back.
    /// `can_speed` is whether the media can play at another speed.
    pub fn apply(
        self,
        course: &Course,
        frame: &mut PlayerFrame,
        player: &mut Player<'_>,
        can_speed: bool,
    ) {
        let settings = &course.player;
        if settings.show_bar && settings.show_volume {
            frame.set_volume(f32::from(self.volume) / 100.0);
            if self.muted {
                frame.toggle_mute();
            }
        }
        if course.offers_learner_settings() {
            frame.set_learner_prefs(self.learner);
        }
        // `set_speed` itself ignores a course that hides the speed control.
        if settings.show_bar && can_speed {
            player.set_speed(f32::from(self.speed) / 100.0);
        }
    }

    /// Read a stored entry; anything unreadable is the default.
    #[cfg(any(target_arch = "wasm32", test))]
    #[must_use]
    pub fn from_storage(text: &str) -> Self {
        serde_json::from_str::<Self>(text)
            .unwrap_or_default()
            .sanitized()
    }

    /// The entry to store, or `None` for the default choice.
    #[cfg(any(target_arch = "wasm32", test))]
    #[must_use]
    pub fn to_storage(self) -> Option<String> {
        if self == Self::default() {
            return None;
        }
        serde_json::to_string(&self).ok()
    }
}

/// Storage key for one course's choice in the browser.
#[cfg(any(target_arch = "wasm32", test))]
#[must_use]
pub fn storage_key(course_id: &str) -> String {
    format!("coursecraft:player:{course_id}")
}

/// Read the saved choice for `course_id`; anything missing or unreadable is the
/// default choice.
#[cfg(target_arch = "wasm32")]
#[must_use]
pub fn load(course_id: &str) -> PlayerPrefs {
    web_sys::window()
        .and_then(|w| w.local_storage().ok().flatten())
        .and_then(|s| s.get_item(&storage_key(course_id)).ok().flatten())
        .map(|text| PlayerPrefs::from_storage(&text))
        .unwrap_or_default()
}

/// Save the choice, or forget it when it is the default.
#[cfg(target_arch = "wasm32")]
pub fn save(course_id: &str, prefs: PlayerPrefs) {
    let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) else {
        return;
    };
    let key = storage_key(course_id);
    match prefs.to_storage() {
        Some(text) => {
            let _ = storage.set_item(&key, &text);
        }
        None => {
            let _ = storage.remove_item(&key);
        }
    }
}

/// The largest prefs file read, in bytes. A bigger file is ignored.
#[cfg(not(target_arch = "wasm32"))]
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// The most courses remembered; a new course is not saved once the file is full.
#[cfg(not(target_arch = "wasm32"))]
const MAX_COURSES: usize = 200;

#[cfg(not(target_arch = "wasm32"))]
type PrefsMap = std::collections::BTreeMap<String, PlayerPrefs>;

/// The desktop player's file, in the folder of the caption choices. `None` when
/// no config folder is known, and in tests.
#[cfg(not(target_arch = "wasm32"))]
fn prefs_path() -> Option<std::path::PathBuf> {
    crate::caption_prefs::prefs_path().map(|path| path.with_file_name("player-sound-prefs.json"))
}

/// The whole file; missing, oversized or unreadable is empty.
#[cfg(not(target_arch = "wasm32"))]
fn read_map(path: &std::path::Path) -> PrefsMap {
    let Ok(meta) = std::fs::metadata(path) else {
        return PrefsMap::new();
    };
    if meta.len() > MAX_FILE_BYTES {
        return PrefsMap::new();
    }
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Read the saved choice for `course_id` from `path`.
#[cfg(not(target_arch = "wasm32"))]
fn load_from(path: &std::path::Path, course_id: &str) -> PlayerPrefs {
    read_map(path)
        .get(course_id)
        .copied()
        .unwrap_or_default()
        .sanitized()
}

/// Save the choice for `course_id` into `path`, or forget it when it is the
/// default. Write errors are ignored: the choice then lasts the session only.
#[cfg(not(target_arch = "wasm32"))]
fn save_to(path: &std::path::Path, course_id: &str, prefs: PlayerPrefs) {
    let mut map = read_map(path);
    if prefs == PlayerPrefs::default() {
        if map.remove(course_id).is_none() {
            return;
        }
    } else if map.contains_key(course_id) || map.len() < MAX_COURSES {
        map.insert(course_id.to_owned(), prefs);
    } else {
        return;
    }
    let Ok(text) = serde_json::to_string(&map) else {
        return;
    };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, text);
}

/// Read the saved choice for `course_id` from the user's config folder.
#[cfg(not(target_arch = "wasm32"))]
#[must_use]
pub fn load(course_id: &str) -> PlayerPrefs {
    prefs_path().map_or_else(PlayerPrefs::default, |p| load_from(&p, course_id))
}

/// Save the choice into the user's config folder.
#[cfg(not(target_arch = "wasm32"))]
pub fn save(course_id: &str, prefs: PlayerPrefs) {
    if let Some(path) = prefs_path() {
        save_to(&path, course_id, prefs);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = include_str!("../../../examples/hello-course/course.json");

    fn course() -> Course {
        let mut course = Course::from_json(HELLO).expect("hello course");
        course.player.show_bar = true;
        course.player.show_volume = true;
        course.player.show_speed = true;
        course
    }

    #[test]
    fn a_saved_choice_comes_back_and_unmuting_returns_to_its_level() {
        let course = course();
        let mut frame = PlayerFrame::new();
        let mut player = Player::new(&course).expect("player");
        let none = PlayerPrefs::default();
        assert_eq!(PlayerPrefs::current(&frame, &player, none, true), none);
        frame.set_volume(0.4);
        frame.toggle_mute();
        player.set_speed(1.5);
        let prefs = PlayerPrefs::current(&frame, &player, none, true);
        assert_eq!(
            prefs,
            PlayerPrefs {
                volume: 40,
                muted: true,
                speed: 150,
                ..PlayerPrefs::default()
            }
        );
        let text = prefs.to_storage().expect("stored");
        assert_eq!(PlayerPrefs::from_storage(&text), prefs);

        let mut frame = PlayerFrame::new();
        let mut player = Player::new(&course).expect("player");
        prefs.apply(&course, &mut frame, &mut player, true);
        assert_eq!(PlayerPrefs::current(&frame, &player, none, true), prefs);
        assert_eq!(frame.volume(), 0.0);
        frame.toggle_mute();
        assert!((frame.volume() - 0.4).abs() < 0.001);
    }

    #[test]
    fn a_hidden_control_does_not_get_the_saved_value() {
        let mut course = course();
        course.player.show_volume = false;
        course.player.show_speed = false;
        let mut frame = PlayerFrame::new();
        let mut player = Player::new(&course).expect("player");
        let saved = PlayerPrefs {
            volume: 40,
            muted: true,
            speed: 200,
            ..PlayerPrefs::default()
        };
        saved.apply(&course, &mut frame, &mut player, true);
        assert!((frame.volume() - 1.0).abs() < 0.001);
        assert!((player.speed() - 1.0).abs() < 0.001);
        // The choice itself is kept, so nothing is saved over it.
        assert_eq!(PlayerPrefs::current(&frame, &player, saved, true), saved);
    }

    #[test]
    fn a_shown_control_is_saved_next_to_the_kept_value_of_a_hidden_one() {
        let mut course = course();
        course.player.show_speed = false;
        let mut frame = PlayerFrame::new();
        let player = Player::new(&course).expect("player");
        let saved = PlayerPrefs {
            volume: 40,
            muted: true,
            speed: 200,
            ..PlayerPrefs::default()
        };
        frame.set_volume(0.7);
        let expected = PlayerPrefs {
            volume: 70,
            muted: false,
            speed: 200,
            ..PlayerPrefs::default()
        };
        assert_eq!(PlayerPrefs::current(&frame, &player, saved, true), expected);

        // The control shows, but the media cannot change speed here.
        let mut shown = course.clone();
        shown.player.show_speed = true;
        let player = Player::new(&shown).expect("player");
        assert_eq!(
            PlayerPrefs::current(&frame, &player, saved, false),
            expected
        );
    }

    #[test]
    fn the_learners_settings_come_back_where_the_course_offers_them() {
        let mut course = course();
        course.player.learner_settings = true;
        let learner = LearnerPrefs {
            text: coursecraft_course::TextSize::Large,
            high_contrast: true,
            less_motion: Some(false),
        };
        let saved = PlayerPrefs {
            learner,
            ..PlayerPrefs::default()
        };
        let text = saved.to_storage().expect("stored");
        assert_eq!(PlayerPrefs::from_storage(&text), saved);

        let mut frame = PlayerFrame::new();
        frame.reduced_motion = true;
        let mut player = Player::new(&course).expect("player");
        saved.apply(&course, &mut frame, &mut player, true);
        assert_eq!(frame.learner_prefs(), learner);
        assert!(!frame.less_motion(), "the learner's own choice wins");

        // The bar is off for the course and on for one slide: the choice counts.
        course.player.show_bar = false;
        course.scenes[0].slides[0].player = Some(coursecraft_course::SlidePlayerOverrides {
            show_bar: Some(true),
            ..Default::default()
        });
        let mut frame = PlayerFrame::new();
        let mut player = Player::new(&course).expect("player");
        saved.apply(&course, &mut frame, &mut player, true);
        assert_eq!(frame.learner_prefs(), learner);
        let kept = PlayerPrefs::current(&frame, &player, PlayerPrefs::default(), true);
        assert_eq!(kept.learner, learner);

        // A course without the settings neither uses nor forgets the choice.
        course.player.learner_settings = false;
        let mut frame = PlayerFrame::new();
        let mut player = Player::new(&course).expect("player");
        saved.apply(&course, &mut frame, &mut player, true);
        assert_eq!(frame.learner_prefs(), LearnerPrefs::default());
        assert_eq!(PlayerPrefs::current(&frame, &player, saved, true), saved);

        for text in [
            r#"{"learner":{"text":"giant"}}"#,
            r#"{"learner":7}"#,
            r#"{"learner":{"less_motion":"x"}}"#,
        ] {
            assert_eq!(PlayerPrefs::from_storage(text), PlayerPrefs::default());
        }
    }

    #[test]
    fn a_bad_entry_reads_as_something_the_player_can_use() {
        assert_eq!(PlayerPrefs::default().to_storage(), None);
        for text in ["", "not json", "[]", r#"{"volume":900}"#, r#"{"speed":3}"#] {
            assert_eq!(PlayerPrefs::from_storage(text), PlayerPrefs::default());
        }
        assert_eq!(PlayerPrefs::from_storage(r#"{"volume":0}"#).volume, 1);
        assert_eq!(PlayerPrefs::from_storage(r#"{"speed":125}"#).speed, 125);
    }

    #[test]
    fn the_desktop_file_keeps_a_choice_per_course_and_forgets_the_default() {
        let dir = std::env::temp_dir().join(format!("cc-player-prefs-{}", std::process::id()));
        let path = dir.join("nested").join("prefs.json");
        let quiet = PlayerPrefs {
            volume: 20,
            ..PlayerPrefs::default()
        };
        assert_eq!(load_from(&path, "a"), PlayerPrefs::default());
        save_to(&path, "a", quiet);
        save_to(&path, "b", quiet);
        assert_eq!(load_from(&path, "a"), quiet);
        save_to(&path, "a", PlayerPrefs::default());
        assert_eq!(load_from(&path, "a"), PlayerPrefs::default());
        assert_eq!(load_from(&path, "b"), quiet, "the other course is kept");
        std::fs::write(&path, "not json").expect("write");
        assert_eq!(load_from(&path, "b"), PlayerPrefs::default());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_key_is_its_own() {
        assert_eq!(storage_key("abc"), "coursecraft:player:abc");
        assert_ne!(storage_key("abc"), crate::caption_prefs::storage_key("abc"));
    }
}
