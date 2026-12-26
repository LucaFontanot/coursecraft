//! A press of one of the author's own player buttons. See `docs/spec/triggers.md`, "Your
//! own player buttons".

use coursecraft_course::{
    CustomButton, CustomButtonStep, Event, MAX_CUSTOM_BUTTON_STEPS, MAX_CUSTOM_BUTTONS,
};

use super::{Queue, TraceSink, warn};
use crate::{Effect, Player, SkipReason, TriggerStatus, TriggerTrace};

/// What became of a step when its turn came.
enum Turn {
    Ran {
        effects: usize,
    },
    ConditionFalse,
    /// It names what belongs to one slide.
    Unfit,
    /// One input may do no more.
    Spent,
}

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
    pub(super) fn press_custom_button(
        &mut self,
        id: &str,
        q: &mut Queue,
        out: &mut Vec<Effect>,
        trace: Option<&mut TraceSink<'_>>,
    ) {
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
        let slide_id = self.current_slide_id().to_owned();
        let mut traces = trace.is_some().then(Vec::new);
        let mut last_run = 0;
        for (index, step) in button
            .steps
            .iter()
            .take(MAX_CUSTOM_BUTTON_STEPS)
            .enumerate()
        {
            let status = if self.st.epoch != epoch || self.st.exited || self.lightbox_open() {
                if traces.is_none() {
                    return;
                }
                Some(TriggerStatus::Skipped(SkipReason::NeverReached {
                    stopped_by_trigger_index: last_run,
                    stopped_by_layer: None,
                }))
            } else {
                let turn = self.take_step(step, q, out);
                match turn {
                    Turn::Spent => break,
                    Turn::Ran { .. } => last_run = index,
                    Turn::ConditionFalse | Turn::Unfit => {}
                }
                traces.as_ref().and_then(|_| self.step_status(step, &turn))
            };
            if let (Some(traces), Some(status)) = (traces.as_mut(), status) {
                traces.push(TriggerTrace {
                    slide_id: slide_id.clone(),
                    layer_id: None,
                    trigger_index: index,
                    status,
                });
            }
        }
        if let (Some(sink), Some(traces)) = (trace, traces) {
            sink.push_steps(&slide_id, &button.label, traces);
        }
    }

    fn take_step(&mut self, step: &CustomButtonStep, q: &mut Queue, out: &mut Vec<Effect>) -> Turn {
        if !step.fits() {
            warn(
                out,
                "a player button cannot use what belongs to one slide; step ignored",
            );
            return Turn::Unfit;
        }
        if step.condition.as_ref().is_some_and(|c| !self.eval(c, 0)) {
            return Turn::ConditionFalse;
        }
        if self.actions_left == 0 {
            return Turn::Spent;
        }
        self.actions_left = self.actions_left.saturating_sub(1);
        let before = out.len();
        // No trigger event stands behind the press; a step reads nothing of it.
        self.act(&step.action, &Event::SlideLeft, None, q, out);
        Turn::Ran {
            effects: out.len().saturating_sub(before),
        }
    }

    /// `turn` as the trace tells it. A step that does not fit has its warning instead.
    fn step_status(&self, step: &CustomButtonStep, turn: &Turn) -> Option<TriggerStatus> {
        match turn {
            Turn::Ran { effects } => Some(TriggerStatus::Ran {
                action: step.action.clone(),
                effects_emitted: *effects,
            }),
            Turn::ConditionFalse => {
                let condition = step.condition.as_ref()?;
                let detail = self.explain_false_condition(condition, 0);
                Some(TriggerStatus::Skipped(SkipReason::ConditionFalse {
                    detail,
                }))
            }
            Turn::Unfit | Turn::Spent => None,
        }
    }
}
