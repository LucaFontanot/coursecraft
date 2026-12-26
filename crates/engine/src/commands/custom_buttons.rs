//! The author's own buttons of the player. See `docs/spec/triggers.md`, "Your own player
//! buttons".

use coursecraft_course::{
    Course, CustomButton, CustomButtonPlace, CustomButtonStep, MAX_CUSTOM_BUTTON_LABEL_BYTES,
    MAX_CUSTOM_BUTTON_STEPS, MAX_CUSTOM_BUTTONS,
};
use serde_json::{Value as Json, json};

use super::{bad, fresh_id, keep_valid, opt, req};
use crate::{EngineError, Result, Session};

fn button_index(course: &Course, id: &str) -> Result<usize> {
    course
        .player
        .buttons
        .iter()
        .position(|button| button.id == id)
        .ok_or_else(|| EngineError::NotFound(format!("player button {id:?} does not exist")))
}

fn check_label(cmd: &str, label: String) -> Result<String> {
    if label.trim().is_empty() {
        return Err(bad(cmd, "a player button needs a label"));
    }
    if label.len() > MAX_CUSTOM_BUTTON_LABEL_BYTES {
        return Err(bad(
            cmd,
            format!("`label` is longer than {MAX_CUSTOM_BUTTON_LABEL_BYTES} bytes"),
        ));
    }
    Ok(label)
}

fn check_steps(cmd: &str, steps: Vec<CustomButtonStep>) -> Result<Vec<CustomButtonStep>> {
    if steps.len() > MAX_CUSTOM_BUTTON_STEPS {
        return Err(bad(
            cmd,
            format!("a player button may have at most {MAX_CUSTOM_BUTTON_STEPS} steps"),
        ));
    }
    if !steps.iter().all(CustomButtonStep::fits) {
        return Err(bad(
            cmd,
            "a player button works on every slide: its steps cannot use objects, layers, timelines or questions of one slide",
        ));
    }
    Ok(steps)
}

/// Forget the translations of the labels that are gone or changed hands since `before`,
/// so a new button with the same id does not take them.
pub(super) fn forget_old_labels(course: &mut Course, before: &[CustomButton]) {
    let label = |buttons: &[CustomButton], id: &str| {
        let button = buttons.iter().find(|button| button.id == id);
        button.map(|button| button.label.clone())
    };
    for language in &mut course.languages {
        language.texts.retain(|unit, _| {
            let id = unit
                .strip_prefix("player_button/")
                .and_then(|rest| rest.strip_suffix("/label"));
            id.is_none_or(|id| {
                let now = label(&course.player.buttons, id);
                now.is_some() && now == label(before, id)
            })
        });
    }
}

pub(super) fn button_add(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "player.button_add";
    let was_valid = s.is_playable();
    let label = check_label(C, req(C, p, "label")?)?;
    let place: Option<CustomButtonPlace> = opt(C, p, "place")?;
    let steps = check_steps(C, opt(C, p, "steps")?.unwrap_or_default())?;
    let at: Option<usize> = opt(C, p, "at")?;
    let buttons = &mut s.course.player.buttons;
    if buttons.len() >= MAX_CUSTOM_BUTTONS {
        return Err(EngineError::Invalid(format!(
            "the player may have at most {MAX_CUSTOM_BUTTONS} buttons of your own"
        )));
    }
    let at = at.unwrap_or(buttons.len());
    if at > buttons.len() {
        return Err(bad(C, "`at` is past the end of the list"));
    }
    let id = fresh_id("button", buttons.iter().map(|button| button.id.as_str()));
    buttons.insert(
        at,
        CustomButton {
            id: id.clone(),
            label,
            place: place.unwrap_or_default(),
            steps,
        },
    );
    keep_valid(s, was_valid)?;
    Ok(json!({ "id": id }))
}

pub(super) fn button_update(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "player.button_update";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let label = opt::<String>(C, p, "label")?
        .map(|label| check_label(C, label))
        .transpose()?;
    let place: Option<CustomButtonPlace> = opt(C, p, "place")?;
    let steps = opt::<Vec<CustomButtonStep>>(C, p, "steps")?
        .map(|steps| check_steps(C, steps))
        .transpose()?;
    let index = button_index(&s.course, &id)?;
    if let Some(button) = s.course.player.buttons.get_mut(index) {
        if let Some(label) = label {
            button.label = label;
        }
        if let Some(steps) = steps {
            button.steps = steps;
        }
        button.place = place.unwrap_or(button.place);
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn button_move(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "player.button_move";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let to: usize = req(C, p, "to")?;
    let index = button_index(&s.course, &id)?;
    let buttons = &mut s.course.player.buttons;
    if to >= buttons.len() {
        return Err(bad(C, "`to` is past the end of the list"));
    }
    let button = buttons.remove(index);
    buttons.insert(to, button);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn button_remove(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "player.button_remove";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "id")?;
    let index = button_index(&s.course, &id)?;
    let before = s.course.player.buttons.clone();
    s.course.player.buttons.remove(index);
    forget_old_labels(&mut s.course, &before);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}
