//! `next_requires: media_ends`: Next waits until the videos on the slide have
//! played their whole length. See "Player navigation modes" in
//! `docs/spec/triggers.md`.

use std::collections::BTreeMap;

use coursecraft_course::{NextRequirement, Object, ObjectKind, Slide};

use super::{clip_map_of, object_visible_end_ms};
use crate::Player;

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
    /// The learner's own timeline seek is being applied.
    pub(super) seeking: bool,
}

impl VideoRuns {
    pub(super) fn clear(&mut self) {
        self.runs.clear();
        self.seeking = false;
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
        if whole && let Some((slide, _)) = self.base_video(object) {
            self.st
                .videos_watched
                .entry(slide.id.clone())
                .or_default()
                .insert(object.to_owned());
        }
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
    /// video, and one whose time on the slide passed without a skip, cannot be
    /// played any more and do not hold Next.
    pub(crate) fn videos_done(&self) -> bool {
        let Some(slide) = self.current_slide() else {
            return true;
        };
        !slide.objects.iter().any(|obj| {
            if !matches!(obj.kind, ObjectKind::Video { .. })
                || self.video_watched(&slide.id, &obj.id)
                || self.object_state(&obj.id) == Some("hidden")
                || slide
                    .interactive_group_of_object(&obj.id)
                    .is_some_and(|(group, _)| self.object_state(&group.id) == Some("hidden"))
            {
                return false;
            }
            let skipped = self
                .st
                .video_runs
                .runs
                .get(&(slide.id.clone(), obj.id.clone()))
                .is_some_and(|run| run.skipped);
            skipped
                || object_visible_end_ms(obj, slide.duration_ms)
                    .is_none_or(|end| self.st.base.ms < end)
        })
    }
}
