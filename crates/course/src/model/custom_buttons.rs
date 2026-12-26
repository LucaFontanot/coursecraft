//! The author's own buttons of the player: a label and the steps a press runs, on every
//! slide. See `docs/spec/triggers.md`, "Your own player buttons".

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::triggers::{Action, Condition, SlideTarget};
use super::types::Course;

/// Most buttons an author adds to the player.
pub const MAX_CUSTOM_BUTTONS: usize = 8;
/// Most steps of one button.
pub const MAX_CUSTOM_BUTTON_STEPS: usize = 20;
/// Longest label of a button, in bytes.
pub const MAX_CUSTOM_BUTTON_LABEL_BYTES: usize = 200;

/// Where the player shows a [`CustomButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CustomButtonPlace {
    /// On the player bar.
    #[default]
    Bar,
    /// With the tabs of the menu panel; on the bar where the slide has no panel or the
    /// tabs are on the bar.
    Tab,
}

impl CustomButtonPlace {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One step of a [`CustomButton`]: "do `action`, if `condition` holds".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomButtonStep {
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<Condition>,
}

/// A button the author adds to the player.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomButton {
    pub id: String,
    /// The text on the button, which is also its name for screen readers.
    pub label: String,
    #[serde(default, skip_serializing_if = "CustomButtonPlace::is_default")]
    pub place: CustomButtonPlace,
    /// What a press does, in order.
    #[serde(default)]
    pub steps: Vec<CustomButtonStep>,
}

impl Action {
    /// Whether a player button of the author's own can run this: it needs nothing of one
    /// slide, so no object, layer, timeline or question.
    #[must_use]
    pub fn fits_custom_button(&self) -> bool {
        matches!(
            self,
            Self::JumpToSlide { .. }
                | Self::LightboxSlide { .. }
                | Self::SetVariable { .. }
                | Self::StopAllMedia
                | Self::PrintSlide
                | Self::CompleteCourse { .. }
                | Self::ExitCourse
                | Self::RestartCourse { .. }
                | Self::OpenUrl { .. }
                | Self::RunJavaScript { .. }
        )
    }
}

impl CustomButtonStep {
    /// Whether the step can run on any slide.
    #[must_use]
    pub fn fits(&self) -> bool {
        self.action.fits_custom_button()
            && self
                .condition
                .as_ref()
                .is_none_or(|condition| condition.objects().is_empty())
    }

    /// The slide it jumps to or shows in a lightbox, by id.
    #[must_use]
    pub fn slide(&self) -> Option<&str> {
        match &self.action {
            Action::JumpToSlide {
                target: SlideTarget::Id(slide),
            }
            | Action::LightboxSlide { slide } => Some(slide),
            _ => None,
        }
    }

    /// The scene it jumps to, by id.
    #[must_use]
    pub fn scene(&self) -> Option<&str> {
        match &self.action {
            Action::JumpToSlide {
                target: SlideTarget::Scene(scene),
            } => Some(scene),
            _ => None,
        }
    }

    /// Every variable the step sets or reads.
    #[must_use]
    pub fn variables(&self) -> Vec<&str> {
        let mut names = Vec::new();
        if let Action::SetVariable {
            variable, value, ..
        } = &self.action
        {
            names.push(variable.as_str());
            names.extend(value.iter().flat_map(super::ValueSource::variables));
        }
        names.extend(self.condition.iter().flat_map(Condition::variables));
        names
    }
}

impl CustomButton {
    /// Whether a press can take the learner to another slide or out of the course.
    #[must_use]
    pub fn leads_on(&self, from: &str) -> bool {
        self.steps.iter().any(|step| match &step.action {
            Action::JumpToSlide { target } => match target {
                SlideTarget::Next | SlideTarget::Scene(_) => true,
                SlideTarget::Id(slide) => slide != from,
                SlideTarget::Previous | SlideTarget::LastVisited => false,
            },
            Action::ExitCourse | Action::RestartCourse { .. } => true,
            _ => false,
        })
    }
}

impl Course {
    /// Forget slides, scenes and variables that are gone: the steps that name them go from
    /// the player's own buttons, and a button left without steps goes too. Returns how many
    /// steps went.
    pub fn drop_custom_button_steps(&mut self, gone: impl Fn(&CustomButtonStep) -> bool) -> usize {
        let mut removed = 0_usize;
        self.player.buttons.retain_mut(|button| {
            let before = button.steps.len();
            button.steps.retain(|step| !gone(step));
            removed = removed.saturating_add(before.saturating_sub(button.steps.len()));
            before == button.steps.len() || !button.steps.is_empty()
        });
        removed
    }

    /// Whether the course has everything the step names. Buttons that come from another
    /// course may name slides, scenes and variables this one lacks.
    #[must_use]
    pub fn has_what_step_names(&self, step: &CustomButtonStep) -> bool {
        let scenes: HashSet<&str> = self.scenes.iter().map(|scene| scene.id.as_str()).collect();
        step.slide().is_none_or(|id| self.play_slide(id).is_some())
            && step.scene().is_none_or(|id| scenes.contains(id))
            && step.variables().into_iter().all(|name| {
                crate::builtin_variable_kind(name).is_some() || self.variable(name).is_some()
            })
    }
}
