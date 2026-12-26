//! Components: save objects as a component of the course, place copies of it, and undo what a
//! copy changed. The originals are edited with the ordinary slide and object commands under
//! the component's id; the session then brings every copy up to date (`Session::execute`).

use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{
    ComponentAspect, ComponentCopy, ComponentError, Course, MAX_COMPONENTS, MAX_OBJECT_FRAME_SIZE,
    Slide,
};
use serde_json::{Value as Json, json};

use super::layout_copy::{as_held, free_id};
use super::object::{frame_bbox, object_group, objects_param};
use super::{
    all_former_group_ids, all_group_ids, bad, fresh_id, fresh_id_in, keep_valid, master_link_ids,
    opt, remove_empty_group_records, req, slide_mut, text,
};
use crate::{EngineError, Result, Session};

/// How far a further copy on the same slide stands off the one before.
const STEP: f32 = 20.0;

fn placing(e: ComponentError) -> EngineError {
    match e {
        ComponentError::NotFound => EngineError::NotFound(e.to_string()),
        _ => EngineError::Invalid(e.to_string()),
    }
}

fn name_param(cmd: &str, p: &Json) -> Result<String> {
    let name = text(cmd, req::<String>(cmd, p, "name")?, "name")?;
    let name = name.trim();
    if name.is_empty() {
        return Err(bad(cmd, "`name` is empty"));
    }
    Ok(name.to_owned())
}

fn slide_ref<'a>(s: &'a Session, id: &str) -> Result<&'a Slide> {
    s.course
        .slide(id)
        .ok_or_else(|| EngineError::NotFound(format!("slide {id:?} does not exist")))
}

fn component_exists(s: &Session, id: &str) -> Result<()> {
    s.course
        .component(id)
        .map(|_| ())
        .ok_or_else(|| EngineError::NotFound(format!("component {id:?} does not exist")))
}

/// The record of copy `group` on `slide`.
fn copy_of(slide: &Slide, group: &str) -> Result<ComponentCopy> {
    slide
        .component_copies
        .iter()
        .find(|c| c.group == group)
        .cloned()
        .ok_or_else(|| {
            EngineError::NotFound(format!(
                "group {group:?} on slide {:?} is not a copy of a component",
                slide.id
            ))
        })
}

/// Save objects as a component. They stay where they are, as its first copy.
pub(super) fn component_create(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "component.create";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let objects = objects_param(C, p)?;
    let name = name_param(C, p)?;
    if s.course.components.len() >= MAX_COMPONENTS {
        return Err(EngineError::Invalid(format!(
            "a course holds at most {MAX_COMPONENTS} components"
        )));
    }

    let slide = slide_ref(s, &sid)?;
    let mut layer: Option<Option<String>> = None;
    let mut groups: BTreeSet<&str> = BTreeSet::new();
    for id in &objects {
        let (object, owner) = slide.object(id).ok_or_else(|| {
            EngineError::NotFound(format!("object {id:?} is not on slide {sid:?}"))
        })?;
        if object.placeholder.is_some() {
            return Err(bad(C, "a placeholder cannot be part of a component"));
        }
        let owner = owner.map(str::to_owned);
        if layer.get_or_insert_with(|| owner.clone()) != &owner {
            return Err(bad(C, "all objects must be on the same layer"));
        }
        groups.extend(object.group.as_deref());
    }
    let layer = layer.flatten();
    let owned = match layer.as_deref() {
        None => &slide.objects,
        Some(id) => slide.layer(id).map(|l| &l.objects).ok_or_else(|| {
            EngineError::NotFound(format!("layer {id:?} is not on slide {sid:?}"))
        })?,
    };
    // A group goes whole, as every group command takes it.
    let members: BTreeSet<String> = owned
        .iter()
        .filter(|o| {
            objects.contains(&o.id) || o.group.as_deref().is_some_and(|g| groups.contains(g))
        })
        .map(|o| o.id.clone())
        .collect();
    let one_group: Option<String> = match groups.iter().copied().collect::<Vec<_>>().as_slice() {
        [group]
            if owned
                .iter()
                .filter(|o| members.contains(&o.id))
                .all(|o| o.group.as_deref() == Some(*group)) =>
        {
            Some((*group).to_owned())
        }
        _ => None,
    };
    if let Some(group) = &one_group
        && let Some(copy) = slide.component_copies.iter().find(|c| c.group == *group)
        && let Some(of) = s.course.component(&copy.component)
    {
        return Err(EngineError::Invalid(format!(
            "these objects are already a copy of the component {:?}",
            of.title
        )));
    }

    let id = fresh_id("component", s.course.taken_slide_ids());
    let mut original = s
        .course
        .component_from(slide, &members, &id, &name)
        .ok_or_else(|| EngineError::Invalid("the objects cannot be made a component".into()))?;
    let content = serde_json::to_vec(&original).unwrap_or_default();
    original.uid = coursecraft_course::stable_uid(&[
        b"component",
        s.course.id.as_bytes(),
        id.as_bytes(),
        &content,
    ]);
    s.course.components.push(original);

    let group = match one_group {
        Some(group) => group,
        None if members.len() > 1 => {
            let all: Vec<&String> = members.iter().collect();
            let grouped = object_group(s, &json!({ "slide": sid, "objects": all }))?;
            grouped
                .get("group")
                .and_then(Json::as_str)
                .map(str::to_owned)
                .ok_or_else(|| EngineError::Invalid("the objects cannot be grouped".into()))?
        }
        None => {
            let slide = slide_mut(s, &sid)?;
            let group = fresh_group(slide);
            for o in slide
                .objects
                .iter_mut()
                .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
                .filter(|o| members.contains(&o.id))
            {
                o.group = Some(group.clone());
                o.former_group = None;
            }
            group
        }
    };
    s.course.follow_component(&sid, &group, &id);
    keep_valid(s, was_valid)?;
    Ok(json!({ "id": id, "group": group }))
}

fn fresh_group(slide: &Slide) -> String {
    let mut taken: BTreeSet<String> = slide.local_ids().map(str::to_owned).collect();
    taken.extend(all_group_ids(slide));
    taken.extend(all_former_group_ids(slide));
    fresh_id_in("group", &taken)
}

/// Place a copy of a component on a slide or layer.
pub(super) fn component_insert(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "component.insert";
    let was_valid = s.is_playable();
    let component: String = req(C, p, "component")?;
    let sid: String = req(C, p, "slide")?;
    let layer: Option<String> = opt(C, p, "layer")?;
    let x: Option<f32> = opt(C, p, "x")?;
    let y: Option<f32> = opt(C, p, "y")?;
    if [x, y]
        .into_iter()
        .flatten()
        .any(|v| !v.is_finite() || v.abs() > MAX_OBJECT_FRAME_SIZE)
    {
        return Err(bad(C, "`x` and `y` must be within ±100000"));
    }
    component_exists(s, &component)?;
    let slide = slide_ref(s, &sid)?;
    if let Some(id) = layer.as_deref()
        && slide.layer(id).is_none()
    {
        return Err(EngineError::NotFound(format!(
            "layer {id:?} is not on slide {sid:?}"
        )));
    }
    let bounds = s
        .course
        .component(&component)
        .and_then(|c| frame_bbox(c.objects.iter().map(|o| o.frame)));
    // Without a place given, the copy stands where the original does, clear of earlier ones.
    let before = slide
        .component_copies
        .iter()
        .filter(|c| c.component == component)
        .filter(|c| slide.component_copy_layer(c) == Some(layer.clone()))
        .count();
    let step = STEP * f32::from(u8::try_from(before).unwrap_or(u8::MAX) % 10);
    let offset = |to: Option<f32>, from: Option<f32>| match (to, from) {
        (Some(to), Some(from)) => to - from,
        _ => step,
    };
    let by = (
        offset(x, bounds.map(|b| b.x)),
        offset(y, bounds.map(|b| b.y)),
    );
    let group = fresh_group(slide);
    let reserved = master_link_ids(&s.course, &sid);
    let ids = s
        .course
        .place_component(&component, &sid, layer.as_deref(), &group, by, &reserved)
        .map_err(placing)?;
    super::spotlight::sync_frames(slide_mut(s, &sid)?);
    keep_valid(s, was_valid)?;
    Ok(json!({ "group": group, "ids": ids }))
}

pub(super) fn component_rename(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "component.rename";
    let id: String = req(C, p, "component")?;
    let name = name_param(C, p)?;
    let component = s
        .course
        .components
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| EngineError::NotFound(format!("component {id:?} does not exist")))?;
    component.title = name;
    Ok(Json::Null)
}

/// Delete a component. Its copies stay as ordinary objects, or go with it.
pub(super) fn component_delete(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "component.delete";
    let was_valid = s.is_playable();
    let id: String = req(C, p, "component")?;
    let copies: String = opt(C, p, "copies")?.unwrap_or_else(|| "keep".to_owned());
    let delete = match copies.as_str() {
        "keep" => false,
        "delete" => true,
        _ => return Err(bad(C, "`copies` must be \"keep\" or \"delete\"")),
    };
    component_exists(s, &id)?;
    let mut count = 0usize;
    let mut doomed: Vec<(String, Vec<String>)> = Vec::new();
    for (slide, n) in s.course.component_uses(&id) {
        count = count.saturating_add(n);
        // A saved slide template is not edited in place; its copies become plain objects.
        if !delete || slide.id == id || s.course.slide(&slide.id).is_none() {
            continue;
        }
        let objects: Vec<String> = slide
            .component_copies
            .iter()
            .filter(|c| c.component == id)
            .flat_map(|c| c.parts.values())
            .filter(|part| slide.object(part).is_some())
            .cloned()
            .collect();
        if !objects.is_empty() {
            doomed.push((slide.id.clone(), objects));
        }
    }
    s.course.components.retain(|c| c.id != id);
    s.course.retire_id(&id);
    for (slide, objects) in doomed {
        super::object_states::object_delete(s, &json!({ "slide": slide, "objects": objects }))?;
    }
    for slide in s.course.slides_with_copies_mut() {
        let had = slide.component_copies.len();
        slide.component_copies.retain(|c| c.component != id);
        if slide.component_copies.len() != had {
            remove_empty_group_records(slide);
        }
    }
    keep_valid(s, was_valid)?;
    Ok(json!({ "copies": count }))
}

/// Make a copy ordinary objects that follow nothing.
pub(super) fn component_detach(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "component.detach";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let group: String = req(C, p, "group")?;
    copy_of(slide_ref(s, &sid)?, &group)?;
    let slide = slide_mut(s, &sid)?;
    slide.component_copies.retain(|c| c.group != group);
    remove_empty_group_records(slide);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// Undo what a copy, or one of its objects, has of its own.
pub(super) fn component_reset(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "component.reset";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let group: String = req(C, p, "group")?;
    let object: Option<String> = opt(C, p, "object")?;
    let aspects: Vec<ComponentAspect> =
        opt(C, p, "aspects")?.unwrap_or_else(|| ComponentAspect::ALL.to_vec());
    if aspects.is_empty() {
        return Err(bad(C, "`aspects` is empty"));
    }
    let copy = copy_of(slide_ref(s, &sid)?, &group)?;
    component_exists(s, &copy.component)?;
    if let Some(id) = &object
        && copy.source_of(id).is_none()
    {
        return Err(EngineError::NotFound(format!(
            "object {id:?} is not a part of copy {group:?}"
        )));
    }
    let changed = s
        .course
        .reset_component_copy(&sid, &group, object.as_deref(), &aspects);
    if changed {
        super::spotlight::sync_frames(slide_mut(s, &sid)?);
    }
    keep_valid(s, was_valid)?;
    Ok(json!({ "changed": changed }))
}

/// Give a slide brought from elsewhere the components its copies follow: the course's own when
/// it is the same component, else the ones in `brought`, with those they hold. A copy whose
/// component is in neither becomes ordinary objects.
pub(super) fn bring_components(course: &mut Course, slide: &mut Slide, brought: &[Slide]) {
    let mut held = BTreeMap::new();
    relink(course, slide, brought, &mut held);
}

fn relink(
    course: &mut Course,
    slide: &mut Slide,
    brought: &[Slide],
    held: &mut BTreeMap<String, Option<String>>,
) {
    let mut copies = std::mem::take(&mut slide.component_copies);
    copies.retain_mut(|copy| match bring(course, &copy.component, brought, held) {
        Some(id) => {
            copy.component = id;
            true
        }
        None => false,
    });
    slide.component_copies = copies;
}

/// The course's id for component `id`; `held` remembers the answers, and stops a loop.
fn bring(
    course: &mut Course,
    id: &str,
    brought: &[Slide],
    held: &mut BTreeMap<String, Option<String>>,
) -> Option<String> {
    if let Some(known) = held.get(id) {
        return known.clone();
    }
    let Some(wanted) = brought.iter().find(|c| c.id == id) else {
        return course.component(id).map(|c| c.id.clone());
    };
    if !wanted.uid.is_empty()
        && let Some(here) = course.components.iter().find(|c| c.uid == wanted.uid)
    {
        return Some(here.id.clone());
    }
    held.insert(id.to_owned(), None);
    let mut copy = as_held(course, wanted, true);
    copy.component_copies.clone_from(&wanted.component_copies);
    relink(course, &mut copy, brought, held);
    if course.components.len() >= MAX_COMPONENTS {
        return None;
    }
    copy.id = free_id(course, &wanted.id);
    copy.uid.clone_from(&wanted.uid);
    let new = copy.id.clone();
    course.components.push(copy);
    held.insert(id.to_owned(), Some(new.clone()));
    Some(new)
}
