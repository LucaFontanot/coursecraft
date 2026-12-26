//! What the `object_visited` condition asks: has the learner used an object? See
//! "Conditions" in `docs/spec/triggers.md`.

use coursecraft_course::{RevisitMode, Slide, objects_asked_visited};

use super::ClickCheck;
use crate::{Effect, Input, Player};

/// An object an input is about to use, and its slide.
pub(super) struct UsedObject<'c> {
    slide: &'c Slide,
    object: String,
    entry: u64,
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

    /// The object a click, a new input value or a marker toggle reaches, if a condition on
    /// the slide asks about it. Read before the input runs: it may lead to another slide.
    pub(super) fn object_used_by(&self, input: &Input) -> Option<UsedObject<'c>> {
        let object = match input {
            Input::Click { object }
            | Input::MarkerToggled { object }
            | Input::SetInputValue { object, .. } => object,
            _ => return None,
        };
        let slide = self.slide()?;
        if !asked(slide, object)
            || self.quiz_question_covered()
            || self.zoomed_object().is_some()
            || self.video_window_object().is_some()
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
        })
    }

    /// Remember the object once the input's own triggers have run, so a click trigger still
    /// sees it as not visited on the first click. A restart forgets it, and so does an input
    /// that enters a slide which resets on every visit.
    pub(super) fn note_object_used(
        &mut self,
        used: Option<UsedObject<'c>>,
        out_start: usize,
        out: &mut Vec<Effect>,
    ) {
        if let Some(used) = used
            && !out
                .iter()
                .skip(out_start)
                .any(|effect| matches!(effect, Effect::Restarted))
            && !(used.slide.revisit == RevisitMode::Reset && used.entry != self.st.slide_entry_seq)
        {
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

/// Whether a condition on `slide` asks about `object` or its interactive group.
fn asked(slide: &Slide, object: &str) -> bool {
    let wanted = objects_asked_visited(slide);
    wanted.contains(object)
        || slide
            .interactive_group_of_object(object)
            .is_some_and(|(group, _)| wanted.contains(group.id.as_str()))
}
