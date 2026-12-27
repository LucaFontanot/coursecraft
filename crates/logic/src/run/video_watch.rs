//! What `next_requires: videos_watched` needs beside the watching itself, which
//! [`Player`] records where media play: videos that loop, videos with another file in
//! another language, and media that can not be loaded. See "Player navigation modes" in
//! `docs/spec/triggers.md`.

use std::collections::BTreeSet;

use coursecraft_course::{BACKGROUND_AUDIO_ID, NextRequirement, Object, ObjectKind, Slide};

use super::warn;
use crate::{Effect, Player};

impl<'c> Player<'c> {
    /// The first video of the current slide that still has to be watched before Next opens
    /// under `next_requires: videos_watched`. `None` under another rule.
    #[must_use]
    pub fn video_to_watch(&self) -> Option<&'c Object> {
        if self.next_rule() != NextRequirement::VideosWatched {
            return None;
        }
        self.unwatched_guard_video(self.current_slide()?)
    }

    /// A looping video goes back to its beginning: what it plays from here on is watched
    /// again, whatever the learner skipped in the round before.
    pub(super) fn start_next_video_round(&mut self, object: &str) {
        let Some(slide) = self.current_slide() else {
            return;
        };
        if let Some(entry) = self
            .st
            .video_watch_progress
            .get_mut(&slide.id)
            .and_then(|videos| videos.get_mut(object))
        {
            entry.at_frontier = true;
            entry.last_clip_ms = None;
            entry.budget_ms = 0.0;
        }
        self.reset_video_watch_wall(object);
    }

    /// The course changed to `slides`, the same ones in another language. A video with
    /// another file there starts over: how far the learner was, its length and a failure to
    /// load were those of the old file. One watched to its end stays watched.
    pub(super) fn forget_replaced_videos(&mut self, slides: &[&'c Slide]) {
        let replaced: BTreeSet<(String, String)> = self
            .slides
            .iter()
            .zip(slides)
            .filter(|(old, _)| {
                self.st.video_watch_progress.contains_key(&old.id)
                    || self.st.video_guard_failed.contains_key(&old.id)
                    || self.st.media_failures.iter().any(|(id, _)| *id == old.id)
            })
            .flat_map(|(old, new)| {
                old.objects
                    .iter()
                    .chain(old.layers.iter().flat_map(|layer| layer.objects.iter()))
                    .filter(|object| {
                        super::language::media_file(object)
                            != new
                                .object(&object.id)
                                .and_then(|(object, _)| super::language::media_file(object))
                    })
                    .map(|object| (old.id.clone(), object.id.clone()))
            })
            .collect();
        for (slide, object) in &replaced {
            if let Some(entry) = self
                .st
                .video_watch_progress
                .get_mut(slide)
                .and_then(|videos| videos.get_mut(object))
            {
                entry.furthest_clip_ms = 0.0;
                entry.last_clip_ms = None;
                entry.known_clip_len_ms = None;
                entry.at_frontier = true;
                entry.budget_ms = 0.0;
                entry.wall_since_report_ms = 0.0;
            }
            if let Some(failed) = self.st.video_guard_failed.get_mut(slide) {
                failed.remove(object);
            }
        }
        self.st
            .media_failures
            .retain(|failure| !replaced.contains(failure));
    }

    /// The host could not load the sound or video. A video stops holding Next, and neither
    /// lowers the background audio; it has not ended, so nothing else happens. One on the
    /// slide under a lightbox can fail too.
    pub(super) fn note_media_failure(&mut self, object: &str, out: &mut Vec<Effect>) {
        if object == BACKGROUND_AUDIO_ID {
            return;
        }
        let under_box = self
            .st
            .lightbox
            .as_ref()
            .and_then(|lightbox| self.slides.get(lightbox.base_slide).copied());
        let found = self
            .current_slide()
            .into_iter()
            .chain(under_box)
            .find_map(|slide| Some((slide.id.clone(), slide.object(object)?.0)));
        let Some((slide, found)) = found else {
            warn(out, format!("media object {object:?} does not exist"));
            return;
        };
        let video = matches!(found.kind, ObjectKind::Video { .. });
        if video {
            self.st
                .video_guard_failed
                .entry(slide.clone())
                .or_default()
                .insert(object.to_owned());
        }
        if video || matches!(found.kind, ObjectKind::Audio { .. }) {
            self.st.media_failures.insert((slide, object.to_owned()));
        }
    }

    /// The host reported a position of `object`: it plays after all.
    pub(super) fn media_plays_after_all(&mut self, object: &str) {
        if !self.st.media_failures.is_empty()
            && let Some(slide) = self.current_slide()
        {
            self.st
                .media_failures
                .remove(&(slide.id.clone(), object.to_owned()));
        }
    }

    pub(super) fn failed_on(&self, slide: &str, object: &str) -> bool {
        !self.st.media_failures.is_empty()
            && self
                .st
                .media_failures
                .contains(&(slide.to_owned(), object.to_owned()))
    }

    /// Whether the host could not load the sound or video `object` of the slide shown, and
    /// has not reported a position of it since.
    #[must_use]
    pub fn media_failed(&self, object: &str) -> bool {
        self.current_slide()
            .is_some_and(|slide| self.failed_on(&slide.id, object))
    }
}
