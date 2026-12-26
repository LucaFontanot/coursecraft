//! Components: a group of objects drawn once and placed many times.
//!
//! The original lives in [`Course::components`] as a slide of its own, like a master. A
//! copy is a group of ordinary objects on a slide or layer, with a [`ComponentCopy`] record
//! that says which object stands for which part of the original. The player, the renderer and
//! publishing only ever meet those ordinary objects.
//!
//! `expand` is the one place an original turns into the objects of a copy.
//! [`Course::sync_components`] runs after an edit: it compares the original before and after
//! with each copy, so a value the copy shares follows and a value it changed stays.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::masters_play::{collect_trigger_refs, rename_object, rename_trigger_refs};
use crate::{
    BUTTON_SET_MAX_NAME, Course, Event, Group, Object, ObjectKind, Rect, Slide, Trigger,
    timer_remaining_variable,
};

/// Most components one course holds.
pub const MAX_COMPONENTS: usize = 500;
/// Most objects one component holds.
pub const MAX_COMPONENT_OBJECTS: usize = 500;
/// Most objects all the copies in one course hold together.
pub const MAX_COMPONENT_COPY_OBJECTS: usize = 20_000;

/// A group of objects on a slide that follows a component.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentCopy {
    /// The `Object.group` of the copy's objects.
    pub group: String,
    /// Id of the original in `Course.components`.
    pub component: String,
    /// Object id in the original → object id on this slide. An empty value is a part the
    /// author deleted from this copy.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<String, String>,
}

impl ComponentCopy {
    /// The id, in the original, of the part `object` stands for.
    #[must_use]
    pub fn source_of(&self, object: &str) -> Option<&str> {
        if object.is_empty() {
            return None;
        }
        self.parts
            .iter()
            .find(|(_, id)| *id == object)
            .map(|(source, _)| source.as_str())
    }
}

/// What a copy can change and take back, one entry per "Same as the component" control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentAspect {
    /// The words, and their character formatting.
    Text,
    /// The picture, its description and its crop.
    Picture,
    /// The fill colour, gradient or picture fill.
    Fill,
    /// The state the object starts in, and the timeline eye.
    Visibility,
    /// Everything else: size and place inside the copy, look, states, animation.
    Other,
}

impl ComponentAspect {
    /// Every aspect, in the order controls list them.
    pub const ALL: [Self; 5] = [
        Self::Text,
        Self::Picture,
        Self::Fill,
        Self::Visibility,
        Self::Other,
    ];

    /// The aspect a top-level field of an object belongs to; `None` for the fields that
    /// always belong to the slide (ids, links, placement, the lock).
    fn of_field(key: &str) -> Option<Self> {
        match key {
            "id" | "kind" | "frame" | "group" | "former_group" | "place" | "locked" => None,
            "initial_state" | "editor_hidden" => Some(Self::Visibility),
            _ => Some(Self::Other),
        }
    }

    /// The aspect a field of an object's `kind` belongs to.
    fn of_kind_field(key: &str) -> Self {
        match key {
            "text" | "runs" | "paragraphs" | "label" | "title" | "body" | "rows" => Self::Text,
            "src" | "alt" | "crop" | "icon" | "poster" => Self::Picture,
            "fill" | "fill_style" | "color" | "background" => Self::Fill,
            _ => Self::Other,
        }
    }
}

/// Why components could not be placed or brought up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComponentError {
    /// No component, slide or layer with that id.
    NotFound,
    /// The component would end up inside itself.
    Loop,
    /// The copies would hold more than [`MAX_COMPONENT_COPY_OBJECTS`] objects.
    TooLarge,
}

impl std::fmt::Display for ComponentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotFound => f.write_str("the component or slide does not exist"),
            Self::Loop => f.write_str("a component cannot contain itself"),
            Self::TooLarge => write!(
                f,
                "the copies of this course's components would hold more than \
                 {MAX_COMPONENT_COPY_OBJECTS} objects"
            ),
        }
    }
}

impl std::error::Error for ComponentError {}

// ---------------------------------------------------------------- expansion

/// A component's content as one copy holds it: ids of the copy, places of the original.
struct Expansion {
    /// Each object with the id of its part in the original, bottom to top.
    objects: Vec<(String, Object)>,
    /// The group record, when the original is one group with a record.
    group: Option<Group>,
    triggers: Vec<Trigger>,
}

/// The group record that stands for the whole component: the only record, covering every
/// object.
pub(crate) fn whole_group(component: &Slide) -> Option<&Group> {
    let [group] = component.groups.as_slice() else {
        return None;
    };
    component
        .objects
        .iter()
        .all(|o| o.group.as_deref() == Some(group.id.as_str()))
        .then_some(group)
}

/// A button set is shared by every object naming it on a layer, so each copy gets its own.
fn copy_button_set(name: &str, group: &str) -> String {
    let suffix = format!("-{group}");
    let mut keep = BUTTON_SET_MAX_NAME
        .saturating_sub(suffix.len())
        .min(name.len());
    while !name.is_char_boundary(keep) {
        keep = keep.saturating_sub(1);
    }
    let mut out = name.get(..keep).unwrap_or_default().to_owned();
    out.push_str(&suffix);
    if out.len() > BUTTON_SET_MAX_NAME {
        // The group id alone fills the name; ids are ASCII when the course is valid.
        out = suffix.chars().take(BUTTON_SET_MAX_NAME / 4).collect();
    }
    out
}

/// Replace every `from` in the strings of `value` with its `to`.
fn replace_strings(value: &mut Json, names: &[(String, String)]) {
    match value {
        Json::String(s) => {
            for (from, to) in names {
                if s == from {
                    s.clone_from(to);
                } else {
                    let (from, to) = (format!("%{from}%"), format!("%{to}%"));
                    if s.contains(&from) {
                        *s = s.replace(&from, &to);
                    }
                }
            }
        }
        Json::Array(list) => list.iter_mut().for_each(|v| replace_strings(v, names)),
        Json::Object(map) => map.values_mut().for_each(|v| replace_strings(v, names)),
        _ => {}
    }
}

/// The one expansion function: `component` as `copy` holds it on `layer`. Every id comes
/// from the copy's part map, so expanding twice gives the same ids and saved learner
/// progress keeps naming the same objects.
fn expand(component: &Slide, copy: &ComponentCopy, layer: Option<&str>) -> Expansion {
    let mut map = copy.parts.clone();
    for id in component
        .objects
        .iter()
        .filter_map(|o| o.group.as_ref())
        .chain(component.groups.iter().map(|g| &g.id))
    {
        map.insert(id.clone(), copy.group.clone());
    }
    // A text or a meter reads a timer through a variable named after it.
    let timers: Vec<(String, String)> = component
        .objects
        .iter()
        .filter(|o| matches!(o.kind, ObjectKind::Timer { .. }))
        .filter_map(|o| Some((o, copy.parts.get(&o.id)?)))
        .filter(|(o, id)| !id.is_empty() && o.id != **id)
        .map(|(o, id)| {
            (
                timer_remaining_variable(&o.id),
                timer_remaining_variable(id),
            )
        })
        .collect();
    let objects = component
        .objects
        .iter()
        .filter(|o| copy.parts.contains_key(&o.id))
        .map(|source| {
            let mut o = source.clone();
            if !timers.is_empty()
                && let Ok(mut value) = serde_json::to_value(&o)
            {
                replace_strings(&mut value, &timers);
                if let Ok(renamed) = serde_json::from_value(value) {
                    o = renamed;
                }
            }
            rename_object(&mut o, &map);
            if let ObjectKind::Spotlight { targets, .. } = &mut o.kind {
                for target in targets {
                    if let Some(id) = map.get(target.as_str()) {
                        target.clone_from(id);
                    }
                }
            }
            o.group = Some(copy.group.clone());
            o.former_group = None;
            o.place = None;
            if let Some(set) = &mut o.button_set {
                *set = copy_button_set(set, &copy.group);
            }
            (source.id.clone(), o)
        })
        .collect();
    let group = whole_group(component).cloned().map(|mut g| {
        g.id.clone_from(&copy.group);
        g
    });
    let triggers = component
        .triggers
        .iter()
        .cloned()
        .map(|mut t| {
            rename_trigger_refs(&mut t, &map);
            if let Event::TimelineStarts { layer: slot }
            | Event::TimelineEnds { layer: slot }
            | Event::TimelineReaches { layer: slot, .. } = &mut t.when
                && slot.is_none()
            {
                *slot = layer.map(str::to_owned);
            }
            t
        })
        .collect();
    Expansion {
        objects,
        group,
        triggers,
    }
}

// ---------------------------------------------------------------- values

/// Whether two JSON values are the same, letting fractions differ by float rounding: a copy's
/// numbers went through a move and back.
fn same(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => {
            if x == y {
                return true;
            }
            if !x.is_f64() && !y.is_f64() {
                return false;
            }
            match (x.as_f64(), y.as_f64()) {
                (Some(x), Some(y)) => (x - y).abs() <= 1e-5 * x.abs().max(y.abs()).max(1.0),
                _ => false,
            }
        }
        (Json::Array(x), Json::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y))
        }
        (Json::Object(x), Json::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, x)| y.get(key).is_some_and(|y| same(x, y)))
        }
        _ => a == b,
    }
}

fn same_slot(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => same(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// [`merge`] for a field that may be absent.
fn merge_slot(old: Option<&Json>, new: Option<&Json>, mine: Option<&Json>) -> Option<Json> {
    if same_slot(old, mine) {
        return new.cloned();
    }
    match (old, new, mine) {
        (Some(old), Some(new), Some(mine)) => Some(merge(old, new, mine)),
        _ => mine.cloned(),
    }
}

/// `mine` brought from `old` to `new`: what `mine` shares with `old` follows, what it changed
/// stays.
fn merge(old: &Json, new: &Json, mine: &Json) -> Json {
    if same(old, mine) {
        return new.clone();
    }
    if same(old, new) || same(new, mine) {
        return mine.clone();
    }
    match (old, new, mine) {
        (Json::Object(o), Json::Object(n), Json::Object(m)) => {
            // Another variant has other fields: they cannot be mixed.
            for tag in ["type", "kind"] {
                let tag_of = |map: &serde_json::Map<String, Json>| {
                    map.get(tag).and_then(Json::as_str).map(str::to_owned)
                };
                let (o, n, m) = (tag_of(o), tag_of(n), tag_of(m));
                if o != m {
                    return mine.clone();
                }
                if o != n {
                    return new.clone();
                }
            }
            let words = ["text", "body"].into_iter().find(|key| {
                let slots = [o.get(*key), n.get(*key), m.get(*key)];
                slots.iter().any(|v| v.is_some_and(Json::is_string))
                    && slots.iter().flatten().all(|v| v.is_string())
            });
            let keys: BTreeSet<&String> = o.keys().chain(n.keys()).chain(m.keys()).collect();
            let mut out = serde_json::Map::new();
            for key in keys {
                if words.is_some_and(|words| key == words || key == "runs") {
                    continue;
                }
                if let Some(value) = merge_slot(o.get(key), n.get(key), m.get(key)) {
                    out.insert(key.clone(), value);
                }
            }
            if let Some(words) = words {
                merge_words(words, [o, n, m], &mut out);
            }
            Json::Object(out)
        }
        (Json::Array(o), Json::Array(n), Json::Array(m))
            if o.len() == n.len() && n.len() == m.len() =>
        {
            Json::Array(
                o.iter()
                    .zip(n)
                    .zip(m)
                    .map(|((o, n), m)| merge(o, n, m))
                    .collect(),
            )
        }
        _ => mine.clone(),
    }
}

/// Merge a text and the runs that spell it, which must keep agreeing: the words come whole
/// from one side, and the runs' formatting follows when the runs still line up.
fn merge_words(
    key: &str,
    [old, new, mine]: [&serde_json::Map<String, Json>; 3],
    out: &mut serde_json::Map<String, Json>,
) {
    let own_words = !same_slot(old.get(key), mine.get(key));
    let words = if own_words { mine } else { new };
    if let Some(text) = words.get(key) {
        out.insert(key.to_owned(), text.clone());
    }
    let list = |map: &serde_json::Map<String, Json>| -> Vec<Json> {
        map.get("runs")
            .and_then(Json::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let (o, n, m) = (list(old), list(new), list(mine));
    let runs = if !own_words && same_slot(old.get("runs"), mine.get("runs")) {
        new.get("runs").cloned()
    } else if !m.is_empty() && o.len() == m.len() && n.len() == m.len() {
        let spelled = if own_words { &m } else { &n };
        Some(Json::Array(
            o.iter()
                .zip(&n)
                .zip(&m)
                .zip(spelled)
                .map(|(((o, n), m), words)| {
                    let mut run = merge(o, n, m);
                    if let (Some(run), Some(text)) = (run.as_object_mut(), words.get("text")) {
                        run.insert("text".to_owned(), text.clone());
                    }
                    run
                })
                .collect(),
        ))
    } else if own_words || same_slot(old.get(key), new.get(key)) {
        mine.get("runs").cloned()
    } else {
        new.get("runs").cloned()
    };
    if let Some(runs) = runs {
        out.insert("runs".to_owned(), runs);
    }
}

/// `mine` as it would be with its place and size in the original, without its frame.
fn at_home(mine: &Object, home: Rect) -> Option<Json> {
    let mut o = mine.clone();
    o.set_frame_moving_states(home);
    frameless(&o)
}

fn frameless(o: &Object) -> Option<Json> {
    let mut value = serde_json::to_value(o).ok()?;
    value.as_object_mut()?.remove("frame");
    Some(value)
}

/// Put `home` back on a frameless object and move it to `target`.
fn settle(mut value: Json, home: Rect, target: Rect) -> Option<Object> {
    value
        .as_object_mut()?
        .insert("frame".to_owned(), serde_json::to_value(home).ok()?);
    let mut o: Object = serde_json::from_value(value).ok()?;
    o.set_frame_moving_states(target);
    Some(o)
}

fn scale(now: f32, was: f32) -> f32 {
    if now.is_finite() && was.is_finite() && now > 0.0 && was > 0.0 && now != was {
        now / was
    } else {
        1.0
    }
}

/// Where a copy sits: maps a frame of the original to the slide.
#[derive(Debug, Clone, Copy)]
struct Fit {
    home: Rect,
    here: Rect,
}

impl Fit {
    fn apply(self, frame: Rect) -> Rect {
        let sx = scale(self.here.w, self.home.w);
        let sy = scale(self.here.h, self.home.h);
        Rect {
            x: self.here.x + (frame.x - self.home.x) * sx,
            y: self.here.y + (frame.y - self.home.y) * sy,
            w: frame.w * sx,
            h: frame.h * sy,
        }
    }

    fn places(self, frame: Rect, here: Rect) -> bool {
        let put = self.apply(frame);
        [
            (put.x, here.x),
            (put.y, here.y),
            (put.w, here.w),
            (put.h, here.h),
        ]
        .iter()
        .all(|(a, b)| (a - b).abs() <= 0.5)
    }

    /// The placement most parts agree on, so a part the author moved inside the copy does not
    /// speak for the rest.
    fn of(pairs: &[(Rect, Rect)]) -> Option<Self> {
        let mut best: Option<(usize, Self)> = None;
        // Enough parts to outvote the moved ones, and still quick on a large component.
        for (home, here) in pairs.iter().take(32) {
            let fit = Self {
                home: *home,
                here: *here,
            };
            let votes = pairs.iter().filter(|(a, b)| fit.places(*a, *b)).count();
            if votes == pairs.len() {
                return Some(fit);
            }
            if best.is_none_or(|(most, _)| votes > most) {
                best = Some((votes, fit));
            }
        }
        best.map(|(_, fit)| fit)
    }
}

/// Bring one part from `old` to `new`. `keep_frame`: the command already moved the copies
/// itself (it resized every slide).
fn merge_object(old: &Object, new: &Object, mine: &Object, keep_frame: bool) -> Object {
    let target = if keep_frame || old.frame == new.frame {
        mine.frame
    } else {
        Fit {
            home: old.frame,
            here: mine.frame,
        }
        .apply(new.frame)
    };
    let (Some(o), Some(n), Some(m)) = (frameless(old), frameless(new), at_home(mine, old.frame))
    else {
        return mine.clone();
    };
    // States hold frames of their own, in the original's space on both sides.
    settle(merge(&o, &n, &m), new.frame, target).unwrap_or_else(|| mine.clone())
}

// ---------------------------------------------------------------- slides

type Owner<'a> = (
    &'a mut Vec<Object>,
    &'a mut Vec<Group>,
    &'a mut Vec<Trigger>,
);

/// The lists of the base layer, or of `layer`.
fn owner_mut<'a>(slide: &'a mut Slide, layer: Option<&str>) -> Option<Owner<'a>> {
    match layer {
        None => Some((&mut slide.objects, &mut slide.groups, &mut slide.triggers)),
        Some(id) => {
            let layer = slide.layers.iter_mut().find(|l| l.id == id)?;
            Some((&mut layer.objects, &mut layer.groups, &mut layer.triggers))
        }
    }
}

fn is_part(o: &Object, copy: &ComponentCopy, id: &str) -> bool {
    !id.is_empty() && o.id == id && o.group.as_deref() == Some(copy.group.as_str())
}

/// Every id in use on a slide: objects, layers and groups with or without a record.
fn used_ids(slide: &Slide) -> BTreeSet<String> {
    let objects = || {
        slide
            .objects
            .iter()
            .chain(slide.layers.iter().flat_map(|l| l.objects.iter()))
    };
    slide
        .local_ids()
        .chain(objects().filter_map(|o| o.group.as_deref()))
        .chain(objects().filter_map(|o| o.former_group.as_deref()))
        .map(str::to_owned)
        .collect()
}

/// `id` itself, else `{id}_2`, `{id}_3`…: the first not taken, within the 128-character limit.
fn fresh_part_id(id: &str, taken: &BTreeSet<String>) -> String {
    if !taken.contains(id) {
        return id.to_owned();
    }
    (2u64..)
        .map(|n| {
            let suffix = format!("_{n}");
            let keep = 128usize.saturating_sub(suffix.len());
            id.chars().take(keep).collect::<String>() + &suffix
        })
        .find(|c| !taken.contains(c))
        .unwrap_or_else(|| id.to_owned())
}

/// Give every object of `component` that `copy` does not know an id on the slide. Returns
/// those parts.
fn name_new_parts(
    copy: &mut ComponentCopy,
    component: &Slide,
    taken: &mut BTreeSet<String>,
) -> BTreeSet<String> {
    let mut added = BTreeSet::new();
    for o in &component.objects {
        if !copy.parts.contains_key(&o.id) {
            let id = fresh_part_id(&o.id, taken);
            taken.insert(id.clone());
            copy.parts.insert(o.id.clone(), id);
            added.insert(o.id.clone());
        }
    }
    added
}

/// Drop links to objects this copy no longer has.
fn drop_missing_links(o: &mut Object, present: &BTreeSet<String>) {
    if let Some(drag) = &mut o.drag {
        drag.targets.retain(|t| present.contains(t));
    }
    if o.panel.as_ref().is_some_and(|p| !present.contains(p)) {
        o.panel = None;
    }
    match &mut o.kind {
        ObjectKind::Path { path } => {
            for glue in [&mut path.start_glue, &mut path.end_glue] {
                if glue.as_ref().is_some_and(|g| !present.contains(&g.object)) {
                    *glue = None;
                }
            }
        }
        ObjectKind::Spotlight { targets, .. } => targets.retain(|t| !t.is_empty()),
        _ => {}
    }
}

/// Drop everything on `slide` that names an object in `gone`: triggers, drop targets, glue,
/// spotlight targets and the layers' own lists.
fn forget_objects(slide: &mut Slide, gone: &BTreeSet<String>) {
    let keeps = |t: &Trigger| {
        let mut refs = BTreeSet::new();
        collect_trigger_refs(t, &mut refs);
        !refs.iter().any(|r| gone.contains(*r))
    };
    slide.triggers.retain(keeps);
    for layer in &mut slide.layers {
        layer.triggers.retain(keeps);
        layer.hidden_base_objects.retain(|id| !gone.contains(id));
        for label in [&mut layer.dialog_label, &mut layer.dialog_description] {
            label.take_if(|id| gone.contains(&*id));
        }
    }
    for o in slide
        .objects
        .iter_mut()
        .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
    {
        if let Some(drag) = &mut o.drag {
            drag.targets.retain(|t| !gone.contains(t));
        }
        match &mut o.kind {
            ObjectKind::Path { path } => {
                for glue in [&mut path.start_glue, &mut path.end_glue] {
                    glue.take_if(|g| gone.contains(&g.object));
                }
            }
            ObjectKind::Spotlight { targets, .. } => targets.retain(|t| !gone.contains(t)),
            _ => {}
        }
    }
}

fn names_only(trigger: &Trigger, present: &BTreeSet<String>) -> bool {
    let mut refs = BTreeSet::new();
    collect_trigger_refs(trigger, &mut refs);
    refs.iter().all(|r| present.contains(*r))
}

/// Bring a copy's triggers from `old` to `new`. One the author edited or deleted on the slide
/// is a difference and stays as it is.
fn sync_triggers(
    owner: &mut Vec<Trigger>,
    old: &[Trigger],
    new: &[Trigger],
    present: &BTreeSet<String>,
) {
    if old == new {
        return;
    }
    // A course-wide command (a renamed variable) already updated both sides.
    let mut used = vec![false; owner.len()];
    let mut claim = |wanted: &[&Trigger]| -> Option<usize> {
        let at = owner
            .iter()
            .enumerate()
            .position(|(i, t)| used.get(i) == Some(&false) && wanted.contains(&t))?;
        if let Some(slot) = used.get_mut(at) {
            *slot = true;
        }
        Some(at)
    };
    let same_len = old.len() == new.len();
    let places: Vec<Option<usize>> = old
        .iter()
        .enumerate()
        .map(|(i, t)| match new.get(i).filter(|_| same_len) {
            Some(n) => claim(&[t, n]),
            None => claim(&[t]),
        })
        .collect();
    let mut matched = vec![false; old.len()];
    let mut from: Vec<Option<usize>> = new
        .iter()
        .map(|n| {
            let i = old
                .iter()
                .enumerate()
                .position(|(i, o)| matched.get(i) == Some(&false) && o == n)?;
            if let Some(slot) = matched.get_mut(i) {
                *slot = true;
            }
            Some(i)
        })
        .collect();
    if same_len {
        for (i, slot) in from.iter_mut().enumerate() {
            if slot.is_none()
                && let Some(free) = matched.get_mut(i)
                && !*free
            {
                *free = true;
                *slot = Some(i);
            }
        }
    }
    let mut out: Vec<Option<Trigger>> = owner.drain(..).map(Some).collect();
    let mut inserts: BTreeMap<usize, Vec<Trigger>> = BTreeMap::new();
    let mut after = places
        .iter()
        .flatten()
        .max()
        .map_or(out.len(), |i| i.saturating_add(1));
    for (n, source) in new.iter().zip(&from) {
        match source.map(|i| places.get(i).copied().flatten()) {
            Some(Some(at)) => {
                if let Some(slot) = out.get_mut(at)
                    && names_only(n, present)
                {
                    *slot = Some(n.clone());
                }
                after = at.saturating_add(1);
            }
            // The author changed or deleted this one on the slide.
            Some(None) => {}
            None => {
                if names_only(n, present) {
                    inserts.entry(after).or_default().push(n.clone());
                }
            }
        }
    }
    for (i, place) in places.iter().enumerate() {
        if matched.get(i) == Some(&false)
            && let Some(slot) = place.and_then(|at| out.get_mut(at))
        {
            *slot = None;
        }
    }
    let end = out.len();
    for (i, slot) in out.into_iter().enumerate() {
        owner.extend(inserts.remove(&i).into_iter().flatten());
        owner.extend(slot);
    }
    owner.extend(inserts.remove(&end).into_iter().flatten());
}

/// Put the copy's objects in the original's order, in the places they already take between
/// the slide's other objects, and add the new ones beside their neighbours.
fn order_and_insert(
    objects: &mut Vec<Object>,
    copy: &ComponentCopy,
    order: &[String],
    mut added: BTreeMap<String, Object>,
) {
    let slots: Vec<usize> = objects
        .iter()
        .enumerate()
        .filter(|(_, o)| order.iter().any(|id| is_part(o, copy, id)))
        .map(|(i, _)| i)
        .collect();
    let mut parts: BTreeMap<String, Object> = slots
        .iter()
        .filter_map(|i| objects.get(*i))
        .map(|o| (o.id.clone(), o.clone()))
        .collect();
    let sorted: Vec<Object> = order.iter().filter_map(|id| parts.remove(id)).collect();
    for (slot, o) in slots.iter().zip(sorted) {
        if let Some(place) = objects.get_mut(*slot) {
            *place = o;
        }
    }
    let mut below: Option<String> = None;
    for id in order {
        if let Some(o) = added.remove(id) {
            let at = match &below {
                Some(prev) => objects
                    .iter()
                    .position(|o| o.id == *prev)
                    .map(|i| i.saturating_add(1)),
                None => objects
                    .iter()
                    .position(|o| order.iter().any(|id| is_part(o, copy, id))),
            };
            objects.insert(at.unwrap_or(objects.len()).min(objects.len()), o);
            below = Some(id.clone());
        } else if objects.iter().any(|o| is_part(o, copy, id)) {
            below = Some(id.clone());
        }
    }
}

/// Bring the copy at `index` from `old` to `new`.
fn sync_copy(slide: &mut Slide, index: usize, old: &Slide, new: &Slide, keep_frames: bool) {
    let Some(mut copy) = slide.component_copies.get(index).cloned() else {
        return;
    };
    let Some(layer) = slide.component_copy_layer(&copy) else {
        return;
    };
    let before = expand(old, &copy, layer.as_deref());
    let mut taken = used_ids(slide);
    let added = name_new_parts(&mut copy, new, &mut taken);
    let after = expand(new, &copy, layer.as_deref());
    let order: Vec<String> = after.objects.iter().map(|(_, o)| o.id.clone()).collect();
    let gone: BTreeSet<String> = copy
        .parts
        .keys()
        .filter(|id| !new.objects.iter().any(|o| o.id == **id))
        .cloned()
        .collect();
    let Some((objects, groups, _)) = owner_mut(slide, layer.as_deref()) else {
        return;
    };
    let pairs: Vec<(Rect, Rect)> = before
        .objects
        .iter()
        .filter_map(|(_, o)| {
            let mine = objects.iter().find(|m| is_part(m, &copy, &o.id))?;
            Some((o.frame, mine.frame))
        })
        .collect();
    let fit = Fit::of(&pairs);
    for (source, n) in &after.objects {
        let Some(mine) = objects.iter_mut().find(|m| is_part(m, &copy, &n.id)) else {
            continue;
        };
        if let Some((_, o)) = before.objects.iter().find(|(id, _)| id == source)
            && o != n
        {
            *mine = merge_object(o, n, mine, keep_frames);
        }
    }
    objects.retain(|m| {
        !gone
            .iter()
            .any(|id| copy.parts.get(id).is_some_and(|id| is_part(m, &copy, id)))
    });
    let fresh: BTreeMap<String, Object> = after
        .objects
        .iter()
        .filter(|(source, _)| added.contains(source))
        .map(|(_, o)| {
            let mut o = o.clone();
            if let Some(fit) = fit {
                let frame = fit.apply(o.frame);
                o.set_frame_moving_states(frame);
            }
            (o.id.clone(), o)
        })
        .collect();
    order_and_insert(objects, &copy, &order, fresh);
    sync_group(
        groups,
        &copy.group,
        before.group.as_ref(),
        after.group.as_ref(),
    );
    let present = used_ids(slide);
    if let Some((objects, _, triggers)) = owner_mut(slide, layer.as_deref()) {
        for o in objects
            .iter_mut()
            .filter(|o| o.group.as_deref() == Some(copy.group.as_str()))
        {
            drop_missing_links(o, &present);
        }
        sync_triggers(triggers, &before.triggers, &after.triggers, &present);
    }
    let left: BTreeSet<String> = gone
        .iter()
        .filter_map(|id| copy.parts.get(id))
        .filter(|id| !id.is_empty() && !present.contains(*id))
        .cloned()
        .collect();
    if !left.is_empty() {
        forget_objects(slide, &left);
    }
    copy.parts.retain(|source, _| !gone.contains(source));
    if let Some(slot) = slide.component_copies.get_mut(index) {
        *slot = copy;
    }
}

fn sync_group(groups: &mut Vec<Group>, id: &str, old: Option<&Group>, new: Option<&Group>) {
    if old == new {
        return;
    }
    let at = groups.iter().position(|g| g.id == id);
    let mine = at.and_then(|i| groups.get(i));
    let merged = if mine == old {
        new.cloned()
    } else {
        let value = |g: Option<&Group>| g.and_then(|g| serde_json::to_value(g).ok());
        merge_slot(
            value(old).as_ref(),
            value(new).as_ref(),
            value(mine).as_ref(),
        )
        .and_then(|v| serde_json::from_value(v).ok())
    };
    match (at, merged) {
        (Some(i), Some(g)) => {
            if let Some(slot) = groups.get_mut(i) {
                *slot = g;
            }
        }
        (Some(i), None) => {
            groups.remove(i);
        }
        (None, Some(g)) => groups.push(g),
        (None, None) => {}
    }
}

impl Slide {
    /// The layer that holds `copy`'s objects (`Some(None)` = the base layer), or `None` when
    /// the slide has none of them.
    #[must_use]
    pub fn component_copy_layer(&self, copy: &ComponentCopy) -> Option<Option<String>> {
        let holds = |objects: &[Object]| {
            objects
                .iter()
                .any(|o| copy.parts.values().any(|id| is_part(o, copy, id)))
        };
        if holds(&self.objects) {
            return Some(None);
        }
        self.layers
            .iter()
            .find(|l| holds(&l.objects))
            .map(|l| Some(l.id.clone()))
    }

    /// The copy `object` is a part of.
    #[must_use]
    pub fn component_copy_of(&self, object: &str) -> Option<&ComponentCopy> {
        if self.component_copies.is_empty() {
            return None;
        }
        let group = self.object(object)?.0.group.as_deref()?;
        self.component_copies
            .iter()
            .find(|c| c.group == group && c.source_of(object).is_some())
    }

    /// Forget copies with no object left (deleted, ungrouped or moved into another group),
    /// and mark the parts a copy lost, so an id reused later is not taken for one.
    pub fn prune_component_copies(&mut self) {
        if self.component_copies.is_empty() {
            return;
        }
        let mut copies = std::mem::take(&mut self.component_copies);
        let mut seen = BTreeSet::new();
        copies.retain_mut(|copy| {
            for id in copy.parts.values_mut() {
                let here = !id.is_empty()
                    && self
                        .object(id)
                        .is_some_and(|(o, _)| o.group.as_deref() == Some(copy.group.as_str()));
                if !here {
                    id.clear();
                }
            }
            copy.parts.values().any(|id| !id.is_empty()) && seen.insert(copy.group.clone())
        });
        self.component_copies = copies;
    }

    /// The copies `chosen` holds whole: every part the copy still has.
    #[must_use]
    pub fn whole_component_copies(&self, chosen: &BTreeSet<&str>) -> Vec<ComponentCopy> {
        self.component_copies
            .iter()
            .filter(|copy| {
                copy.parts.values().any(|id| !id.is_empty())
                    && copy
                        .parts
                        .values()
                        .all(|id| id.is_empty() || chosen.contains(id.as_str()))
            })
            .cloned()
            .collect()
    }

    /// Records for copies duplicated or pasted here, given what the new groups and objects
    /// are called. A part that was not copied along counts as deleted from the new copy.
    /// Call it with the new objects already on the slide.
    pub fn add_component_copies(
        &mut self,
        copies: &[ComponentCopy],
        groups: &BTreeMap<String, String>,
        objects: &BTreeMap<String, String>,
    ) {
        for copy in copies {
            let Some(group) = groups.get(&copy.group) else {
                continue;
            };
            let parts: BTreeMap<String, String> = copy
                .parts
                .iter()
                .map(|(source, id)| (source.clone(), objects.get(id).cloned().unwrap_or_default()))
                .collect();
            if parts.values().all(String::is_empty) {
                continue;
            }
            // The new copy gets button sets of its own.
            let suffix = format!("-{}", copy.group);
            for o in self
                .objects
                .iter_mut()
                .chain(self.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
                .filter(|o| o.group.as_deref() == Some(group.as_str()))
            {
                if let Some(set) = &mut o.button_set
                    && let Some(name) = set.strip_suffix(suffix.as_str())
                {
                    *set = copy_button_set(name, group);
                }
            }
            self.component_copies.push(ComponentCopy {
                group: group.clone(),
                component: copy.component.clone(),
                parts,
            });
        }
    }
}

// ---------------------------------------------------------------- course

impl Course {
    /// A component by id.
    #[must_use]
    pub fn component(&self, id: &str) -> Option<&Slide> {
        self.components.iter().find(|c| c.id == id)
    }

    /// Every slide-like record that can hold a copy: scene and bank slides, masters,
    /// templates, feedback layouts and components.
    pub fn slides_with_copies(&self) -> impl Iterator<Item = &Slide> {
        self.slides()
            .chain(self.banks.iter().flat_map(|b| b.slides.iter()))
            .chain(&self.masters)
            .chain(&self.templates)
            .chain(self.feedback_layouts.as_ref())
            .chain(&self.components)
    }

    /// Mutable counterpart to [`Course::slides_with_copies`].
    pub fn slides_with_copies_mut(&mut self) -> impl Iterator<Item = &mut Slide> {
        self.scenes
            .iter_mut()
            .flat_map(|s| s.slides.iter_mut())
            .chain(self.banks.iter_mut().flat_map(|b| b.slides.iter_mut()))
            .chain(&mut self.masters)
            .chain(&mut self.templates)
            .chain(self.feedback_layouts.as_mut())
            .chain(&mut self.components)
    }

    /// Whether the course holds components or copies that remember one.
    #[must_use]
    pub fn has_component_data(&self) -> bool {
        !self.components.is_empty()
            || self
                .slides_with_copies()
                .any(|s| !s.component_copies.is_empty())
    }

    /// Forget the components and which groups are copies, as publishing does: what is left
    /// draws and plays the same.
    pub fn drop_components(&mut self) {
        self.components.clear();
        for slide in self.slides_with_copies_mut() {
            slide.component_copies.clear();
        }
    }

    /// The slides holding a copy of `component`, with how many each holds.
    #[must_use]
    pub fn component_uses(&self, component: &str) -> Vec<(&Slide, usize)> {
        self.slides_with_copies()
            .filter_map(|slide| {
                let n = slide
                    .component_copies
                    .iter()
                    .filter(|c| c.component == component)
                    .count();
                (n > 0).then_some((slide, n))
            })
            .collect()
    }

    /// Whether `component` is `other`, or holds a copy of it directly or through others.
    #[must_use]
    pub fn component_contains(&self, component: &str, other: &str) -> bool {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        let mut pending = vec![component];
        while let Some(id) = pending.pop() {
            if id == other {
                return true;
            }
            if seen.insert(id)
                && let Some(c) = self.component(id)
            {
                pending.extend(c.component_copies.iter().map(|c| c.component.as_str()));
            }
        }
        false
    }

    /// Whether `component` holds a copy of itself, directly or through others.
    #[must_use]
    pub fn component_loops(&self, component: &str) -> bool {
        self.component(component).is_some_and(|c| {
            c.component_copies
                .iter()
                .any(|copy| self.component_contains(&copy.component, component))
        })
    }

    /// Component ids, each after the components it holds. One that contains itself (a file
    /// edited by hand; validation refuses it) still appears once.
    fn components_inner_first(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for root in &self.components {
            let mut stack = vec![(root.id.as_str(), false)];
            while let Some((id, done)) = stack.pop() {
                if done {
                    out.push(id.to_owned());
                } else if seen.insert(id)
                    && let Some(c) = self.component(id)
                {
                    stack.push((id, true));
                    stack.extend(
                        c.component_copies
                            .iter()
                            .map(|copy| (copy.component.as_str(), false)),
                    );
                }
            }
        }
        out
    }

    fn component_copy_objects(&self) -> usize {
        self.slides_with_copies()
            .flat_map(|s| s.component_copies.iter())
            .map(|c| c.parts.len())
            .fold(0, usize::saturating_add)
    }

    /// Bring every copy up to date with the components edited since `before`. Inner
    /// components go first, so an edit reaches the copies of the components that hold them.
    /// `keep_frames`: the edit resized every slide, copies included. Returns the ids of the
    /// slides whose copies followed.
    ///
    /// # Errors
    /// [`ComponentError::TooLarge`]; the course is then half done and the caller restores it.
    pub fn sync_components(
        &mut self,
        before: &[Slide],
        keep_frames: bool,
    ) -> Result<Vec<String>, ComponentError> {
        if self.components.is_empty() || self.components == before {
            return Ok(Vec::new());
        }
        let mut changed: BTreeSet<String> = BTreeSet::new();
        for id in self.components_inner_first() {
            let Some(old) = before.iter().find(|c| c.id == id) else {
                continue;
            };
            let Some(new) = self.component(&id).cloned() else {
                continue;
            };
            if old.objects == new.objects
                && old.triggers == new.triggers
                && old.groups == new.groups
            {
                continue;
            }
            for slide in self.slides_with_copies_mut().filter(|s| s.id != id) {
                for index in 0..slide.component_copies.len() {
                    if slide
                        .component_copies
                        .get(index)
                        .is_some_and(|c| c.component == id)
                    {
                        sync_copy(slide, index, old, &new, keep_frames);
                        changed.insert(slide.id.clone());
                    }
                }
            }
            if self.component_copy_objects() > MAX_COMPONENT_COPY_OBJECTS {
                return Err(ComponentError::TooLarge);
            }
        }
        for slide in self.slides_with_copies_mut() {
            if changed.contains(&slide.id) {
                slide.prune_component_copies();
            }
        }
        Ok(changed.into_iter().collect())
    }

    /// Put a copy of `component` on a slide as group `group`, moved by `(dx, dy)` from where
    /// the original's objects are. `reserved` ids are not handed out. Returns the ids of the
    /// new objects, bottom to top.
    ///
    /// # Errors
    /// [`ComponentError`]; the course is then unchanged.
    pub fn place_component(
        &mut self,
        component: &str,
        slide_id: &str,
        layer: Option<&str>,
        group: &str,
        (dx, dy): (f32, f32),
        reserved: &BTreeSet<String>,
    ) -> Result<Vec<String>, ComponentError> {
        let source = self
            .component(component)
            .cloned()
            .ok_or(ComponentError::NotFound)?;
        if self.component(slide_id).is_some() && self.component_contains(component, slide_id) {
            return Err(ComponentError::Loop);
        }
        if self
            .component_copy_objects()
            .saturating_add(source.objects.len())
            > MAX_COMPONENT_COPY_OBJECTS
        {
            return Err(ComponentError::TooLarge);
        }
        let slide = self.slide_mut(slide_id).ok_or(ComponentError::NotFound)?;
        let mut taken = used_ids(slide);
        taken.extend(reserved.iter().cloned());
        taken.insert(group.to_owned());
        let mut copy = ComponentCopy {
            group: group.to_owned(),
            component: component.to_owned(),
            parts: BTreeMap::new(),
        };
        name_new_parts(&mut copy, &source, &mut taken);
        let content = expand(&source, &copy, layer);
        let (objects, groups, triggers) =
            owner_mut(slide, layer).ok_or(ComponentError::NotFound)?;
        let mut ids = Vec::with_capacity(content.objects.len());
        for (_, mut o) in content.objects {
            let mut frame = o.frame;
            frame.x += dx;
            frame.y += dy;
            o.set_frame_moving_states(frame);
            ids.push(o.id.clone());
            objects.push(o);
        }
        groups.extend(content.group);
        triggers.extend(content.triggers);
        slide.component_copies.push(copy);
        Ok(ids)
    }

    /// The original for a component made of `members`, objects of one layer of `slide`, in
    /// their z order. It takes the triggers that work on those objects alone; one that also
    /// names something else stays behind, as do links to other objects.
    #[must_use]
    pub fn component_from(
        &self,
        slide: &Slide,
        members: &BTreeSet<String>,
        id: &str,
        title: &str,
    ) -> Option<Slide> {
        let first = members.iter().next()?;
        let layer = slide.object(first)?.1.map(str::to_owned);
        let (objects, groups, triggers, duration_ms) = match layer.as_deref() {
            None => (
                &slide.objects,
                &slide.groups,
                &slide.triggers,
                slide.duration_ms,
            ),
            Some(id) => {
                let layer = slide.layer(id)?;
                (
                    &layer.objects,
                    &layer.groups,
                    &layer.triggers,
                    layer.duration_ms,
                )
            }
        };
        let shared_set = |set: &str| {
            objects
                .iter()
                .any(|o| !members.contains(&o.id) && o.button_set.as_deref() == Some(set))
        };
        let mut out: Slide = serde_json::from_value(serde_json::json!({
            "id": id, "title": title, "duration_ms": duration_ms,
        }))
        .ok()?;
        out.objects = objects
            .iter()
            .filter(|o| members.contains(&o.id))
            .cloned()
            .map(|mut o| {
                o.former_group = None;
                o.place = None;
                o.button_set.take_if(|set| shared_set(set));
                if let ObjectKind::Spotlight { targets, .. } = &mut o.kind {
                    targets.retain(|t| members.contains(t));
                }
                o
            })
            .collect();
        let used: BTreeSet<&str> = out
            .objects
            .iter()
            .filter_map(|o| o.group.as_deref())
            .collect();
        out.groups = groups
            .iter()
            .filter(|g| used.contains(g.id.as_str()))
            .cloned()
            .collect();
        if whole_group(&out).is_none() {
            // A copy is one group: a button made of some of its objects cannot live in it.
            out.groups.clear();
        }
        let mut present = members.clone();
        present.extend(out.groups.iter().map(|g| g.id.clone()));
        for o in &mut out.objects {
            drop_missing_links(o, &present);
        }
        out.component_copies = slide
            .component_copies
            .iter()
            .filter(|copy| {
                copy.parts
                    .values()
                    .any(|id| out.object(id).is_some_and(|(o, _)| is_part(o, copy, id)))
            })
            .cloned()
            .collect();
        let taken: Vec<Trigger> = triggers
            .iter()
            .filter(|t| {
                let mut refs = BTreeSet::new();
                collect_trigger_refs(t, &mut refs);
                !refs.is_empty() && refs.iter().all(|r| present.contains(*r))
            })
            .cloned()
            .map(|mut t| {
                if let Event::TimelineStarts { layer: slot }
                | Event::TimelineEnds { layer: slot }
                | Event::TimelineReaches { layer: slot, .. } = &mut t.when
                    && *slot == layer
                {
                    *slot = None;
                }
                t
            })
            .collect();
        // A trigger that needs the slide's layers, cue points or question stays on the slide.
        out.triggers = taken
            .into_iter()
            .filter(|t| self.validate_trigger_errors(&out, None, t, false).is_none())
            .collect();
        Some(out)
    }

    /// Record that group `group` on a slide is a copy of `component`, whose parts have the
    /// ids of the group's objects: the group the component was made from.
    pub fn follow_component(&mut self, slide_id: &str, group: &str, component: &str) -> bool {
        let Some(source) = self.component(component).cloned() else {
            return false;
        };
        let Some(slide) = self.slide_mut(slide_id) else {
            return false;
        };
        let copy = ComponentCopy {
            group: group.to_owned(),
            component: component.to_owned(),
            parts: source
                .objects
                .iter()
                .map(|o| (o.id.clone(), o.id.clone()))
                .collect(),
        };
        let Some(layer) = slide.component_copy_layer(&copy) else {
            return false;
        };
        let sets: BTreeMap<String, Option<String>> = expand(&source, &copy, layer.as_deref())
            .objects
            .into_iter()
            .map(|(_, o)| (o.id, o.button_set))
            .collect();
        for o in slide
            .objects
            .iter_mut()
            .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
        {
            if let Some(Some(set)) = sets.get(&o.id) {
                o.button_set = Some(set.clone());
            }
        }
        slide.component_copies.retain(|c| c.group != group);
        slide.component_copies.push(copy);
        true
    }

    /// The component's version of `object` and the placement of the copy it is part of.
    fn component_part(&self, slide: &Slide, object: &str) -> Option<(Object, Option<Fit>)> {
        let copy = slide.component_copy_of(object)?;
        let component = self.component(&copy.component)?;
        let layer = slide.component_copy_layer(copy)?;
        let content = expand(component, copy, layer.as_deref());
        let pairs: Vec<(Rect, Rect)> = content
            .objects
            .iter()
            .filter_map(|(_, o)| {
                let (mine, _) = slide.object(&o.id)?;
                is_part(mine, copy, &o.id).then_some((o.frame, mine.frame))
            })
            .collect();
        let source = content.objects.into_iter().find(|(_, o)| o.id == object)?.1;
        Some((source, Fit::of(&pairs)))
    }

    /// What `object`, a part of a copy on `slide`, has of its own. Empty when it is the same
    /// as the component, or is no part of one.
    #[must_use]
    pub fn component_differences(&self, slide: &Slide, object: &str) -> Vec<ComponentAspect> {
        let Some((source, fit)) = self.component_part(slide, object) else {
            return Vec::new();
        };
        let Some((mine, _)) = slide.object(object) else {
            return Vec::new();
        };
        let mut found = BTreeSet::new();
        if fit.is_some_and(|fit| !fit.places(source.frame, mine.frame)) {
            found.insert(ComponentAspect::Other);
        }
        if let (Some(theirs), Some(own)) = (frameless(&source), at_home(mine, source.frame)) {
            let (Some(theirs), Some(own)) = (theirs.as_object(), own.as_object()) else {
                return Vec::new();
            };
            for key in theirs.keys().chain(own.keys()) {
                if let Some(aspect) = ComponentAspect::of_field(key)
                    && !same_slot(theirs.get(key), own.get(key))
                {
                    found.insert(aspect);
                }
            }
            if let (Some(theirs), Some(own)) = (
                theirs.get("kind").and_then(Json::as_object),
                own.get("kind").and_then(Json::as_object),
            ) {
                for key in theirs.keys().chain(own.keys()) {
                    if !same_slot(theirs.get(key), own.get(key)) {
                        found.insert(ComponentAspect::of_kind_field(key));
                    }
                }
            }
        }
        found.into_iter().collect()
    }

    /// Make `object` the same as the component again in `aspects`.
    fn reset_component_part(
        &mut self,
        slide_id: &str,
        object: &str,
        aspects: &[ComponentAspect],
    ) -> bool {
        let Some(slide) = self.slide(slide_id) else {
            return false;
        };
        let Some((source, fit)) = self.component_part(slide, object) else {
            return false;
        };
        let Some((mine, _)) = slide.object(object) else {
            return false;
        };
        let (Some(theirs), Some(mut own)) = (frameless(&source), at_home(mine, source.frame))
        else {
            return false;
        };
        let (Some(from), Some(to)) = (theirs.as_object(), own.as_object_mut()) else {
            return false;
        };
        let keys: BTreeSet<String> = from.keys().chain(to.keys()).cloned().collect();
        for key in &keys {
            if ComponentAspect::of_field(key).is_some_and(|a| aspects.contains(&a)) {
                match from.get(key) {
                    Some(value) => to.insert(key.clone(), value.clone()),
                    None => to.remove(key),
                };
            }
        }
        let all = ComponentAspect::ALL.iter().all(|a| aspects.contains(a));
        let kind = |map: &serde_json::Map<String, Json>| {
            map.get("kind")
                .and_then(|k| k.get("type"))
                .and_then(Json::as_str)
                .map(str::to_owned)
        };
        if all || kind(from) != kind(to) {
            // Turned into another kind of object: no field stands for a field of the other.
            if let Some(value) = from.get("kind") {
                to.insert("kind".to_owned(), value.clone());
            }
        } else if let (Some(from), Some(to)) = (
            from.get("kind").and_then(Json::as_object),
            to.get_mut("kind").and_then(Json::as_object_mut),
        ) {
            let keys: BTreeSet<String> = from.keys().chain(to.keys()).cloned().collect();
            for key in &keys {
                if aspects.contains(&ComponentAspect::of_kind_field(key)) {
                    match from.get(key) {
                        Some(value) => to.insert(key.clone(), value.clone()),
                        None => to.remove(key),
                    };
                }
            }
        }
        let target = match fit {
            Some(fit) if aspects.contains(&ComponentAspect::Other) => fit.apply(source.frame),
            _ => mine.frame,
        };
        let Some(mut reset) = settle(own, source.frame, target) else {
            return false;
        };
        let present = used_ids(slide);
        drop_missing_links(&mut reset, &present);
        let Some(slide) = self.slide_mut(slide_id) else {
            return false;
        };
        for o in slide
            .objects
            .iter_mut()
            .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
        {
            if o.id == object && *o != reset {
                *o = reset;
                return true;
            }
        }
        false
    }

    /// Make a copy the same as its component again in `aspects`: `object` alone, or every
    /// part of `group`. With every aspect and no object, parts and triggers deleted from the
    /// copy come back too. Returns whether anything changed.
    pub fn reset_component_copy(
        &mut self,
        slide_id: &str,
        group: &str,
        object: Option<&str>,
        aspects: &[ComponentAspect],
    ) -> bool {
        let Some(slide) = self.slide(slide_id) else {
            return false;
        };
        let Some(index) = slide.component_copies.iter().position(|c| c.group == group) else {
            return false;
        };
        let Some(copy) = slide.component_copies.get(index).cloned() else {
            return false;
        };
        let ids: Vec<String> = match object {
            Some(id) => vec![id.to_owned()],
            None => copy
                .parts
                .values()
                .filter(|id| !id.is_empty())
                .cloned()
                .collect(),
        };
        let mut changed = false;
        if object.is_none() && ComponentAspect::ALL.iter().all(|a| aspects.contains(a)) {
            changed |= self.restore_component_copy(slide_id, index);
        }
        for id in ids {
            changed |= self.reset_component_part(slide_id, &id, aspects);
        }
        changed
    }

    /// Put back the parts, triggers and group settings a copy lost.
    fn restore_component_copy(&mut self, slide_id: &str, index: usize) -> bool {
        let Some(slide) = self.slide(slide_id) else {
            return false;
        };
        let Some(mut copy) = slide.component_copies.get(index).cloned() else {
            return false;
        };
        let (Some(component), Some(layer)) = (
            self.component(&copy.component).cloned(),
            slide.component_copy_layer(&copy),
        ) else {
            return false;
        };
        let mut taken = used_ids(slide);
        copy.parts.retain(|_, id| !id.is_empty());
        let added = name_new_parts(&mut copy, &component, &mut taken);
        let content = expand(&component, &copy, layer.as_deref());
        let order: Vec<String> = content.objects.iter().map(|(_, o)| o.id.clone()).collect();
        let Some(slide) = self.slide_mut(slide_id) else {
            return false;
        };
        let was = slide.clone();
        let Some((objects, groups, triggers)) = owner_mut(slide, layer.as_deref()) else {
            return false;
        };
        let pairs: Vec<(Rect, Rect)> = content
            .objects
            .iter()
            .filter_map(|(_, o)| {
                let mine = objects.iter().find(|m| is_part(m, &copy, &o.id))?;
                Some((o.frame, mine.frame))
            })
            .collect();
        let fit = Fit::of(&pairs);
        let fresh: BTreeMap<String, Object> = content
            .objects
            .into_iter()
            .filter(|(source, _)| added.contains(source))
            .map(|(_, mut o)| {
                if let Some(fit) = fit {
                    let frame = fit.apply(o.frame);
                    o.set_frame_moving_states(frame);
                }
                (o.id.clone(), o)
            })
            .collect();
        order_and_insert(objects, &copy, &order, fresh);
        groups.retain(|g| g.id != copy.group);
        groups.extend(content.group);
        for trigger in content.triggers {
            if !triggers.contains(&trigger) {
                triggers.push(trigger);
            }
        }
        if let Some(slot) = slide.component_copies.get_mut(index) {
            *slot = copy;
        }
        *slide != was
    }
}
