//! Trigger commands.

use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{Slide, Trigger};
use serde::Deserialize;
use serde_json::{Value as Json, json};

use super::{bad, keep_valid, layer_mut, opt, req, slide_mut};
use crate::{EngineError, Result, Session};

fn triggers_mut<'a>(slide: &'a mut Slide, layer: Option<&str>) -> Result<&'a mut Vec<Trigger>> {
    match layer {
        Some(l) => Ok(&mut layer_mut(slide, l)?.triggers),
        None => Ok(&mut slide.triggers),
    }
}

pub(super) fn trigger_add(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "trigger.add";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let layer: Option<String> = opt(C, p, "layer")?;
    let trigger: Trigger = req(C, p, "trigger")?;
    let index: Option<usize> = opt(C, p, "index")?;
    let list = triggers_mut(slide_mut(s, &sid)?, layer.as_deref())?;
    let at = index.unwrap_or(list.len()).min(list.len());
    list.insert(at, trigger);
    if was_valid && !s.skip_undo {
        if let Some(loc) = s.active_single_slide
            && let Some(slide) = crate::delta::slide_at(&s.course, loc)
            && let Some(added) = match layer.as_deref() {
                Some(lid) => slide.layer(lid).and_then(|l| l.triggers.get(at)),
                None => slide.triggers.get(at),
            }
        {
            let is_master = matches!(loc, crate::delta::SlideLoc::Master(_));
            if s.course
                .validate_trigger_errors(slide, layer.as_deref(), added, is_master)
                .is_none()
            {
                s.mark_validated_valid();
            } else {
                keep_valid(s, was_valid)?;
            }
        } else {
            keep_valid(s, was_valid)?;
        }
    }
    Ok(json!({ "index": at }))
}

pub(super) fn trigger_update(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "trigger.update";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let layer: Option<String> = opt(C, p, "layer")?;
    let index: usize = req(C, p, "index")?;
    let trigger: Trigger = req(C, p, "trigger")?;

    let list = triggers_mut(slide_mut(s, &sid)?, layer.as_deref())?;
    if index >= list.len() {
        return Err(EngineError::NotFound(format!(
            "no trigger at index {index}"
        )));
    }
    let target = list
        .get_mut(index)
        .ok_or_else(|| EngineError::NotFound(format!("no trigger at index {index}")))?;
    *target = trigger;
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn trigger_move(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "trigger.move";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let layer: Option<String> = opt(C, p, "layer")?;
    let from: usize = req(C, p, "from")?;
    let to: usize = req(C, p, "to")?;

    let list = triggers_mut(slide_mut(s, &sid)?, layer.as_deref())?;
    if from >= list.len() {
        return Err(EngineError::NotFound(format!("no trigger at index {from}")));
    }
    let t = list.remove(from);
    let at = to.min(list.len());
    list.insert(at, t);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn trigger_delete(s: &mut Session, p: &Json) -> Result<Json> {
    let sid: String = req("trigger.delete", p, "slide")?;
    let layer: Option<String> = opt("trigger.delete", p, "layer")?;
    let index: usize = req("trigger.delete", p, "index")?;
    let list = triggers_mut(slide_mut(s, &sid)?, layer.as_deref())?;
    if index >= list.len() {
        return Err(EngineError::NotFound(format!(
            "no trigger at index {index}"
        )));
    }
    list.remove(index);
    Ok(Json::Null)
}

/// One trigger, by the list that holds it and its place there.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TriggerRef {
    slide: String,
    #[serde(default)]
    layer: Option<String>,
    index: usize,
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ManyEdit {
    Enable,
    Disable,
    Delete,
}

/// `trigger.edit_many {triggers, edit}`: turn many triggers on or off, or delete them, on any
/// slides, layers, masters and bank slides, as one undo step. Every index counts in the list
/// as it was before the command. A trigger that does not exist fails the whole command.
pub(super) fn trigger_edit_many(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "trigger.edit_many";
    let was_valid = s.is_playable();
    let refs: Vec<TriggerRef> = req(C, p, "triggers")?;
    let edit: ManyEdit = req(C, p, "edit")?;
    if refs.is_empty() {
        return Err(bad(C, "`triggers` is empty"));
    }
    let mut by_list: BTreeMap<(String, Option<String>), BTreeSet<usize>> = BTreeMap::new();
    for r in refs {
        by_list
            .entry((r.slide, r.layer))
            .or_default()
            .insert(r.index);
    }
    let mut changed = 0usize;
    for ((slide, layer), indices) in &by_list {
        let list = triggers_mut(slide_mut(s, slide)?, layer.as_deref())?;
        if let Some(missing) = indices.iter().find(|&&i| i >= list.len()) {
            return Err(EngineError::NotFound(format!(
                "no trigger at index {missing}"
            )));
        }
        if edit == ManyEdit::Delete {
            changed = changed.saturating_add(indices.len());
            let mut at = 0usize;
            list.retain(|_| {
                let keep = !indices.contains(&at);
                at = at.saturating_add(1);
                keep
            });
            continue;
        }
        let disabled = edit == ManyEdit::Disable;
        for &i in indices {
            if let Some(trigger) = list.get_mut(i)
                && trigger.disabled != disabled
            {
                trigger.disabled = disabled;
                changed = changed.saturating_add(1);
            }
        }
    }
    if changed == 0 {
        s.skip_undo = true;
    } else if edit != ManyEdit::Delete {
        keep_valid(s, was_valid)?;
    }
    Ok(json!({ "changed": changed }))
}
