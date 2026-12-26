//! `next_requires: media_ends`: Next waits until the videos on the slide have
//! played their whole length. See "Player navigation modes" in
//! `docs/spec/triggers.md`.

use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{NextRequirement, Object, ObjectKind, SeekbarBehaviour, Slide};

use super::{clip_map_of, object_visible_end_ms};
use crate::{Effect, Player};

/// How far ahead of the watched part a seek may land and still count as watching.
/// It covers a seek back to where the learner was, not a skip.
const SEEK_SLACK_MS: u64 = 1000;
/// How close a position report must be to the last seek to belong to the time
/// after it. Reports from before the seek can still arrive.
const REPORT_SLACK_MS: u64 = 2000;

/// How much of one video the learner has seen in this visit, in clip time.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct VideoRun {
    /// Everything before this has played.
    reached_ms: u64,
    /// The playback position lies past a part that has not played.
    skipped: bool,
    /// The last seek's target, until a report from after it arrives.
    sought_ms: Option<u64>,
}

/// The videos of the current visit. Runtime-only.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VideoRuns {
    /// By slide id and object id, so a lightbox does not mix with its base slide.
    runs: BTreeMap<(String, String), VideoRun>,
    /// Sounds and videos the host could not load in this visit, by the same ids.
    failed: BTreeSet<(String, String)>,
    /// Videos that became watched during the current input: slide and object id.
    watched: Vec<(String, String)>,
    /// A timeline seek, the learner's or an action's, is being applied.
    pub(super) seeking: bool,
}

impl VideoRuns {
    pub(super) fn clear(&mut self) {
        self.runs.clear();
        self.failed.clear();
        self.seeking = false;
    }

    /// Whether the host could not load `object` on `slide` during this visit.
    pub(super) fn has_failed(&self, slide: &str, object: &str) -> bool {
        self.failed.contains(&(slide.to_owned(), object.to_owned()))
    }
}

impl<'c> Player<'c> {
    /// Whether Next on the current slide waits for its videos. Hosts then
    /// report the position of every playing video.
    #[must_use]
    pub fn next_waits_for_videos(&self) -> bool {
        self.effective_player().next_requires == NextRequirement::MediaEnds
    }

    /// The video `object` on the current slide's base layer.
    fn base_video(&self, object: &str) -> Option<(&'c Slide, &'c Object)> {
        let slide = self.current_slide()?;
        let obj = slide.objects.iter().find(|o| o.id == object)?;
        matches!(obj.kind, ObjectKind::Video { .. }).then_some((slide, obj))
    }

    fn video_watched(&self, slide: &str, object: &str) -> bool {
        self.st
            .videos_watched
            .get(slide)
            .is_some_and(|videos| videos.contains(object))
    }

    /// The run of `object` when it still has to be watched under the rule.
    fn tracked_run(&mut self, object: &str) -> Option<(&'c Object, &mut VideoRun)> {
        let (slide, obj) = self.base_video(object)?;
        if self.video_watched(&slide.id, object) || !self.next_waits_for_videos() {
            return None;
        }
        let run = self
            .st
            .video_runs
            .runs
            .entry((slide.id.clone(), object.to_owned()))
            .or_default();
        Some((obj, run))
    }

    /// The video starts from its beginning.
    pub(super) fn video_run_started(&mut self, object: &str) {
        if let Some((_, run)) = self.tracked_run(object) {
            run.skipped = false;
            run.sought_ms = None;
        }
    }

    /// The learner moved the video to `file_ms`.
    pub(super) fn video_run_sought(&mut self, object: &str, file_ms: u64) {
        if let Some((obj, run)) = self.tracked_run(object) {
            let at = clip_map_of(obj, None)
                .file_to_clip_snapped_ms(file_ms)
                .unwrap_or(file_ms);
            run.skipped = at > run.reached_ms.saturating_add(SEEK_SLACK_MS);
            run.sought_ms = Some(at);
        }
    }

    /// The host reported the playing video at `file_ms`.
    pub(super) fn video_run_reported(&mut self, object: &str, file_ms: f64) {
        // It plays after all, so it holds Next again.
        if let Some(slide) = self.current_slide()
            && !self.st.video_runs.failed.is_empty()
        {
            self.st
                .video_runs
                .failed
                .remove(&(slide.id.clone(), object.to_owned()));
        }
        if let Some((obj, run)) = self.tracked_run(object) {
            // The caller checked that the position is finite and not negative.
            let file_ms = file_ms as u64;
            let at = clip_map_of(obj, None)
                .file_to_clip_snapped_ms(file_ms)
                .unwrap_or(file_ms);
            if let Some(target) = run.sought_ms {
                if at.abs_diff(target) > REPORT_SLACK_MS {
                    return;
                }
                run.sought_ms = None;
            }
            if !run.skipped {
                run.reached_ms = run.reached_ms.max(at);
            }
        }
    }

    /// The video ended, or its time on the slide did, while it was playing.
    pub(super) fn video_run_ended(&mut self, object: &str) {
        let whole = self
            .tracked_run(object)
            .is_some_and(|(_, run)| !run.skipped);
        if whole
            && let Some((slide, _)) = self.base_video(object)
            && self
                .st
                .videos_watched
                .entry(slide.id.clone())
                .or_default()
                .insert(object.to_owned())
        {
            self.st
                .video_runs
                .watched
                .push((slide.id.clone(), object.to_owned()));
        }
    }

    /// A looping video played to its end and starts its next round.
    pub(super) fn video_round_ended(&mut self, object: &str) {
        self.video_run_ended(object);
        self.video_run_started(object);
    }

    /// Report the videos that became watched during this input.
    pub(super) fn flush_videos_watched(&mut self, out: &mut Vec<Effect>) {
        for (slide, object) in self.st.video_runs.watched.drain(..) {
            out.push(Effect::VideoWatched { slide, object });
        }
    }

    /// The host could not load the sound or video. A video stops holding Next for this
    /// visit, and neither lowers the background audio; it has not ended, so nothing else
    /// happens. One on the slide under a lightbox can fail too.
    pub(super) fn note_media_failure(&mut self, object: &str) {
        let has_clip = |slide: &Slide| {
            slide.object(object).is_some_and(|(o, _)| {
                matches!(o.kind, ObjectKind::Audio { .. } | ObjectKind::Video { .. })
            })
        };
        let base = self
            .st
            .lightbox
            .as_ref()
            .and_then(|lb| self.slides.get(lb.base_slide).copied());
        let slide = self
            .current_slide()
            .into_iter()
            .chain(base)
            .find(|slide| has_clip(slide))
            .map(|slide| slide.id.clone());
        if let Some(slide) = slide {
            self.st.video_runs.failed.insert((slide, object.to_owned()));
        }
    }

    /// Whether the host could not load the sound or video `object` of the slide shown, and
    /// has not reported a position of it since.
    #[must_use]
    pub fn media_failed(&self, object: &str) -> bool {
        self.current_slide()
            .is_some_and(|slide| self.st.video_runs.has_failed(&slide.id, object))
    }

    /// Whether the learner can move the slide back to a video whose time on it is over.
    fn can_go_back_to_video(&self) -> bool {
        let settings = self.effective_player();
        settings.show_bar
            && settings.show_seekbar
            && self.course.player.seekbar != SeekbarBehaviour::Locked
    }

    /// The learner is about to seek the slide from `old` to `target`: a video
    /// whose time on the slide lies in between is passed over.
    pub(super) fn videos_passed_over(&mut self, slide: &Slide, old: u32, target: u32) {
        for obj in &slide.objects {
            if object_visible_end_ms(obj, slide.duration_ms)
                .is_some_and(|end| old < end && end <= target)
                && let Some((_, run)) = self.tracked_run(&obj.id)
            {
                run.skipped = true;
            }
        }
    }

    /// Whether no video on the current slide still has to be watched.
    ///
    /// Only base-layer videos count: the learner may never open a layer. A hidden
    /// video, one that could not be loaded, and one whose time on the slide passed
    /// do not hold Next: they cannot be played any more. A skipped video whose time
    /// passed still does where the learner can seek the slide back to it.
    pub(crate) fn videos_done(&self) -> bool {
        self.first_unwatched_video().is_none()
    }

    /// The first video on the current slide that still has to be watched before
    /// Next opens under `next_requires: media_ends`. `None` under another rule.
    #[must_use]
    pub fn video_to_watch(&self) -> Option<&'c Object> {
        if self.next_waits_for_videos() {
            self.first_unwatched_video()
        } else {
            None
        }
    }

    fn first_unwatched_video(&self) -> Option<&'c Object> {
        let slide = self.current_slide()?;
        slide.objects.iter().find(|obj| {
            if !matches!(obj.kind, ObjectKind::Video { .. })
                || self.video_watched(&slide.id, &obj.id)
                || self.object_state(&obj.id) == Some("hidden")
                || slide
                    .interactive_group_of_object(&obj.id)
                    .is_some_and(|(group, _)| self.object_state(&group.id) == Some("hidden"))
            {
                return false;
            }
            let key = (slide.id.clone(), obj.id.clone());
            if self.st.video_runs.failed.contains(&key) {
                return false;
            }
            let on_slide = object_visible_end_ms(obj, slide.duration_ms)
                .is_none_or(|end| self.st.base.ms < end);
            let skipped = self
                .st
                .video_runs
                .runs
                .get(&key)
                .is_some_and(|run| run.skipped);
            on_slide || (skipped && self.can_go_back_to_video())
        })
    }
}
