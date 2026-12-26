//! Events that follow from what an input did: layers shown and hidden, media
//! started and paused, the slide being left, the focus moving, a slider let go.
//! See "Events that follow an input" in `docs/spec/triggers.md`.

use coursecraft_course::{Action, Cue, Event, ObjectKind, Slide, Trigger};

use super::slide_actions::MAX_SEEKS_PER_INPUT;
use super::{ClickCheck, Queue, TraceSink, matches};
use crate::{Effect, Input, MAX_EVENTS_PER_INPUT, MediaOp, Player};

/// Ids of the watch points [`time_cue`] makes. No authored id starts with `@`.
const TIME_CUE_PREFIX: &str = "@at:";

fn enabled_triggers(slide: &Slide) -> impl Iterator<Item = &Trigger> {
    slide
        .triggers
        .iter()
        .chain(slide.layers.iter().flat_map(|l| l.triggers.iter()))
        .filter(|t| !t.disabled)
}

/// The times (file time, ms) the slide's `media_reaches` triggers watch on
/// `object`, sorted, each once.
pub(super) fn watched_media_times(slide: &Slide, object: &str) -> Vec<u32> {
    let mut times: Vec<u32> = enabled_triggers(slide)
        .filter_map(|t| match &t.when {
            Event::MediaReaches { object: o, ms } if o == object => Some(*ms),
            _ => None,
        })
        .collect();
    times.sort_unstable();
    times.dedup();
    times
}

/// Whether a `media_reaches` trigger on `slide` listens to `object`, so the host
/// has to report its position while it plays.
#[must_use]
pub fn watches_media_time(slide: &Slide, object: &str) -> bool {
    enabled_triggers(slide)
        .any(|t| matches!(&t.when, Event::MediaReaches { object: o, .. } if o == object))
}

/// A `media_reaches` time as a watch point, so it follows the same rules as a cue.
pub(super) fn time_cue(ms: u32) -> Cue {
    Cue {
        id: format!("{TIME_CUE_PREFIX}{ms}"),
        at_ms: f64::from(ms),
        name: String::new(),
        pause: false,
    }
}

/// The time of a watch point made by [`time_cue`]; `None` for an authored cue.
pub(super) fn time_of_cue(cue: &Cue) -> Option<u32> {
    cue.id.strip_prefix(TIME_CUE_PREFIX)?.parse().ok()
}

/// Whether the action takes the learner off the slide or reopens it.
pub(super) fn leaves_slide(action: &Action) -> bool {
    matches!(
        action,
        Action::JumpToSlide { .. }
            | Action::LightboxSlide { .. }
            | Action::CloseLightbox
            | Action::RestartCourse
            | Action::RetryQuiz
            | Action::ReviewQuiz
            | Action::ExitReview
            | Action::ExitCourse
    )
}

/// The event an effect stands for, if any.
fn event_of(effect: &Effect) -> Option<Event> {
    match effect {
        Effect::LayerShown { layer } => Some(Event::LayerShown {
            layer: layer.clone(),
        }),
        Effect::LayerHidden { layer } => Some(Event::LayerHidden {
            layer: layer.clone(),
        }),
        Effect::Media {
            object,
            op: MediaOp::Play,
        } => Some(Event::MediaStarts {
            object: object.clone(),
        }),
        Effect::Media {
            object,
            op: MediaOp::Pause,
        } => Some(Event::MediaPauses {
            object: object.clone(),
        }),
        _ => None,
    }
}

impl<'c> Player<'c> {
    /// Whether a right click on `object` runs a trigger: its own, or its
    /// interactive group's.
    #[must_use]
    pub fn listens_for_right_click(&self, object: &str) -> bool {
        let watches = |id: &str| {
            self.slide_watches(&Event::RightClick {
                object: id.to_owned(),
            })
        };
        watches(object)
            || self
                .slide()
                .and_then(|slide| slide.interactive_group_of_object(object))
                .is_some_and(|(group, _)| watches(&group.id))
    }

    /// Whether letting go of the slider or dial `object` runs a trigger.
    #[must_use]
    pub fn listens_for_release(&self, object: &str) -> bool {
        self.slide_watches(&Event::SliderReleased {
            object: object.to_owned(),
        })
    }

    /// Whether the keyboard focus arriving on or leaving `object` runs a trigger.
    #[must_use]
    pub fn listens_for_focus(&self, object: &str) -> bool {
        let object = object.to_owned();
        self.slide_watches(&Event::FocusGained {
            object: object.clone(),
        }) || self.slide_watches(&Event::FocusLost { object })
    }

    /// Whether an enabled trigger on the current slide or its layers listens for `event`.
    pub(super) fn slide_watches(&self, event: &Event) -> bool {
        self.slide()
            .is_some_and(|slide| enabled_triggers(slide).any(|t| matches(&t.when, event)))
    }

    /// Fire the layer and media events for the effects from `from` on, then for
    /// the effects those triggers made, until nothing new comes. All rounds
    /// share one event budget, so layers that keep opening each other end.
    pub(super) fn run_follow_ups(
        &mut self,
        mut from: usize,
        input: Option<&Input>,
        out: &mut Vec<Effect>,
        mut trace: Option<&mut TraceSink<'_>>,
    ) {
        let mut budget = MAX_EVENTS_PER_INPUT;
        let mut seeks_left = MAX_SEEKS_PER_INPUT;
        // A looping clip that starts its next round has not been started again.
        let mut next_round = match input {
            Some(Input::MediaEnded { object }) => Some(object.as_str()),
            _ => None,
        };
        loop {
            if self.st.exited || self.st.reviewing_from.is_some() {
                return;
            }
            self.run_pending_seeks(&mut seeks_left, out, trace.as_deref_mut());
            let effects = out.get(from..).unwrap_or_default();
            // What happened before the last change of slide belongs to the old one.
            let here = effects
                .iter()
                .rposition(|effect| {
                    matches!(
                        effect,
                        Effect::SlideEntered { .. }
                            | Effect::LightboxOpened { .. }
                            | Effect::LightboxClosed { .. }
                    )
                })
                .map_or(0, |at| at.saturating_add(1));
            let mut q = Queue::new();
            for event in effects.iter().skip(here).filter_map(event_of) {
                if let Event::MediaStarts { object } = &event
                    && next_round == Some(object.as_str())
                {
                    next_round = None;
                    if self.media_loops(object) {
                        continue;
                    }
                }
                if self.slide_watches(&event) {
                    self.push(&mut q, event);
                }
            }
            next_round = None;
            if q.is_empty() {
                return;
            }
            let spent = budget == 0;
            from = out.len();
            self.process_with_budget(&mut q, out, trace.as_deref_mut(), &mut budget);
            if spent {
                return; // the loop warning is out
            }
        }
    }

    fn media_loops(&self, object: &str) -> bool {
        if object == coursecraft_course::BACKGROUND_AUDIO_ID {
            return self
                .course
                .background_audio
                .as_ref()
                .is_some_and(|audio| audio.looping);
        }
        self.slide()
            .and_then(|slide| slide.object(object))
            .is_some_and(|(obj, _)| super::audio_loops(obj))
    }

    /// Run the `slide_left` triggers of the slide the learner is leaving, while
    /// it is still the current slide. Its actions cannot change where the
    /// learner goes. Nothing fires in an answer review.
    pub(super) fn fire_slide_left(&mut self, out: &mut Vec<Effect>) {
        if !self.entered
            || !self.st.started
            || self.st.exited
            || self.st.reviewing_from.is_some()
            || !self.slide_watches(&Event::SlideLeft)
        {
            return;
        }
        let mut q = Queue::new();
        self.push(&mut q, Event::SlideLeft);
        self.leaving = true;
        self.process(&mut q, out, None);
        self.leaving = false;
    }

    /// Record the focused object and queue `focus_lost` and `focus_gained`.
    /// Returns whether anything was queued.
    pub(super) fn focus_moved(&mut self, focused: Option<String>, q: &mut Queue) -> bool {
        let before = std::mem::replace(&mut self.st.focused_object, focused.clone());
        if before == focused || self.st.reviewing_from.is_some() {
            return false;
        }
        let events = [
            before.map(|object| Event::FocusLost { object }),
            focused.map(|object| Event::FocusGained { object }),
        ];
        for event in events.into_iter().flatten() {
            if self.slide_watches(&event) {
                self.push(q, event);
            }
        }
        !q.is_empty()
    }

    /// Queue `slider_released` for a slider or dial the learner can use now.
    pub(super) fn input_released(&mut self, object: &str, q: &mut Queue) {
        let is_slider = self
            .slide()
            .and_then(|slide| slide.object(object))
            .is_some_and(|(obj, _)| {
                matches!(
                    obj.kind,
                    ObjectKind::Slider { .. } | ObjectKind::Dial { .. }
                )
            });
        if is_slider
            && matches!(
                self.click_check(object),
                ClickCheck::Reaches { .. } | ClickCheck::ReachesGroup { .. }
            )
        {
            self.push(
                q,
                Event::SliderReleased {
                    object: object.to_owned(),
                },
            );
        }
    }
}
