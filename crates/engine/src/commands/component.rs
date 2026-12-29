//! Components: save objects as a component of the course, place copies of it, and undo what a
//! copy changed. The originals are edited with the ordinary slide and object commands under
//! the component's id; the session then brings every copy up to date (`Session::execute`).

use std::collections::{BTreeMap, BTreeSet};

use coursecraft_course::{
    ComponentAspect, ComponentCopy, ComponentError, CopyTotals, Course, MAX_COMPONENT_OBJECTS,
    MAX_COMPONENTS, MAX_OBJECT_FRAME_SIZE, Object, Slide,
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
    if !s.course.languages.is_empty() {
        let comp_prefix = format!("component/{id}/object/");
        let same: Vec<(String, String)> =
            coursecraft_format::languages::component_copy_text_pairs(&s.course)
                .into_iter()
                .filter(|(from, _)| from.starts_with(&comp_prefix))
                .map(|(from, to)| (to, from))
                .collect();
        coursecraft_format::languages::copy_translations(&mut s.course, &same);
    }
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
    if !delete && !s.course.languages.is_empty() {
        let prefixes: Vec<String> = s
            .course
            .component_uses(&id)
            .into_iter()
            .flat_map(|(slide, _)| {
                let owner = copy_owner_kind(&s.course, &slide.id);
                slide
                    .component_copies
                    .iter()
                    .filter(|c| c.component == id)
                    .flat_map(|c| c.parts.values())
                    .map(move |obj| format!("{owner}/{}/object/{obj}/", slide.id))
            })
            .collect();
        let same: Vec<(String, String)> =
            coursecraft_format::languages::component_copy_text_pairs(&s.course)
                .into_iter()
                .filter(|(_, to)| prefixes.iter().any(|prefix| to.starts_with(prefix)))
                .collect();
        coursecraft_format::languages::copy_translations(&mut s.course, &same);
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
    let copy = copy_of(slide_ref(s, &sid)?, &group)?;
    if !s.course.languages.is_empty() {
        let owner = copy_owner_kind(&s.course, &sid);
        let prefixes: Vec<String> = copy
            .parts
            .values()
            .map(|obj| format!("{owner}/{sid}/object/{obj}/"))
            .collect();
        let same: Vec<(String, String)> =
            coursecraft_format::languages::component_copy_text_pairs(&s.course)
                .into_iter()
                .filter(|(_, to)| prefixes.iter().any(|prefix| to.starts_with(prefix)))
                .collect();
        coursecraft_format::languages::copy_translations(&mut s.course, &same);
    }
    let slide = slide_mut(s, &sid)?;
    slide.component_copies.retain(|c| c.group != group);
    remove_empty_group_records(slide);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

fn copy_owner_kind(course: &Course, sid: &str) -> &'static str {
    if course.component(sid).is_some() {
        "component"
    } else if course.master(sid).is_some() {
        "master"
    } else {
        "slide"
    }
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

/// Most components inside one another that a pasted slide brings along; the copies in deeper
/// ones become ordinary objects.
const MAX_BROUGHT_DEPTH: usize = 32;
/// Most copies one pasted slide, layer, component or set of objects holds.
const MAX_PASTED_COPIES: usize = 500;
/// Most triggers of a component that comes with a paste, and most links a copy has to them.
const MAX_PASTED_TRIGGERS: usize = 1000;

/// Longest id of a group, a component or an object.
const MAX_ID_BYTES: usize = 128;
/// Most a paste may add by bringing copies to another version of their component, measured as
/// the `course.json` text of that version for each copy.
const MAX_PASTED_BYTES: usize = 16 * 1024 * 1024;

/// Refuse the records of a paste when there are more of them, or longer ones, than copies made
/// here have. The clipboard may come from anywhere.
fn check_copies(cmd: &str, copies: &[ComponentCopy]) -> Result<()> {
    if copies.len() > MAX_PASTED_COPIES
        || copies.iter().any(|c| {
            let long = |id: &String| id.len() > MAX_ID_BYTES;
            long(&c.group)
                || long(&c.component)
                || c.parts.iter().any(|(part, id)| long(part) || long(id))
                || c.parts.len() > MAX_COMPONENT_OBJECTS
                || c.moved.len() > MAX_COMPONENT_OBJECTS
                || c.triggers.len() > MAX_PASTED_TRIGGERS
        })
    {
        return Err(bad(cmd, "`component_copies` is too large"));
    }
    Ok(())
}

/// The `components` param: the originals the pasted copies follow, as they were where the
/// copies come from.
fn brought_components(cmd: &str, p: &Json) -> Result<Vec<Slide>> {
    let brought: Vec<Slide> = opt(cmd, p, "components")?.unwrap_or_default();
    if brought.len() > MAX_COMPONENTS
        || brought.iter().any(|c| {
            c.objects.len() > MAX_COMPONENT_OBJECTS || c.triggers.len() > MAX_PASTED_TRIGGERS
        })
    {
        return Err(bad(cmd, "`components` is too large"));
    }
    let (mut ids, mut uids) = (BTreeSet::new(), BTreeSet::new());
    for c in &brought {
        check_copies(cmd, &c.component_copies)?;
        if !ids.insert(c.id.as_str()) || (!c.uid.is_empty() && !uids.insert(c.uid.as_str())) {
            return Err(bad(cmd, "`components` holds the same component twice"));
        }
    }
    Ok(brought)
}

/// What the course's copies hold, those of a slide or component still being brought in
/// included. Asked before a copy grows, so that a small paste cannot fill the memory first.
struct Room {
    total: CopyTotals,
    /// Bytes of the versions copies were brought to.
    built: usize,
}

impl Room {
    fn new(course: &Course) -> Self {
        Self {
            total: course.component_copy_totals(),
            built: 0,
        }
    }

    /// Count a copy that is not in the course yet.
    fn count(&mut self, copy: &ComponentCopy) -> Result<()> {
        self.set(self.total.plus(CopyTotals::of_copy(copy)))
    }

    fn set(&mut self, total: CopyTotals) -> Result<()> {
        if total.too_large(self.total) {
            return Err(placing(ComponentError::TooLarge));
        }
        self.total = total;
        Ok(())
    }

    /// Before `copy`, which is counted already, moves from `was` to `now`.
    fn grow(&mut self, copy: &ComponentCopy, was: &Slide, now: &Slide) -> Result<()> {
        self.set(
            self.total
                .minus(CopyTotals::of_copy(copy))
                .plus(CopyTotals::of_component(now)),
        )?;
        if was.objects != now.objects || was.triggers != now.triggers || was.groups != now.groups {
            let bytes = serde_json::to_string(&(&now.objects, &now.triggers, &now.groups))
                .map_or(usize::MAX, |text| text.len());
            self.built = self.built.saturating_add(bytes);
        }
        if self.built > MAX_PASTED_BYTES {
            return Err(EngineError::Invalid(
                "the pasted copies are too large with the components of this course".to_owned(),
            ));
        }
        Ok(())
    }

    /// Forget a copy that was counted as `held` and is an ordinary group now.
    fn forget(&mut self, held: CopyTotals) {
        self.total = self.total.minus(held);
    }
}

/// Add the parts the pasted copies got from a newer version of their component to `ids`.
pub(super) fn add_new_parts(
    slide: &Slide,
    groups: &BTreeMap<String, String>,
    ids: &mut Vec<String>,
) {
    let new: BTreeSet<&str> = groups.values().map(String::as_str).collect();
    let known: BTreeSet<String> = ids.iter().cloned().collect();
    ids.extend(
        slide
            .objects
            .iter()
            .chain(slide.layers.iter().flat_map(|l| l.objects.iter()))
            .filter(|o| o.group.as_deref().is_some_and(|g| new.contains(g)))
            .filter(|o| !known.contains(&o.id))
            .map(|o| o.id.clone()),
    );
}

/// The course's own version of `brought`: the component with the same `uid`. An id alone says
/// nothing, as another course gives the same ids to other components.
fn held_here<'a>(course: &'a Course, brought: &Slide) -> Option<&'a Slide> {
    course
        .components
        .iter()
        .find(|c| !brought.uid.is_empty() && c.uid == brought.uid)
}

/// Copies of components that come with pasted objects or a pasted layer.
pub(super) struct Arrivals {
    pub(super) copies: Vec<ComponentCopy>,
    brought: Vec<Slide>,
    /// Copies that become ordinary objects, as the course does not have their component.
    pub(super) detached: usize,
    /// Triggers left out because they name a part the component no longer has.
    pub(super) skipped: usize,
}

impl Arrivals {
    /// Read `component_copies` and `components`, for a payload of `objects`. Without
    /// `component_copies` the objects come from a slide of this course, and `from_here` gives
    /// its copies. A copy counts when the payload holds all of it.
    pub(super) fn read(
        cmd: &str,
        p: &Json,
        course: &Course,
        objects: &[Object],
        from_here: impl FnOnce() -> Vec<ComponentCopy>,
    ) -> Result<Self> {
        let given: Option<Vec<ComponentCopy>> = opt(cmd, p, "component_copies")?;
        let groups: BTreeMap<&str, Option<&str>> = objects
            .iter()
            .map(|o| (o.id.as_str(), o.group.as_deref()))
            .collect();
        let mut seen = BTreeSet::new();
        // A record without an object says nothing, and a group is a copy only once.
        let mut live = |copy: &ComponentCopy| {
            copy.parts.values().any(|id| !id.is_empty()) && seen.insert(copy.group.clone())
        };
        let whole = |copy: &ComponentCopy| {
            copy.parts
                .values()
                .filter(|id| !id.is_empty())
                .all(|id| groups.get(id.as_str()).copied().flatten() == Some(copy.group.as_str()))
        };
        let Some(mut copies) = given else {
            let mut copies = from_here();
            copies.retain(|copy| whole(copy) && live(copy));
            let all = copies.len();
            copies.retain(|c| course.component(&c.component).is_some());
            return Ok(Self {
                detached: all.saturating_sub(copies.len()),
                copies,
                brought: Vec::new(),
                skipped: 0,
            });
        };
        check_copies(cmd, &copies)?;
        let brought = brought_components(cmd, p)?;
        copies.retain(live);
        let all = copies.len();
        copies.retain(|copy| {
            let known = brought
                .iter()
                .find(|c| c.id == copy.component)
                .is_some_and(|c| held_here(course, c).is_some());
            known && whole(copy)
        });
        Ok(Self {
            detached: all.saturating_sub(copies.len()),
            copies,
            brought,
            skipped: 0,
        })
    }

    /// Point the copies' links at where the pasted triggers went: `places` says which of them
    /// each one of the payload is, `base` how many triggers stood there before.
    pub(super) fn land(&mut self, places: &[Option<usize>], base: usize) {
        for copy in &mut self.copies {
            for link in &mut copy.triggers {
                *link = link
                    .and_then(|at| places.get(at).copied().flatten())
                    .map(|at| at.saturating_add(base));
            }
        }
    }

    /// Bring the pasted copies, now groups `groups` on the slide, from the version of the
    /// component they were made from to the one this course has. One that does not fit the
    /// version it came with is detached.
    ///
    /// # Errors
    /// The course's copies would hold too many objects; the command then rolls back.
    pub(super) fn settle(
        &mut self,
        course: &mut Course,
        slide: &str,
        groups: &BTreeMap<String, String>,
    ) -> Result<()> {
        if self.brought.is_empty() {
            return Ok(());
        }
        // The pasted copies are on the slide already.
        let mut room = Room::new(course);
        for copy in &self.copies {
            let Some(group) = groups.get(&copy.group) else {
                continue;
            };
            let was = self.brought.iter().find(|c| c.id == copy.component);
            let versions = was.and_then(|was| Some((was, held_here(course, was)?.clone())));
            let Some(slide) = course.slide_mut(slide) else {
                return Ok(());
            };
            // Only what is on the slide was counted.
            let Some(held) = slide.component_copies.iter().find(|c| c.group == *group) else {
                continue;
            };
            let mut size = CopyTotals::of_copy(held);
            if let Some((was, now)) = &versions {
                room.grow(held, was, now)?;
                size = CopyTotals::of_component(now);
            }
            let moved = versions.and_then(|(was, now)| slide.move_component_copy(group, was, &now));
            if let Some(dropped) = moved {
                self.skipped = self.skipped.saturating_add(dropped);
            } else {
                room.forget(size);
                slide.component_copies.retain(|c| c.group != *group);
                self.detached = self.detached.saturating_add(1);
            }
        }
        Ok(())
    }
}

/// Give a slide brought from elsewhere the components its copies follow: the course's own when
/// it is the same component, else the ones in the `components` param, with those they hold. A
/// copy made from another version of the component is brought to the one the course has. A copy
/// whose component is in neither becomes ordinary objects.
pub(super) fn bring_components(
    cmd: &str,
    p: &Json,
    course: &mut Course,
    slide: &mut Slide,
) -> Result<Brought> {
    let brought = brought_components(cmd, p)?;
    check_copies(cmd, &slide.component_copies)?;
    let mut bringing = Bringing {
        room: Room::new(course),
        course,
        brought: &brought,
        held: BTreeMap::new(),
        done: Brought::default(),
    };
    bringing.relink(slide, 0)?;
    Ok(bringing.done)
}

/// What a pasted slide lost, the components that came with it included.
#[derive(Default)]
pub(super) struct Brought {
    /// Copies that became ordinary objects.
    pub(super) detached: usize,
    /// Triggers left out because they name a part the component no longer has.
    pub(super) skipped: usize,
}

struct Bringing<'a> {
    course: &'a mut Course,
    brought: &'a [Slide],
    /// Component id where it comes from → its id here. It also stops a loop.
    held: BTreeMap<String, Option<String>>,
    room: Room,
    done: Brought,
}

impl Bringing<'_> {
    fn relink(&mut self, slide: &mut Slide, depth: usize) -> Result<()> {
        let mut seen = BTreeSet::new();
        let mut copies = std::mem::take(&mut slide.component_copies);
        // A record without an object says nothing, and a group is a copy only once.
        copies.retain(|copy| {
            slide.component_copy_layer(copy).is_some() && seen.insert(copy.group.clone())
        });
        slide.component_copies = copies;
        for copy in &slide.component_copies {
            self.room.count(copy)?;
        }
        let brought = self.brought;
        for copy in slide.component_copies.clone() {
            let was = brought.iter().find(|c| c.id == copy.component);
            let id = match was {
                Some(was) => self.bring(was, depth)?,
                None => None,
            };
            let now = id.and_then(|id| self.course.component(&id));
            let versions = was.zip(now);
            let mut size = CopyTotals::of_copy(&copy);
            if let Some((was, now)) = versions {
                self.room.grow(&copy, was, now)?;
                size = CopyTotals::of_component(now);
            }
            let moved =
                versions.and_then(|(was, now)| slide.move_component_copy(&copy.group, was, now));
            if let Some(dropped) = moved {
                self.done.skipped = self.done.skipped.saturating_add(dropped);
            } else {
                self.room.forget(size);
                slide.component_copies.retain(|c| c.group != copy.group);
                self.done.detached = self.done.detached.saturating_add(1);
            }
        }
        Ok(())
    }

    /// The course's id for the component `wanted`, brought along when the course lacks it.
    fn bring(&mut self, wanted: &Slide, depth: usize) -> Result<Option<String>> {
        if let Some(known) = self.held.get(&wanted.id) {
            return Ok(known.clone());
        }
        if let Some(here) = held_here(self.course, wanted) {
            return Ok(Some(here.id.clone()));
        }
        if depth >= MAX_BROUGHT_DEPTH || self.course.components.len() >= MAX_COMPONENTS {
            return Ok(None);
        }
        self.held.insert(wanted.id.clone(), None);
        let mut copy = as_held(self.course, wanted, true);
        copy.component_copies.clone_from(&wanted.component_copies);
        // The triggers that cannot come along are gone: the links count without them.
        copy.follow_component_edit(&wanted.component_marks());
        self.relink(&mut copy, depth.saturating_add(1))?;
        if copy.objects.len() > MAX_COMPONENT_OBJECTS {
            return Err(EngineError::Invalid(format!(
                "a component holds at most {MAX_COMPONENT_OBJECTS} objects"
            )));
        }
        if copy.triggers.len() > MAX_PASTED_TRIGGERS {
            return Err(EngineError::Invalid(format!(
                "a pasted component holds at most {MAX_PASTED_TRIGGERS} triggers"
            )));
        }
        if self.course.components.len() >= MAX_COMPONENTS {
            return Ok(None);
        }
        copy.id = free_id(self.course, &wanted.id);
        copy.uid.clone_from(&wanted.uid);
        let new = copy.id.clone();
        self.course.components.push(copy);
        self.held.insert(wanted.id.clone(), Some(new.clone()));
        Ok(Some(new))
    }
}
