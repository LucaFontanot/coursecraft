//! Move objects between a slide's base layer and its layers.

use std::collections::BTreeSet;

use coursecraft_course::{
    Action, Condition, FEEDBACK_LAYOUTS_ID, Group, MAX_TIMELINE_DURATION_MS, Object, ObjectKind,
    Question, Slide, TimelineTarget, Trigger,
};
use serde_json::{Value as Json, json};

use super::{bad, keep_valid, opt, req, slide_mut};
use crate::{EngineError, Result, Session};

/// What a base layer and a slide layer both hold.
struct Owner<'a> {
    objects: &'a mut Vec<Object>,
    triggers: &'a mut Vec<Trigger>,
    groups: &'a mut Vec<Group>,
    duration_ms: &'a mut u32,
}

/// The base layer (`None`) or a layer of `slide`.
fn owner<'a>(slide: &'a mut Slide, layer: Option<&str>) -> Option<Owner<'a>> {
    let Some(id) = layer else {
        return Some(Owner {
            objects: &mut slide.objects,
            triggers: &mut slide.triggers,
            groups: &mut slide.groups,
            duration_ms: &mut slide.duration_ms,
        });
    };
    let layer = slide.layers.iter_mut().find(|l| l.id == id)?;
    Some(Owner {
        objects: &mut layer.objects,
        triggers: &mut layer.triggers,
        groups: &mut layer.groups,
        duration_ms: &mut layer.duration_ms,
    })
}

/// `ids` with the other members of their groups and everything inside their scrolling panels.
fn with_belongings(slide: &Slide, ids: Vec<String>) -> BTreeSet<String> {
    let all: Vec<&Object> = slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|l| &l.objects))
        .collect();
    let mut moving: BTreeSet<String> = ids.into_iter().collect();
    loop {
        let groups: BTreeSet<&str> = all
            .iter()
            .filter(|o| moving.contains(&o.id))
            .filter_map(|o| o.group.as_deref())
            .collect();
        let more: Vec<String> = all
            .iter()
            .filter(|o| !moving.contains(&o.id))
            .filter(|o| {
                o.group.as_deref().is_some_and(|g| groups.contains(g))
                    || o.panel.as_ref().is_some_and(|p| moving.contains(p))
            })
            .map(|o| o.id.clone())
            .collect();
        if more.is_empty() {
            return moving;
        }
        moving.extend(more);
    }
}

/// How long a timeline must be for everything `object` does on it.
fn time_needed(object: &Object) -> u32 {
    let passes = object.emphasis.iter().map(|e| {
        e.start_ms
            .saturating_add(e.duration_ms.saturating_mul(u32::from(e.repeat)))
    });
    let paths = object
        .motion_paths
        .iter()
        .filter_map(|p| Some(p.start_ms?.saturating_add(p.duration_ms)));
    let entrance = object.entrance.as_ref().map_or(0, |a| a.duration_ms);
    // An object that shows until the end still needs a moment after it comes in.
    let shown = object.timing.end_ms.unwrap_or_else(|| {
        if object.timing.start_ms == 0 {
            entrance
        } else {
            object.timing.start_ms.saturating_add(entrance.max(1000))
        }
    });
    passes.chain(paths).fold(shown, u32::max)
}

/// How long a timeline must be for what `group` does as a whole. It comes in with its first
/// member and leaves with its last.
fn group_time_needed(group: &Group, objects: &[Object]) -> u32 {
    let members: Vec<&Object> = objects
        .iter()
        .filter(|o| o.group.as_deref() == Some(group.id.as_str()))
        .collect();
    let start = members.iter().map(|o| o.timing.start_ms).min().unwrap_or(0);
    let end = members.iter().map(|o| time_needed(o)).max().unwrap_or(0);
    let entrance = group.entrance.as_ref().map_or(0, |a| a.duration_ms);
    let exit = group.exit.as_ref().map_or(0, |a| a.duration_ms);
    // Members that all have an end leave before it; otherwise the exit needs time after the
    // group has come in.
    let shown = start.saturating_add(entrance);
    let ends = members.iter().all(|o| o.timing.end_ms.is_some());
    let gone = if ends { shown } else { shown.max(end) }.saturating_add(exit);
    group
        .emphasis
        .iter()
        .map(|e| {
            e.start_ms
                .saturating_add(e.duration_ms.saturating_mul(u32::from(e.repeat)))
        })
        .fold(end.max(gone), u32::max)
}

/// Write out what a trigger left to its owner, so it means the same on another one. "This
/// layer" stays "this layer" from one layer to another, as it does when a trigger is pasted.
fn name_owner(action: &mut Action, from: Option<&str>, to: Option<&str>) {
    // A cue belongs to one timeline, so the action goes on naming that one.
    if from.is_some() && to.is_some() && action.seek_cue(from).is_none() {
        return;
    }
    match action {
        Action::HideLayer { layer } if layer.is_none() => *layer = from.map(str::to_owned),
        Action::PauseTimeline { timeline }
        | Action::ResumeTimeline { timeline }
        | Action::SeekTimeline { timeline, .. }
            if timeline.is_none() =>
        {
            *timeline = Some(match from {
                Some(id) => TimelineTarget::Layer(id.to_owned()),
                None => TimelineTarget::Slide,
            });
        }
        _ => {}
    }
}

/// Whether the question plays with `id`, which it only finds on the base layer.
fn question_needs(question: &Question, id: &str) -> bool {
    [
        &question.prompt_object,
        &question.input_object,
        &question.hotspot_image,
    ]
    .into_iter()
    .chain(question.choices.iter().map(|c| &c.object))
    .any(|name| name.as_deref() == Some(id))
        || question.drag_items.iter().any(|d| d.item == id)
        || question.drop_targets.iter().any(|t| t == id)
        || question.object_feedback.iter().any(|f| f.object == id)
        || question
            .correct_when
            .as_ref()
            .is_some_and(|condition| condition_names(condition, id))
}

/// Whether `condition` looks at the state of `id`.
fn condition_names(condition: &Condition, id: &str) -> bool {
    match condition {
        Condition::All(list) | Condition::Any(list) => {
            list.iter().any(|inner| condition_names(inner, id))
        }
        Condition::Not(inner) => condition_names(inner, id),
        Condition::ObjectState { object, .. } | Condition::ObjectVisited { object, .. } => {
            object == id
        }
        Condition::Compare { .. } => false,
    }
}

/// How many ends of connectors on `slide` point at an object that is not on their own layer.
fn loose_ends(slide: &Slide) -> usize {
    std::iter::once(&slide.objects)
        .chain(slide.layers.iter().map(|layer| &layer.objects))
        .map(|objects| {
            objects
                .iter()
                .filter_map(|object| match &object.kind {
                    ObjectKind::Path { path } => Some([&path.start_glue, &path.end_glue]),
                    _ => None,
                })
                .flatten()
                .flatten()
                .filter(|glue| !objects.iter().any(|o| o.id == glue.object))
                .count()
        })
        .sum()
}

/// `object.move_to_layer {slide, object | objects, layer?}`: put objects on a layer, or on the
/// base layer without `layer`, in front of what is there. They keep their ids, place, states,
/// timing and effects; the other members of a group and the contents of a scrolling panel go
/// along, and so do the triggers that start from them. The timeline they move to is made
/// longer when they need it. `loose_connectors` counts the connector ends that no longer follow
/// their object, because it is on another layer now, and `dialog_texts` the dialogs' titles and
/// descriptions that were taken off their dialog.
pub(super) fn object_move_to_layer(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "object.move_to_layer";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let ids = super::object::object_or_objects_param(C, p)?;
    let to: Option<String> = opt(C, p, "layer")?;
    let to = to.as_deref();
    if s.course.master(&sid).is_some() {
        return Err(bad(C, "a master has no layers"));
    }
    if sid == FEEDBACK_LAYOUTS_ID && to.is_none() {
        return Err(bad(C, "the feedback layouts show no base layer"));
    }
    let follow = super::slide::TitleFollowBefore::capture(&s.course, &sid);
    let slide = slide_mut(s, &sid)?;
    if let Some(id) = to
        && slide.layer(id).is_none()
    {
        return Err(EngineError::NotFound(format!(
            "layer {id:?} is not on slide {sid:?}"
        )));
    }
    for id in &ids {
        if slide.object(id).is_none() {
            return Err(EngineError::NotFound(format!(
                "object {id:?} is not on slide {sid:?}"
            )));
        }
    }
    let moving = with_belongings(slide, ids);
    if to.is_some()
        && let Some(question) = &slide.question
        && let Some(id) = moving.iter().find(|id| question_needs(question, id))
    {
        return Err(bad(
            C,
            format!("the question on this slide uses object {id:?} on the base layer"),
        ));
    }

    let loose_before = loose_ends(slide);
    let mut dialog_texts = 0usize;
    let mut objects: Vec<Object> = Vec::new();
    let mut triggers: Vec<Trigger> = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut left_base: Vec<String> = Vec::new();
    let sources: Vec<Option<String>> = std::iter::once(None)
        .chain(slide.layers.iter().map(|l| Some(l.id.clone())))
        .collect();
    for from in sources.iter().map(Option::as_deref) {
        if from == to {
            continue;
        }
        let Some(source) = owner(slide, from) else {
            continue;
        };
        let (go, stay): (Vec<Object>, Vec<Object>) = std::mem::take(source.objects)
            .into_iter()
            .partition(|o| moving.contains(&o.id));
        *source.objects = stay;
        if go.is_empty() {
            continue;
        }
        let group_ids: BTreeSet<&str> = go.iter().filter_map(|o| o.group.as_deref()).collect();
        let (go_groups, stay): (Vec<Group>, Vec<Group>) = std::mem::take(source.groups)
            .into_iter()
            .partition(|g| group_ids.contains(g.id.as_str()));
        *source.groups = stay;
        let (go_triggers, stay): (Vec<Trigger>, Vec<Trigger>) =
            std::mem::take(source.triggers).into_iter().partition(|t| {
                t.when
                    .subject_object()
                    .is_some_and(|id| moving.contains(id) || group_ids.contains(id))
            });
        *source.triggers = stay;
        groups.extend(go_groups);
        triggers.extend(go_triggers.into_iter().map(|mut t| {
            name_owner(&mut t.action, from, to);
            t
        }));
        if from.is_none() {
            left_base.extend(go.iter().map(|o| o.id.clone()));
        }
        objects.extend(go);
    }
    if objects.is_empty() {
        s.skip_undo = true;
        return Ok(json!({
            "objects": [], "triggers": 0, "loose_connectors": 0, "dialog_texts": 0,
        }));
    }

    for object in &mut objects {
        // The place on the slide's design and the remembered group belong to the old layer.
        object.place = None;
        object.former_group = None;
        if object.panel.as_ref().is_some_and(|p| !moving.contains(p)) {
            object.panel = None;
        }
    }
    for layer in &mut slide.layers {
        layer
            .hidden_base_objects
            .retain(|id| !left_base.contains(id));
        if to != Some(layer.id.as_str()) {
            for name in [&mut layer.dialog_label, &mut layer.dialog_description] {
                if name.as_ref().is_some_and(|id| moving.contains(id)) {
                    *name = None;
                    dialog_texts = dialog_texts.saturating_add(1);
                }
            }
        }
    }
    let moved: Vec<String> = objects.iter().map(|o| o.id.clone()).collect();
    let moved_triggers = triggers.len();
    if let Some(target) = owner(slide, to) {
        let needed = objects
            .iter()
            .map(time_needed)
            .chain(groups.iter().map(|g| group_time_needed(g, &objects)))
            .max()
            .unwrap_or(0);
        *target.duration_ms = (*target.duration_ms).max(needed.min(MAX_TIMELINE_DURATION_MS));
        target.objects.extend(objects);
        target.triggers.extend(triggers);
        target.groups.extend(groups);
    }
    let loose = loose_ends(slide).saturating_sub(loose_before);
    if let Some(follow) = follow {
        for id in &left_base {
            follow.clone().apply(&mut s.course, &sid, id);
        }
    }
    keep_valid(s, was_valid)?;
    Ok(json!({
        "objects": moved,
        "triggers": moved_triggers,
        "loose_connectors": loose,
        "dialog_texts": dialog_texts,
    }))
}
