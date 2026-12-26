//! A press of one of the author's own player buttons. See `docs/spec/triggers.md`, "Your
//! own player buttons".

use coursecraft_course::{CustomButton, Event, MAX_CUSTOM_BUTTON_STEPS, MAX_CUSTOM_BUTTONS};

use super::{Queue, warn};
use crate::{Effect, Player};

impl<'c> Player<'c> {
    /// The author's own player buttons the current slide offers: none where the player bar
    /// is off.
    #[must_use]
    pub fn custom_buttons(&self) -> &'c [CustomButton] {
        let course = self.course;
        if !self.st.started || self.st.exited || !self.effective_player().show_bar {
            return &[];
        }
        let buttons = course.player.buttons.as_slice();
        buttons.get(..MAX_CUSTOM_BUTTONS).unwrap_or(buttons)
    }

    /// Whether a press of an own button does something now: nothing modal covers the bar.
    #[must_use]
    pub fn custom_buttons_enabled(&self) -> bool {
        !self.dialog_layer_open()
            && !self.lightbox_open()
            && self.zoomed_object().is_none()
            && self.video_window_object().is_none()
    }

    /// Run the steps of the button `id`, in order, each if its condition holds when its
    /// turn comes. What is left is dropped when a step leaves the slide or the course.
    pub(super) fn press_custom_button(&mut self, id: &str, q: &mut Queue, out: &mut Vec<Effect>) {
        let mut buttons = self.custom_buttons().iter();
        let Some(button) = buttons.find(|button| button.id == id) else {
            warn(out, format!("player button {id:?} is not on this slide"));
            return;
        };
        if !self.custom_buttons_enabled() {
            warn(out, "the player buttons cannot be used now");
            return;
        }
        let epoch = self.st.epoch;
        for step in button.steps.iter().take(MAX_CUSTOM_BUTTON_STEPS) {
            if self.st.epoch != epoch || self.st.exited || self.lightbox_open() {
                return;
            }
            if !step.fits() {
                warn(
                    out,
                    "a player button cannot use what belongs to one slide; step ignored",
                );
                continue;
            }
            if step.condition.as_ref().is_some_and(|c| !self.eval(c, 0)) {
                continue;
            }
            if self.actions_left == 0 {
                return;
            }
            self.actions_left = self.actions_left.saturating_sub(1);
            // No trigger event stands behind the press; a step reads nothing of it.
            self.act(&step.action, &Event::SlideLeft, None, q, out);
        }
    }
}
