//! Video Tools / Audio Tools › Play: play the selected clip in the editor.
//!
//! The clip plays on its own [`TimelinePlayback`], so trim and removed parts behave as in
//! timeline Play. Playing only reads the course: nothing is written and no undo step is made.

use crate::Editor;
use crate::timeline_playback::{DEFAULT_VIDEO_DECODE_TIMEOUT_MS, TimelinePlayback, TrackSpec};
use coursecraft_course::{Object, ObjectKind};
use coursecraft_playback::MediaKind;
use std::sync::Arc;

/// Why the web editor cannot play a clip: it has no editor playback backend.
const DESKTOP_ONLY: &str = "Playing in the editor is desktop-only";

/// The editor's clip player and what it is playing.
#[derive(Default)]
pub struct ClipPlay {
    /// Created on the first Play, so no audio device is opened before one.
    player: Option<TimelinePlayback>,
    now: Option<Playing>,
}

struct Playing {
    slide: String,
    object: String,
    /// The course playback revision at Play: an edit stops the clip.
    revision: u64,
    /// Time since the start of the kept clip.
    playhead_ms: u32,
    /// The editor clock at Play.
    started_mono: u64,
    /// The backend has reported a position at least once.
    has_position: bool,
}

impl ClipPlay {
    /// The player, to move its fake clock and read its calls.
    #[cfg(test)]
    pub(crate) fn player_for_test(&mut self) -> Option<&mut TimelinePlayback> {
        self.player.as_mut()
    }

    /// The player and playhead to draw `object` from, while that object plays.
    pub(crate) fn frame_source(&self) -> Option<(&str, &TimelinePlayback, u32)> {
        let now = self.now.as_ref()?;
        Some((&now.object, self.player.as_ref()?, now.playhead_ms))
    }
}

/// The volume, kind and file of an audio or video object.
fn media_of(object: &Object) -> Option<(TrackSpec, f32)> {
    let (src, kind, volume, trim, cuts, rate) = match &object.kind {
        ObjectKind::Audio {
            src,
            volume,
            trim,
            cuts,
            rate,
            ..
        } => (src, MediaKind::Audio, *volume, *trim, cuts, *rate),
        ObjectKind::Video {
            src,
            volume,
            trim,
            cuts,
            rate,
            ..
        } => (src, MediaKind::Video, *volume, *trim, cuts, *rate),
        _ => return None,
    };
    let spec = TrackSpec {
        object_id: object.id.clone(),
        src: src.clone(),
        kind,
        timing: object.timing,
        trim,
        cuts: cuts.clone(),
        rate,
    };
    Some((spec, volume))
}

impl Editor {
    /// Replace the clip player's backend (tests inject a fake).
    pub fn set_clip_player(&mut self, player: TimelinePlayback) {
        self.clip_play = ClipPlay {
            player: Some(player),
            now: None,
        };
    }

    /// The object whose clip is playing.
    #[must_use]
    pub fn playing_clip(&self) -> Option<&str> {
        self.clip_play.now.as_ref().map(|now| now.object.as_str())
    }

    /// The selected clip that Play would start, or why there is none.
    fn selected_clip(&self) -> Result<(TrackSpec, f32), &'static str> {
        let (_, object) =
            crate::ribbon::contextual::one(self).ok_or("Select one video or audio")?;
        let clip = media_of(object).ok_or("Select one video or audio")?;
        if self.media_get(&clip.0.src).is_none() {
            return Err("Media file is missing from the project");
        }
        Ok(clip)
    }

    /// Whether Play can run now, with the reason when it cannot.
    pub(crate) fn clip_play_available(&self) -> Result<(), &'static str> {
        if cfg!(target_arch = "wasm32") {
            return Err(DESKTOP_ONLY);
        }
        self.selected_clip().map(|_| ())
    }

    /// Play the selected clip from its start, or stop it when it is the one playing.
    pub(crate) fn toggle_clip_play(&mut self) {
        let Ok((spec, volume)) = self.selected_clip() else {
            return;
        };
        let was_playing = self.playing_clip() == Some(spec.object_id.as_str());
        self.stop_clip_play();
        if was_playing {
            return;
        }
        let Some(bytes) = self.media_get(&spec.src).map(Arc::clone) else {
            return;
        };
        self.timeline_playback.pause_play();
        let player = self
            .clip_play
            .player
            .get_or_insert_with(TimelinePlayback::create_default);
        player.start_clip(
            &self.selection.slide,
            &spec,
            bytes,
            volume,
            self.timeline_mono_ms,
        );
        self.clip_play.now = Some(Playing {
            slide: self.selection.slide.clone(),
            object: spec.object_id,
            revision: self.session.playback_revision,
            playhead_ms: 0,
            started_mono: self.timeline_mono_ms,
            has_position: false,
        });
    }

    /// Stop the playing clip.
    pub(crate) fn stop_clip_play(&mut self) {
        if self.clip_play.now.take().is_some()
            && let Some(player) = self.clip_play.player.as_mut()
        {
            player.reset();
        }
    }

    /// Advance the playing clip, or stop it when the author has moved on: another selection
    /// or slide, an edit, Preview, timeline Play, or a window that plays sound itself.
    pub(crate) fn update_clip_play(&mut self, ctx: &egui::Context) {
        let Some(now) = self.clip_play.now.as_ref() else {
            return;
        };
        let moved_on = self.selection.slide != now.slide
            || self.selection.ids().as_slice() != std::slice::from_ref(&now.object)
            || self.session.playback_revision != now.revision
            || self.preview.is_some()
            || self.timeline_playback.is_playing()
            || self.ui.audio_editor.open
            || self.ui.video_editor.open;
        if moved_on {
            self.stop_clip_play();
            return;
        }
        let playhead_ms = now.playhead_ms;
        let now_mono = self.timeline_mono_ms;
        let Some(player) = self.clip_play.player.as_mut() else {
            return;
        };
        let next = player.tick(playhead_ms, now_mono, u32::MAX);
        let finished = !player.is_playing() || player.clip_finished();
        let has_position = now.has_position || player.clip_has_position(&now.object);
        let timed_out = !has_position
            && now_mono.saturating_sub(now.started_mono) >= DEFAULT_VIDEO_DECODE_TIMEOUT_MS;
        // The backends report a file they cannot decode as ended: a clip that ends
        // before its time ever moved, or with an error, did not play.
        let error = player.clip_error(&now.object);
        let failure = if error.is_some() {
            Some(crate::tl!("Could not decode video"))
        } else if (finished && playhead_ms == 0) || timed_out {
            Some(if player.has_no_device() {
                crate::tl!("No audio output device")
            } else {
                crate::tl!("Could not play this clip")
            })
        } else {
            None
        };
        if let Some(message) = failure {
            self.stop_clip_play();
            self.ui.last_error = Some((message.to_owned(), self.ui.current_time));
            self.ui.error_history.push(message.to_owned());
        } else if finished {
            self.stop_clip_play();
        } else if let Some(now) = self.clip_play.now.as_mut() {
            now.playhead_ms = next;
            now.has_position = has_position;
        }
        ctx.request_repaint();
    }
}
