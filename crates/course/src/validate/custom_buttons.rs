//! The author's own buttons of the player.

use std::collections::BTreeSet;

use super::triggers::{check_action, check_condition};
use super::{Ctx, valid_name};
use crate::{
    Action, Course, CustomButton, CustomButtonStep, MAX_CUSTOM_BUTTON_LABEL_BYTES,
    MAX_CUSTOM_BUTTON_STEPS, MAX_CUSTOM_BUTTONS, MAX_JAVASCRIPT_BYTES, Slide,
    timer_id_for_remaining_variable,
};

/// Ids, labels and steps of the buttons, and whether any slide shows them.
pub(super) fn check_custom_buttons(course: &Course, cx: &mut Ctx<'_>) {
    let buttons = &course.player.buttons;
    if buttons.is_empty() {
        return;
    }
    let mut ids = BTreeSet::new();
    cx.with_field("player", |cx| {
        if buttons.len() > MAX_CUSTOM_BUTTONS {
            cx.err_at(
                "buttons",
                format!("the player may have at most {MAX_CUSTOM_BUTTONS} buttons of your own"),
            );
            return;
        }
        for (i, button) in buttons.iter().enumerate() {
            cx.with_field_index("buttons", i, |cx| {
                if !valid_name(&button.id) || !ids.insert(button.id.as_str()) {
                    cx.err(format!(
                        "player button id {:?} is invalid or duplicated",
                        button.id
                    ));
                }
                check_button(course, cx, button);
            });
            if cx.should_stop() {
                return;
            }
        }
        let scripts = buttons.iter().flat_map(|button| &button.steps);
        let script_bytes = scripts
            .map(|step| match &step.action {
                Action::RunJavaScript { code } => code.len(),
                _ => 0,
            })
            .fold(0, usize::saturating_add);
        if script_bytes > MAX_JAVASCRIPT_BYTES {
            cx.err_at(
                "buttons",
                format!(
                    "the scripts of your player buttons may have at most {MAX_JAVASCRIPT_BYTES} bytes together"
                ),
            );
        }
        if !course
            .slides()
            .any(|slide| course.player_for(slide).show_bar)
        {
            cx.warn_at(
                "buttons",
                "the player bar is off on every slide, so the learner never sees your player buttons",
            );
        }
    });
}

impl Course {
    /// Why a step of an own player button cannot be used in this course: it names what the
    /// course lacks, or compares or sets a variable of another type. `None` when it can, and
    /// in a course without slides.
    #[must_use]
    pub fn custom_button_step_error(&self, step: &CustomButtonStep) -> Option<String> {
        let slide = self.slides().next()?;
        let mut cx = Ctx::new("", true, true);
        check_step(self, &mut cx, slide, step);
        cx.issues.into_iter().next().map(|issue| issue.message)
    }
}

fn check_button(course: &Course, cx: &mut Ctx<'_>, button: &CustomButton) {
    if button.label.trim().is_empty() {
        cx.err_at("label", "a player button needs a label");
    } else if button.label.len() > MAX_CUSTOM_BUTTON_LABEL_BYTES {
        cx.err_at(
            "label",
            format!(
                "the label of a player button may have at most {MAX_CUSTOM_BUTTON_LABEL_BYTES} bytes"
            ),
        );
    }
    if button.steps.len() > MAX_CUSTOM_BUTTON_STEPS {
        cx.err_at(
            "steps",
            format!("a player button may have at most {MAX_CUSTOM_BUTTON_STEPS} steps"),
        );
        return;
    }
    if button.steps.is_empty() {
        cx.warn_at("steps", "this player button does nothing: add a step");
    }
    let Some(slide) = course.slides().next() else {
        return;
    };
    for (i, step) in button.steps.iter().enumerate() {
        cx.with_field_index("steps", i, |cx| check_step(course, cx, slide, step));
        if cx.should_stop() {
            return;
        }
    }
}

/// `slide` stands for any slide: a step may name nothing that belongs to one.
fn check_step(course: &Course, cx: &mut Ctx<'_>, slide: &Slide, step: &CustomButtonStep) {
    if !step.fits() {
        cx.err(
            "a player button works on every slide, so it cannot use objects, layers, timelines or questions of one slide",
        );
        return;
    }
    if step
        .variables()
        .into_iter()
        .any(|name| timer_id_for_remaining_variable(name).is_some())
    {
        cx.err("a player button cannot use the time left on a timer, which belongs to one slide");
        return;
    }
    match &step.action {
        // Any slide may open it, also the one that stands for them here.
        Action::LightboxSlide { slide: target } => {
            if course.play_slide(target).is_none() {
                cx.err_at("action", format!("slide {target:?} does not exist"));
            }
        }
        action => cx.with_field("action", |cx| check_action(course, cx, slide, None, action)),
    }
    if let Some(condition) = &step.condition {
        cx.with_field("condition", |cx| {
            check_condition(course, cx, slide, condition, 1);
        });
    }
}
