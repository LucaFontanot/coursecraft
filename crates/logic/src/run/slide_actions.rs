//! Trigger actions on the slide as a whole: move a timeline, stop all media, give
//! the focus, reset object states. See "Timelines", "Media" and "Object states" in
//! `docs/spec/triggers.md`.

use coursecraft_course::TimelineTarget;

use super::{Queue, TraceSink, warn};
use crate::{Effect, MAX_EVENTS_PER_INPUT, Player};

/// Timeline seeks one input may run. Two seeks that trigger each other end here.
pub(super) const MAX_SEEKS_PER_INPUT: usize = 64;

/// Where a `seek_timeline` action goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SeekPoint<'a> {
    Time(u32),
    Cue(&'a str),
    End,
}

impl<'a> SeekPoint<'a> {
    pub(super) fn of(ms: u32, cue: Option<&'a str>, end: bool) -> Self {
        match cue {
            Some(cue) => Self::Cue(cue),
            None if end => Self::End,
            None => Self::Time(ms),
        }
    }
}

/// A seek an action asked for. It waits until the events of the input are done, so
/// it never moves a clock that is being advanced.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PendingSeek {
    ms: u32,
    /// `None` is the base timeline.
    layer: Option<String>,
    /// The slide visit it was asked on; a seek of a slide that was left is dropped.
    epoch: u64,
}

impl<'c> Player<'c> {
    /// The last focus request of an action: a count that goes up with every request,
    /// and the object. The host gives that object the focus once per count.
    #[must_use]
    pub fn focus_request(&self) -> Option<(u64, &str)> {
        self.focus_request
            .as_ref()
            .map(|(count, object)| (*count, object.as_str()))
    }

    pub(super) fn ask_seek(
        &mut self,
        to: SeekPoint<'_>,
        timeline: Option<&TimelineTarget>,
        owner: Option<&str>,
        out: &mut Vec<Effect>,
    ) {
        let layer = TimelineTarget::layer_of(timeline, owner);
        let Some(slide) = self.slide() else { return };
        let duration = match layer.map(|id| (id, slide.layer(id))) {
            None => slide.duration_ms,
            Some((_, Some(layer))) => layer.duration_ms,
            Some((id, None)) => {
                warn(out, format!("layer {id:?} is not on this slide"));
                return;
            }
        };
        let ms = match to {
            SeekPoint::Time(ms) => ms,
            SeekPoint::End => duration,
            SeekPoint::Cue(id) => {
                match slide.timeline_cues(layer).iter().find(|cue| cue.id == id) {
                    Some(cue) => cue.at_ms,
                    None => {
                        warn(out, format!("cue {id:?} is not on this timeline"));
                        return;
                    }
                }
            }
        };
        self.pending_seeks.push(PendingSeek {
            ms,
            layer: layer.map(str::to_owned),
            epoch: self.st.epoch,
        });
    }

    /// Run the seeks actions asked for, and those that the crossed events ask for in turn.
    /// Their events come out of `budget`. Returns false when it ran out.
    pub(super) fn run_pending_seeks(
        &mut self,
        left: &mut usize,
        budget: &mut usize,
        out: &mut Vec<Effect>,
        mut trace: Option<&mut TraceSink<'_>>,
    ) -> bool {
        while !self.pending_seeks.is_empty() {
            for seek in std::mem::take(&mut self.pending_seeks) {
                if self.st.exited || seek.epoch != self.st.epoch {
                    continue;
                }
                if *budget == 0 {
                    self.pending_seeks.clear();
                    warn(
                        out,
                        format!(
                            "more than {MAX_EVENTS_PER_INPUT} events from one input; stopping (trigger loop?)"
                        ),
                    );
                    return false;
                }
                if *left == 0 {
                    self.pending_seeks.clear();
                    warn(
                        out,
                        format!(
                            "more than {MAX_SEEKS_PER_INPUT} timeline seeks from one input; stopping (trigger loop?)"
                        ),
                    );
                    return true;
                }
                *left -= 1;
                let mut q = Queue::new();
                let ms = u64::from(seek.ms);
                match &seek.layer {
                    Some(id) => {
                        self.seek_layer(id, ms, &mut q, out, trace.as_deref_mut(), budget);
                    }
                    None => {
                        let Some(slide) = self.slides.get(self.st.slide).copied() else {
                            return true;
                        };
                        // Parts of a video it passes over are skipped, as when the
                        // learner seeks.
                        self.st.video_runs.seeking = true;
                        self.seek_base(ms, slide, &mut q, out, trace.as_deref_mut(), budget);
                        self.st.video_runs.seeking = false;
                    }
                }
            }
        }
        true
    }

    /// Stop every clip of the slide. The background audio plays on.
    pub(super) fn stop_all_media(&mut self, out: &mut Vec<Effect>) {
        let playing: Vec<String> = self.st.media_playback.keys().cloned().collect();
        for object in playing {
            self.stop_media(&object, out);
        }
    }

    pub(super) fn set_focus(&mut self, object: &str, out: &mut Vec<Effect>) {
        if self.slide().is_none_or(|slide| {
            slide.object(object).is_none() && slide.interactive_group(object).is_none()
        }) {
            warn(out, format!("object {object:?} is not on this slide"));
            return;
        }
        let count = self
            .focus_request
            .as_ref()
            .map_or(1, |(count, _)| count.saturating_add(1));
        self.focus_request = Some((count, object.to_owned()));
        out.push(Effect::FocusRequested {
            object: object.to_owned(),
        });
    }

    /// Every object and interactive group of the slide and its layers back to its
    /// start state, each change firing `state_changes`, and none visited any more.
    pub(super) fn reset_object_states(&mut self, q: &mut Queue, out: &mut Vec<Effect>) {
        let Some(slide) = self.slide() else { return };
        let mut start = std::collections::BTreeMap::new();
        super::layers_states::seed_slide_states(slide, &mut start);
        // The state of an interactive group is the group's; its members follow it.
        let grouped = |id: &str| slide.interactive_group_of_object(id).is_some();
        let resets: Vec<(String, String)> =
            start.into_iter().filter(|(id, _)| !grouped(id)).collect();
        self.st.visited_objects.remove(&slide.id);
        for (id, state) in resets {
            self.set_state(&id, &state, q, out);
        }
    }
}
