//! Properties › Slide › Player on this slide: how the learner moves on from the slide.
//! Going on by itself, the conditions that lock Next and Previous, and whether the slide
//! numbers and an answer review include it.

use coursecraft_course::{Condition, Course, Slide};
use egui::Ui;
use serde_json::{Value as Json, json};

use super::inspector_row;
use crate::triggers::{ConditionKind, ConditionNode, render_condition_editor};

/// The lock condition being edited. It is kept between frames so a half-typed value or
/// a condition that is not complete yet is not lost.
#[derive(Debug, Clone)]
struct LockDraft {
    /// The slide's condition the draft started from.
    stored: Condition,
    node: ConditionNode,
    /// What was last sent to the course, so a refused one is not sent again.
    sent: Option<Condition>,
}

impl LockDraft {
    fn new(stored: &Condition) -> Self {
        Self {
            stored: stored.clone(),
            node: ConditionNode::from_condition(stored),
            sent: None,
        }
    }

    /// The condition to store, when the draft is complete and holds a new one.
    fn take_change(&mut self) -> Option<Condition> {
        let condition = self.node.to_condition().ok()?;
        if condition == self.stored || self.sent.as_ref() == Some(&condition) {
            return None;
        }
        self.sent = Some(condition.clone());
        Some(condition)
    }
}

fn set(slide: &Slide, key: &str, value: &Json) -> (&'static str, Json) {
    (
        "slide.set_player_overrides",
        json!({ "slide": slide.id, key: value }),
    )
}

/// The rows for the slide's navigation rules.
pub(super) fn show_slide_navigation_rules(
    slide: &Slide,
    course: &Course,
    ui: &mut Ui,
    actions: &mut Vec<(&'static str, Json)>,
) {
    let rules = slide.player.clone().unwrap_or_default();
    let mut switch = |ui: &mut Ui, key: &str, on: bool, inverted: bool, label: &str, help: &str| {
        inspector_row(ui, "", |ui| {
            let mut shown = on != inverted;
            if crate::widgets::wrapping_checkbox(ui, &mut shown, label)
                .on_hover_text(help)
                .changed()
            {
                actions.push(set(slide, key, &json!(shown != inverted)));
            }
        });
    };
    switch(
        ui,
        "auto_advance",
        rules.auto_advance,
        false,
        tl!("Go on when the timeline ends"),
        tl!("Opens the next slide by itself. An open question or dialog is waited for."),
    );
    switch(
        ui,
        "uncounted",
        rules.uncounted,
        true,
        tl!("Count in slide numbers"),
        tl!("Off: the slide has no number and is left out of totals and progress."),
    );
    if slide.question.is_some() || slide.draw.is_some() {
        switch(
            ui,
            "skip_in_review",
            rules.skip_in_review,
            true,
            tl!("Show in answer review"),
            tl!("Off: the learner does not see this question when reviewing the quiz."),
        );
    }
    // The player reads the locks of the slide on screen, and a draw slide never is.
    if slide.draw.is_some() {
        return;
    }
    for (key, stored, label, help) in [
        (
            "next_when",
            rules.next_when.as_ref(),
            tl!("Lock Next until a condition is true"),
            tl!("Next and a swipe forward work only while the condition is true."),
        ),
        (
            "previous_when",
            rules.previous_when.as_ref(),
            tl!("Lock Previous until a condition is true"),
            tl!("Previous and a swipe back work only while the condition is true."),
        ),
    ] {
        lock_rows(ui, slide, course, (key, stored), (label, help), actions);
    }
}

/// A lock's check box and, while it is on, the editor of its condition.
fn lock_rows(
    ui: &mut Ui,
    slide: &Slide,
    course: &Course,
    (key, stored): (&str, Option<&Condition>),
    (label, help): (&str, &str),
    actions: &mut Vec<(&'static str, Json)>,
) {
    let mut locked = stored.is_some();
    let changed = inspector_row(ui, "", |ui| {
        crate::widgets::wrapping_checkbox(ui, &mut locked, label)
            .on_hover_text(help)
            .changed()
    });
    if changed {
        let condition = locked.then(|| new_condition(course)).flatten();
        actions.push(set(slide, key, &json!(condition)));
        return;
    }
    let id = egui::Id::unique(("slide_lock_condition", slide.id.as_str(), key));
    let Some(stored) = stored else {
        ui.data_mut(|data| data.remove::<LockDraft>(id));
        return;
    };
    let mut draft = ui
        .data(|data| data.get_temp::<LockDraft>(id))
        .filter(|draft| draft.stored == *stored)
        .unwrap_or_else(|| LockDraft::new(stored));
    ui.push_id(id, |ui| {
        ui.indent("lock_condition", |ui| {
            render_condition_editor(&mut draft.node, ui, slide, course, 1);
        });
    });
    // A value being typed or dragged is stored once, when that is over.
    let busy = ui.ctx().egui_wants_keyboard_input() || ui.ctx().dragged_id().is_some();
    if !busy && let Some(condition) = draft.take_change() {
        actions.push(set(slide, key, &json!(condition)));
    }
    ui.data_mut(|data| data.insert_temp(id, draft));
}

/// The condition a new lock starts with: a comparison of the first variable.
fn new_condition(course: &Course) -> Option<Condition> {
    ConditionNode::All(Vec::new())
        .convert_to(ConditionKind::Compare, course)
        .to_condition()
        .ok()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn a_changed_condition_is_sent_once_and_an_unfinished_one_never() {
        let course = crate::m57_trigger_editor_tests::course();
        let stored = new_condition(&course).expect("a comparison");
        let mut draft = LockDraft::new(&stored);
        assert_eq!(draft.take_change(), None, "nothing changed");

        draft.node = ConditionNode::ObjectVisited {
            object: "go".to_owned(),
            is: true,
        };
        let visited = Condition::ObjectVisited {
            object: "go".to_owned(),
            is: true,
        };
        assert_eq!(draft.take_change(), Some(visited));
        assert_eq!(
            draft.take_change(),
            None,
            "a refused condition is not repeated"
        );

        draft.node = ConditionNode::ObjectVisited {
            object: String::new(),
            is: true,
        };
        assert_eq!(draft.take_change(), None, "no object chosen yet");
    }
}
