//! The navigation rules of one slide: the conditions that lock Next and
//! Previous, going on by itself, and which slides the slide numbers count.

use coursecraft_course::{Condition, PlayerButton, Slide, SlidePlayerOverrides, SlideTarget};

use super::{Queue, TraceSink, warn};
use crate::{BlockReason, Effect, Input, Player};

impl Player<'_> {
    /// Whether `rule` holds on `slide`, by its own settings or by those of the
    /// draw slide it stands in for.
    fn slide_rule(&self, slide: &Slide, rule: fn(&SlidePlayerOverrides) -> bool) -> bool {
        slide.player.as_ref().is_some_and(rule)
            || self
                .drawn
                .get(&slide.id)
                .and_then(|draw| self.course.slides().find(|s| s.id == *draw))
                .and_then(|draw| draw.player.as_ref())
                .is_some_and(rule)
    }

    /// Whether the condition `pick` finds on the current slide holds, or there is none.
    pub(crate) fn lock_is_open(
        &self,
        pick: fn(&SlidePlayerOverrides) -> Option<&Condition>,
    ) -> bool {
        self.current_slide().is_none_or(|slide| {
            slide
                .player
                .as_ref()
                .and_then(pick)
                .is_none_or(|condition| self.eval(condition, 0))
                || self.question_is_closed(slide)
        })
    }

    /// Whether `slide` holds a question that takes no more answers and was not answered
    /// right, or whose quiz is out of time. A lock there could wait for good for what
    /// only an answer brings, so none holds.
    fn question_is_closed(&self, slide: &Slide) -> bool {
        slide.question.is_some()
            && (self.quiz_time_over_on(slide)
                || (self.question_locked_on(slide)
                    && !self.st.answers.get(&slide.id).is_some_and(|a| a.correct)))
    }

    /// The number of `id` as the slide numbers count it, from 1. `None` for a slide
    /// that is not counted or not in play.
    #[must_use]
    pub fn counted_position(&self, id: &str) -> Option<usize> {
        let index = self.slide_position(id)?;
        self.is_counted(index)
            .then(|| (0..=index).filter(|i| self.is_counted(*i)).count())
    }

    /// Whether the Previous button works right now: false while the slide's
    /// `previous_when` condition does not hold. Never locked in an answer review.
    #[must_use]
    pub fn can_previous(&self) -> bool {
        !self.st.started
            || self.st.reviewing_from.is_some()
            || self.lock_is_open(|rules| rules.previous_when.as_ref())
    }

    /// Whether the player goes on by itself when the current slide's timeline ends.
    #[must_use]
    pub fn goes_on_by_itself(&self) -> bool {
        self.current_slide().is_some_and(|slide| {
            slide.duration_ms > 0 && self.slide_rule(slide, |rules| rules.auto_advance)
        })
    }

    /// Whether the slide numbers count the slide at play-order position `index`.
    pub(crate) fn is_counted(&self, index: usize) -> bool {
        self.slides
            .get(index)
            .is_some_and(|slide| !self.slide_rule(slide, |rules| rules.uncounted))
    }

    /// Whether an answer review shows `slide`.
    pub(super) fn shown_in_review(&self, slide: &Slide) -> bool {
        !self.slide_rule(slide, |rules| rules.skip_in_review)
    }

    /// The number of the current slide and how many slides are numbered, as the
    /// player bar shows them. `None` on a slide that is not counted.
    #[must_use]
    pub fn slide_number(&self) -> Option<(usize, usize)> {
        let current = self.st.slide;
        self.is_counted(current).then(|| {
            let total = (0..self.slides.len()).filter(|i| self.is_counted(*i));
            let before = (0..current).filter(|i| self.is_counted(*i)).count();
            (before.saturating_add(1), total.count())
        })
    }

    /// Whether something the learner has to finish first keeps the slide.
    fn slide_is_held(&self) -> bool {
        let open_question = self
            .current_slide()
            .is_some_and(|slide| slide.question.is_some() && !self.question_locked_on(slide));
        open_question
            || self.st.player_paused
            || self.st.lightbox.is_some()
            || self.dialog_layer_open()
            || self.base_clicks_prevented()
            || self.feedback_layer_open()
            || self.zoomed_object().is_some()
            || self.video_window_object().is_some()
    }

    /// Go on to the next slide when this one goes on by itself, its timeline has
    /// ended and nothing holds it. Returns whether the player moved.
    pub(super) fn auto_advance(
        &mut self,
        out: &mut Vec<Effect>,
        trace: Option<&mut TraceSink<'_>>,
    ) -> bool {
        if !self.st.started
            || self.st.exited
            || self.st.reviewing_from.is_some()
            || self.st.lightbox.is_some()
            || !self.goes_on_by_itself()
        {
            return false;
        }
        let ended = self.st.base.ended;
        let entry = self.st.slide_entry_seq;
        if self.auto_advance_entry != Some(entry) {
            self.note_auto_advance_entry();
        }
        if !ended {
            self.auto_advance_waits = false;
            return false;
        }
        if self.auto_advance_waits
            || self.st.slide.saturating_add(1) >= self.slides.len()
            || self.slide_is_held()
            || !self.can_next()
        {
            return false;
        }
        let mut q = Queue::new();
        self.jump(&SlideTarget::Next, &mut q, out);
        self.process(&mut q, out, trace);
        self.note_auto_advance_entry();
        true
    }

    /// Look at the slide as the learner finds it. One that has ended already, because
    /// they came back to it, waits for them, unless there is no Next to press.
    fn note_auto_advance_entry(&mut self) {
        self.auto_advance_entry = Some(self.st.slide_entry_seq);
        self.auto_advance_waits = self.st.base.ended && self.effective_player().nav_available();
    }

    /// A Next or Previous input, by the button or a swipe. Returns whether the
    /// player jumped; the events of the new slide are left in `q`.
    ///
    /// A swipe is the same input as the button it stands in for, plus its own
    /// on/off switch: every other gate is the button's.
    pub(super) fn nav_input(
        &mut self,
        input: &Input,
        q: &mut Queue,
        out: &mut Vec<Effect>,
        mut trace: Option<&mut TraceSink<'_>>,
        budget: &mut usize,
    ) -> bool {
        let forward = matches!(input, Input::Next | Input::SwipeNext);
        if let Some((reason, text)) = self.nav_refusal(input, forward) {
            if let Some(reason) = reason {
                self.trace_block(&mut trace, None, reason);
            }
            warn(out, text);
            return false;
        }
        if self.st.reviewing_from.is_some() {
            self.review_nav(forward, q, out);
            self.process(q, out, trace);
            return false;
        }
        let (button, target) = if forward {
            (PlayerButton::Next, SlideTarget::Next)
        } else {
            (PlayerButton::Previous, SlideTarget::Previous)
        };
        if !self.press_player_button(button, q, out, trace, budget) {
            return false;
        }
        self.jump(&target, q, out);
        true
    }

    /// Why a Next or Previous input does nothing now, with the warning it gives.
    fn nav_refusal(
        &self,
        input: &Input,
        forward: bool,
    ) -> Option<(Option<BlockReason>, &'static str)> {
        if self.dialog_layer_open() {
            return Some((
                None,
                "player navigation is disabled while a dialog layer is open",
            ));
        }
        if self.st.lightbox.is_some() {
            return Some((
                Some(BlockReason::LightboxBlocksNav),
                "player navigation is disabled while a lightbox is open",
            ));
        }
        let settings = self.effective_player();
        let swipe_off = match input {
            Input::SwipeNext => !settings.swipe_next,
            Input::SwipePrevious => !settings.swipe_prev,
            _ => false,
        };
        if swipe_off {
            return Some((
                Some(BlockReason::SwipeDisabled),
                "swipe navigation is turned off on this slide",
            ));
        }
        if self.st.reviewing_from.is_some() {
            return None;
        }
        if !settings.nav_available() {
            return Some((
                Some(BlockReason::NavDisabled),
                "player navigation is turned off on this slide",
            ));
        }
        if forward && !self.can_next() {
            return Some((
                Some(BlockReason::NextLocked),
                "Next is locked until this slide is complete",
            ));
        }
        (!forward && !self.can_previous()).then_some((
            Some(BlockReason::PreviousLocked),
            "Previous is locked on this slide",
        ))
    }
}
