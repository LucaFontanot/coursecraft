//! What the `object_visited` condition asks: has the learner used an object? See
//! "Conditions" in `docs/spec/triggers.md`.

use coursecraft_course::{ObjectKind, QuestionKind, RevisitMode, Slide, objects_asked_visited};

use super::ClickCheck;
use super::questions;
use crate::{Effect, Input, Player};

/// What action must succeed for an input to count as visiting the object.
enum UsedKind {
    Click,
    Marker,
    Input { variable: String },
}

/// An object an input is about to use, and its slide.
pub(super) struct UsedObject<'c> {
    slide: &'c Slide,
    object: String,
    entry: u64,
    kind: UsedKind,
}

impl<'c> Player<'c> {
    /// Whether the learner has used `object` (an object or an interactive group) on the
    /// current slide.
    #[must_use]
    pub fn object_visited(&self, object: &str) -> bool {
        self.slide()
            .and_then(|slide| self.st.visited_objects.get(&slide.id))
            .is_some_and(|visited| visited.contains(object))
    }

    pub(super) fn visited_words(&self, object: &str) -> String {
        if self.object_visited(object) {
            format!("{object} has been visited")
        } else {
            format!("{object} has not been visited")
        }
    }

    /// Whether `object` belongs to a locked question (answered, out of attempts/time, or
    /// under review), so a click on it does not count as visiting it.
    fn object_locked_on(&self, slide: &Slide, object: &str) -> bool {
        let Some(q) = &slide.question else {
            return false;
        };
        if !self.question_locked_on_slide(slide) {
            return false;
        }
        let unit = slide
            .interactive_group_of_object(object)
            .map_or(object, |(group, _)| group.id.as_str());
        (q.kind == QuestionKind::FillIn && q.input_object.as_deref() == Some(object))
            || q.choice_of_object(object).is_some()
            || (q.kind == QuestionKind::DragDrop
                && q.drag_items.iter().any(|drag| drag.item == object))
            || (q.kind == QuestionKind::Hotspot && q.hotspot_image.as_deref() == Some(object))
            || (q.kind == QuestionKind::Freeform
                && self.freeform_locked(unit)
                && questions::freeform_units(slide, q)
                    .iter()
                    .any(|id| id == unit))
    }

    /// The object a click, a new input value or a marker toggle reaches, if a condition on
    /// the slide asks about it. Read before the input runs: it may lead to another slide.
    pub(super) fn object_used_by(&self, input: &Input) -> Option<UsedObject<'c>> {
        let slide = self.slide()?;
        if self.st.reviewing_from.is_some()
            || self.restart_asked()
            || self.quiz_question_covered()
            || self.zoomed_object().is_some()
            || self.video_window_object().is_some()
        {
            return None;
        }
        let (object, kind) = match input {
            Input::Click { object } => {
                if self.object_locked_on(slide, object) {
                    return None;
                }
                (object, UsedKind::Click)
            }
            Input::MarkerToggled { object } => {
                let (obj, _) = slide.object(object)?;
                if !matches!(obj.kind, ObjectKind::Marker { .. }) {
                    return None;
                }
                (object, UsedKind::Marker)
            }
            Input::SetInputValue { object, .. } => {
                let variable = input_variable(slide, object)?;
                (object, UsedKind::Input { variable })
            }
            _ => return None,
        };
        if !asked(slide, object)
            || !matches!(
                self.click_check(object),
                ClickCheck::Reaches { .. } | ClickCheck::ReachesGroup { .. }
            )
        {
            return None;
        }
        Some(UsedObject {
            slide,
            object: object.clone(),
            entry: self.st.slide_entry_seq,
            kind,
        })
    }

    /// Remember the object once the input's own triggers have run, so a click trigger still
    /// sees it as not visited on the first click. A restart forgets it, and so does an input
    /// that enters a slide which resets on every visit. Rejected or no-op inputs count nothing.
    pub(super) fn note_object_used(
        &mut self,
        used: Option<UsedObject<'c>>,
        out_start: usize,
        out: &mut Vec<Effect>,
    ) {
        let Some(used) = used else { return };
        let effects = out.get(out_start..).unwrap_or_default();
        if effects
            .iter()
            .any(|effect| matches!(effect, Effect::Restarted))
            || (used.slide.revisit == RevisitMode::Reset && used.entry != self.st.slide_entry_seq)
        {
            return;
        }
        let succeeded = match &used.kind {
            UsedKind::Click => self.click_reached,
            UsedKind::Marker => effects.iter().any(|effect| {
                matches!(
                    effect,
                    Effect::MarkerOpened { object } | Effect::MarkerClosed { object }
                        if object == &used.object
                )
            }),
            UsedKind::Input { variable } => effects.iter().any(|effect| {
                matches!(
                    effect,
                    Effect::VariableChanged { variable: changed, .. } if changed == variable
                )
            }),
        };
        if succeeded {
            self.note_visited(used.slide, &used.object, out);
        }
    }

    /// Remember `object`, and the interactive group it is in, as visited when a condition on
    /// `slide` asks about it, and say so once. An answer review remembers nothing.
    pub(super) fn note_visited(&mut self, slide: &'c Slide, object: &str, out: &mut Vec<Effect>) {
        if self.st.reviewing_from.is_some() {
            return;
        }
        let wanted = objects_asked_visited(slide);
        let group = slide
            .interactive_group_of_object(object)
            .map(|(group, _)| group.id.as_str());
        for id in [Some(object), group].into_iter().flatten() {
            if wanted.contains(id)
                && self
                    .st
                    .visited_objects
                    .entry(slide.id.clone())
                    .or_default()
                    .insert(id.to_owned())
            {
                out.push(Effect::ObjectVisited {
                    object: id.to_owned(),
                });
            }
        }
    }
}

/// The variable an input object writes to, if `object` is an input on `slide`.
fn input_variable(slide: &Slide, object: &str) -> Option<String> {
    let (obj, _) = slide.object(object)?;
    match &obj.kind {
        ObjectKind::TextEntry { variable, .. }
        | ObjectKind::Checkbox { variable, .. }
        | ObjectKind::RadioGroup { variable, .. }
        | ObjectKind::Slider { variable, .. }
        | ObjectKind::Dial { variable, .. } => Some(variable.clone()),
        _ => None,
    }
}

/// Whether a condition on `slide` asks about `object` or its interactive group.
fn asked(slide: &Slide, object: &str) -> bool {
    let wanted = objects_asked_visited(slide);
    wanted.contains(object)
        || slide
            .interactive_group_of_object(object)
            .is_some_and(|(group, _)| wanted.contains(group.id.as_str()))
}
