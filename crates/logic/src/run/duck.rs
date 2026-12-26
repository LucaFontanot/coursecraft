//! The background audio's level under a voice (see "Lowered under a voice" in
//! `docs/spec/triggers.md`).

use coursecraft_course::ObjectKind;

use crate::{MediaPlaybackState, Player};

/// How long the level takes to go from full to silent, in real milliseconds.
const DOWN_MS: f32 = 400.0;
/// How long the level takes to come back from silent to full.
const UP_MS: f32 = 1200.0;
/// How often a host redraws while the level moves.
const WAKE_MS: u32 = 33;

impl Player<'_> {
    /// The share of its volume the background audio plays at now, `0.0..=1.0`. Hosts
    /// multiply the track's own volume by it.
    #[must_use]
    pub fn background_level(&self) -> f32 {
        self.background_level
    }

    /// Move the level towards where it belongs, `ms` of real time later.
    pub(super) fn move_background_level(&mut self, ms: u32) {
        let target = self.background_level_target();
        let ms = ms as f32;
        self.background_level = if self.background_level > target {
            (self.background_level - ms / DOWN_MS).max(target)
        } else {
            (self.background_level + ms / UP_MS).min(target)
        };
    }

    /// When the host has to draw again for the level, while it moves.
    pub(crate) fn background_level_wake_ms(&self) -> Option<u32> {
        let moving = self.st.started
            && !self.st.exited
            && self.st.background.playing
            && (self.background_level - self.background_level_target()).abs() > f32::EPSILON;
        moving.then_some(WAKE_MS)
    }

    fn background_level_target(&self) -> f32 {
        self.course
            .background_audio
            .as_ref()
            .and_then(|audio| audio.duck_to)
            .filter(|level| level.is_finite() && self.a_voice_plays())
            .map_or(1.0, |level| level.clamp(0.0, 1.0))
    }

    /// Whether a sound, or a video with sound, plays on the slide the learner sees.
    fn a_voice_plays(&self) -> bool {
        let Some(slide) = self.current_slide() else {
            return false;
        };
        self.st
            .media_playback
            .iter()
            .filter(|(_, state)| matches!(state, MediaPlaybackState::Playing))
            .filter_map(|(id, _)| slide.object(id))
            .any(|(object, _)| match &object.kind {
                ObjectKind::Audio { volume, .. } => *volume > 0.0,
                ObjectKind::Video { volume, .. } => {
                    *volume > 0.0
                        && !self.st.muted_videos.contains(&object.id)
                        && !self.st.video_runs.has_failed(&slide.id, &object.id)
                }
                _ => false,
            })
    }
}
