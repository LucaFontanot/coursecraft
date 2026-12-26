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
