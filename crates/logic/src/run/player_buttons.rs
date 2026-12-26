//! The buttons of the player's own bar that triggers can answer.

use coursecraft_course::{Event, PlayerButton};

use super::{Queue, TraceSink, matches, warn};
use crate::{Effect, Player};

impl Player<'_> {
    /// Whether an enabled trigger on the slide or an open layer waits for
    /// `button`. Never during an answer review, where no trigger runs.
    #[must_use]
    pub fn player_button_listens(&self, button: PlayerButton) -> bool {
        if !self.st.started || self.st.exited || self.is_reviewing() {
            return false;
        }
        let pressed = pressed(button);
        self.slide().is_some_and(|slide| {
            let open_layers = slide
                .layers
                .iter()
                .filter(|layer| self.st.visible_layers.contains(&layer.id))
                .flat_map(|layer| layer.triggers.iter());
            slide
                .triggers
                .iter()
                .chain(open_layers)
                .any(|t| !t.disabled && matches(&t.when, &pressed))
        })
    }

    /// How often the runtime asked the host to open the slide menu, after the
    /// triggers of a Menu press. Kept by the player object, never saved.
    #[must_use]
    pub fn menu_requests(&self) -> u64 {
        self.menu_requests
    }

    /// Run the triggers that answer `button`. Returns whether the button still
    /// does its own job: no `replace` trigger ran and the learner is still on
    /// the slide.
    pub(super) fn press_player_button(
        &mut self,
        button: PlayerButton,
        q: &mut Queue,
        out: &mut Vec<Effect>,
        trace: Option<&mut TraceSink<'_>>,
        budget: &mut usize,
    ) -> bool {
        if !self.player_button_listens(button) {
            return true;
        }
        let epoch = self.st.epoch;
        self.player_button_replaced = false;
        self.push(q, pressed(button));
        self.process_with_budget(q, out, trace, budget);
        !self.player_button_replaced && self.st.epoch == epoch && !self.st.exited
    }

    /// The Submit button: its triggers, then the grade and the `submit` event. A
    /// press grades once: when one of its triggers graded the question or asked for
    /// an answer, neither the button nor a `submit` trigger grades it again.
    pub(super) fn submit_button(
        &mut self,
        q: &mut Queue,
        out: &mut Vec<Effect>,
        mut trace: Option<&mut TraceSink<'_>>,
        budget: &mut usize,
    ) {
        let start = out.len();
        let epoch = self.st.epoch;
        let attempts = self.attempts_here();
        self.graded_press = Some((epoch, attempts));
        if self.can_submit()
            && !self.press_player_button(PlayerButton::Submit, q, out, trace.as_deref_mut(), budget)
        {
            self.graded_press = None;
            return;
        }
        let asked = |out: &[Effect], from: usize| {
            out.iter()
                .skip(from)
                .any(|effect| matches!(effect, Effect::AnswerRequired))
        };
        let graded = self.press_has_graded();
        if !graded {
            self.graded_press = None;
        }
        if !graded && asked(out, start) {
            return; // no answer yet: not a submit
        }
        let from = out.len();
        let delegated = self.submit_input(q, out);
        self.process_with_budget(q, out, trace.as_deref_mut(), budget);
        // The bar left grading to a `submit` trigger, but every such
        // trigger was skipped by its condition: no trigger graded the
        // question, so the bar grades it itself now that the triggers
        // have run. A trigger that graded (attempts moved), asked for
        // an answer, or left the slide leaves nothing to do.
        let still_open = self.st.epoch == epoch
            && !self.st.exited
            && self
                .slide()
                .is_some_and(|slide| !self.question_locked_on_slide(slide))
            && self.attempts_here() == attempts;
        if delegated && still_open && !asked(out, from) {
            self.grade(q, out);
            self.process_with_budget(q, out, trace, budget);
        }
        self.graded_press = None;
    }

    /// Whether the Submit press being handled has already graded the question.
    pub(super) fn press_has_graded(&self) -> bool {
        self.graded_press.is_some_and(|(epoch, attempts)| {
            self.st.epoch == epoch && self.attempts_here() != attempts
        })
    }

    /// How often the question on screen was graded.
    fn attempts_here(&self) -> u32 {
        self.st
            .answers
            .get(self.current_slide_id())
            .map_or(0, |answer| answer.attempts)
    }

    /// Note that a trigger about to act takes the place of the button's own job.
    pub(super) fn note_player_button(&mut self, when: &Event) {
        if let Event::PlayerButtonPressed { replace: true, .. } = when {
            self.player_button_replaced = true;
        }
    }

    /// The Menu button: its triggers, then the menu itself.
    pub(super) fn menu_button(
        &mut self,
        q: &mut Queue,
        out: &mut Vec<Effect>,
        mut trace: Option<&mut TraceSink<'_>>,
        budget: &mut usize,
    ) {
        if self.dialog_layer_open() {
            warn(
                out,
                "the slide menu is disabled while a dialog layer is open",
            );
            return;
        }
        if !self.effective_player().menu_available() {
            self.trace_block(&mut trace, None, crate::BlockReason::MenuDisabled);
            warn(out, "the slide menu is turned off on this slide");
            return;
        }
        if self.press_player_button(PlayerButton::Menu, q, out, trace, budget) {
            self.menu_requests = self.menu_requests.saturating_add(1);
        }
    }
}

const fn pressed(button: PlayerButton) -> Event {
    Event::PlayerButtonPressed {
        button,
        replace: false,
    }
}
