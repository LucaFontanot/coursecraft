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

use super::masters_play::{
    collect_condition, collect_trigger_refs, rename_object, rename_trigger_refs,
};
use crate::{
    Action, BUILTIN_STATES, BUTTON_SET_MAX_NAME, Condition, Course, Event, Group, Object,
    ObjectKind, Rect, Slide, Trigger, is_auto_builtin_state, timer_remaining_variable,
};

/// Most components one course holds.
pub const MAX_COMPONENTS: usize = 500;
/// Most objects one component holds.
pub const MAX_COMPONENT_OBJECTS: usize = 500;
/// Most objects all the copies in one course hold together.
pub const MAX_COMPONENT_COPY_OBJECTS: usize = 20_000;
/// Most triggers of components all the copies in one course hold together.
pub const MAX_COMPONENT_COPY_TRIGGERS: usize = 20_000;

/// What copies hold: their parts, deleted ones included, and their links to the triggers of
/// their components.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CopyTotals {
    /// Bounded by [`MAX_COMPONENT_COPY_OBJECTS`].
    pub objects: usize,
    /// Bounded by [`MAX_COMPONENT_COPY_TRIGGERS`].
    pub triggers: usize,
}

impl CopyTotals {
    /// What one copy holds.
    #[must_use]
    pub fn of_copy(copy: &ComponentCopy) -> Self {
        Self {
            objects: copy.parts.len(),
            triggers: copy.triggers.len(),
        }
    }

    /// What a copy holds once it is up to date with `component`.
    #[must_use]
    pub fn of_component(component: &Slide) -> Self {
        Self {
            objects: component.objects.len(),
            triggers: component.triggers.len(),
        }
    }

    /// This and `other` together.
    #[must_use]
    pub fn plus(self, other: Self) -> Self {
        Self {
            objects: self.objects.saturating_add(other.objects),
            triggers: self.triggers.saturating_add(other.triggers),
        }
    }

    /// This without `other`, which it includes.
    #[must_use]
    pub fn minus(self, other: Self) -> Self {
        Self {
            objects: self.objects.saturating_sub(other.objects),
            triggers: self.triggers.saturating_sub(other.triggers),
        }
    }

    /// Whether this is over a limit and higher than `before`. A course that is over already
    /// can still be edited, only not made larger.
    #[must_use]
    pub fn too_large(self, before: Self) -> bool {
        (self.objects > MAX_COMPONENT_COPY_OBJECTS && self.objects > before.objects)
            || (self.triggers > MAX_COMPONENT_COPY_TRIGGERS && self.triggers > before.triggers)
    }
}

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
    /// For each trigger of the original, in its order, where the copy's own stands in the
    /// trigger list of the slide or layer; `None` when the author deleted it. A list of
    /// another length says nothing: the triggers are then found by comparing them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<Option<usize>>,
    /// Ids, in the original, of the parts the author moved apart from the rest of the copy.
    /// They do not say where the copy stands when the parts disagree.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub moved: BTreeSet<String>,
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
    /// The picture, its description and its crop; the file of a sound or video and the words
    /// a narration was made from.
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
            "src" | "narration" | "alt" | "crop" | "icon" | "poster" => Self::Picture,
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
    /// The copies would hold more than [`MAX_COMPONENT_COPY_OBJECTS`] objects or
    /// [`MAX_COMPONENT_COPY_TRIGGERS`] triggers.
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
                 {MAX_COMPONENT_COPY_OBJECTS} objects or {MAX_COMPONENT_COPY_TRIGGERS} triggers"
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
                if o != m || o != n {
                    return mine.clone();
                }
            }
            let words = ["text", "body"].into_iter().find(|key| {
                let slots = [o.get(*key), n.get(*key), m.get(*key)];
                slots.iter().any(|v| v.is_some_and(Json::is_string))
                    && slots.iter().flatten().all(|v| v.is_string())
            });
            let keys: BTreeSet<&String> = o.keys().chain(n.keys()).chain(m.keys()).collect();
            let mut out = serde_json::Map::new();
            // The colour and the gradient or picture over it are one value.
            let own_fill = FILL_KEYS
                .iter()
                .any(|key| !same_slot(o.get(*key), m.get(*key)));
            for key in keys {
                if words.is_some_and(|words| key == words || key == "runs") {
                    continue;
                }
                if FILL_KEYS.contains(&key.as_str()) {
                    let side = if own_fill { m } else { n };
                    if let Some(value) = side.get(key) {
                        out.insert(key.clone(), value.clone());
                    }
                    continue;
                }
                if key == "narration" {
                    // The words are those of the recording: they stay with the file.
                    let own_file = !same_slot(o.get("src"), m.get("src"));
                    let side = if own_file { m } else { n };
                    if let Some(value) = side.get(key) {
                        out.insert(key.clone(), value.clone());
                    }
                    continue;
                }
                if key == "kind" && turned_into_another(o.get(key), n.get(key), m.get(key)) {
                    // The original is another kind of object now: no field of the old one
                    // stands for a field of the new one.
                    if let Some(value) = n.get(key) {
                        out.insert(key.clone(), value.clone());
                    }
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
        (Json::Array(o), Json::Array(n), Json::Array(m)) => {
            let merged = ["id", "language", "name"].into_iter().find_map(|key| {
                let lists = [by_key(o, key)?, by_key(n, key)?, by_key(m, key)?];
                // An id says which entry it is; a name may have been changed.
                let lists = if key == "name" {
                    under_one_name(lists)
                } else {
                    lists
                };
                merge_named(key, lists)
            });
            if let Some(merged) = merged {
                Json::Array(merged)
            } else if o.len() == n.len() && n.len() == m.len() {
                Json::Array(
                    o.iter()
                        .zip(n)
                        .zip(m)
                        .map(|((o, n), m)| merge(o, n, m))
                        .collect(),
                )
            } else {
                mine.clone()
            }
        }
        _ => mine.clone(),
    }
}

/// The fields that say together what fills a shape.
const FILL_KEYS: [&str; 3] = ["fill", "fill_style", "clear_fill_style"];

/// Whether the original's object changed its kind while the copy's kept it.
fn turned_into_another(old: Option<&Json>, new: Option<&Json>, mine: Option<&Json>) -> bool {
    let kind = |slot: Option<&Json>| {
        slot.and_then(|v| v.get("type"))
            .and_then(Json::as_str)
            .map(str::to_owned)
    };
    let (old, new, mine) = (kind(old), kind(new), kind(mine));
    old.is_some() && old == mine && new.is_some() && new != old
}

/// The entries of a list in order and by their name; `None` when one has no name of its own.
type Named<'a> = (Vec<&'a str>, BTreeMap<&'a str, &'a Json>);

fn by_key<'a>(list: &'a [Json], key: &str) -> Option<Named<'a>> {
    let order = list
        .iter()
        .map(|entry| entry.get(key).and_then(Json::as_str))
        .collect::<Option<Vec<&'a str>>>()?;
    let entries: BTreeMap<&'a str, &'a Json> = order.iter().copied().zip(list).collect();
    (entries.len() == order.len()).then_some((order, entries))
}

/// Entries whose name was replaced in place, old name → new name. Empty when the lists differ
/// in any other way: nothing then says which entry was which.
fn replaced<'a>(old: &[&'a str], new: &[&'a str]) -> BTreeMap<&'a str, &'a str> {
    if old.len() != new.len() {
        return BTreeMap::new();
    }
    let pairs = || old.iter().zip(new).filter(|(a, b)| a != b);
    if pairs().any(|(a, b)| new.contains(a) || old.contains(b)) {
        return BTreeMap::new();
    }
    pairs().map(|(a, b)| (*a, *b)).collect()
}

/// The entries of a named list that the original and the copy renamed, by their old name.
struct Renames<'a> {
    new: BTreeMap<&'a str, &'a str>,
    mine: BTreeMap<&'a str, &'a str>,
}

impl<'a> Renames<'a> {
    fn of(old: &[&'a str], new: &[&'a str], mine: &[&'a str]) -> Self {
        let (theirs, own) = (replaced(old, new), replaced(old, mine));
        // A name the other side gives to another entry is that entry's.
        let mut out = Self {
            new: BTreeMap::new(),
            mine: own
                .iter()
                .filter(|(from, to)| !new.contains(*to) || theirs.get(*from) == Some(*to))
                .map(|(from, to)| (*from, *to))
                .collect(),
        };
        for (from, to) in theirs {
            if mine.contains(&to) && out.mine.get(from) != Some(&to) {
                // The copy has another entry of that name: its own version of this one keeps
                // the name it has there, which is free.
                if mine.contains(&from) {
                    out.mine.insert(from, from);
                } else if !out.mine.contains_key(from) {
                    continue;
                }
            }
            out.new.insert(from, to);
        }
        out
    }

    /// The name an entry gets in the merged list: the copy's own, else the original's new one.
    fn merged(&self, old: &'a str) -> &'a str {
        self.mine
            .get(old)
            .or_else(|| self.new.get(old))
            .copied()
            .unwrap_or(old)
    }
}

/// The old, the new and the copy's list with each renamed entry under the one name it gets in
/// the merged list, so that it meets its other versions there.
fn under_one_name<'a>([old, new, mine]: [Named<'a>; 3]) -> [Named<'a>; 3] {
    let renames = Renames::of(&old.0, &new.0, &mine.0);
    let was: BTreeMap<&'a str, &'a str> =
        renames.new.iter().map(|(from, to)| (*to, *from)).collect();
    let own: BTreeSet<&'a str> = renames.mine.values().copied().collect();
    let relabel = |(order, entries): Named<'a>, name: &dyn Fn(&'a str) -> &'a str| -> Named<'a> {
        (
            order.into_iter().map(name).collect(),
            entries.into_iter().map(|(k, v)| (name(k), v)).collect(),
        )
    };
    [
        relabel(old, &|key| renames.merged(key)),
        relabel(new, &|key| {
            renames.merged(was.get(key).copied().unwrap_or(key))
        }),
        relabel(mine, &|key| {
            if own.contains(key) {
                key
            } else {
                renames.merged(key)
            }
        }),
    ]
}

/// [`merge`] for lists whose entries have names, such as an object's states: each entry is
/// merged with its namesakes. One the author added or changed stays, one the author deleted
/// stays away.
fn merge_named(
    field: &str,
    [(old_order, old), (new_order, new), (my_order, mine)]: [Named<'_>; 3],
) -> Option<Vec<Json>> {
    let mut kept: BTreeMap<&str, Json> = BTreeMap::new();
    for key in new_order.iter().chain(&my_order).copied() {
        let entry = match (old.get(key), new.get(key), mine.get(key)) {
            (Some(o), Some(n), Some(m)) => Some(merge(o, n, m)),
            (None, Some(n), None) => Some((*n).clone()),
            (Some(o), None, Some(m)) if same(o, m) => None,
            (_, _, Some(m)) => Some((*m).clone()),
            (_, _, None) => None,
        };
        if let Some(mut entry) = entry {
            // An entry renamed in the original can have another name in the copy.
            if let Some(name) = entry.get_mut(field) {
                *name = Json::from(key);
            }
            kept.insert(key, entry);
        }
    }
    // The order is the copy's own, unless the original's changed.
    let before: Vec<&str> = old_order
        .iter()
        .copied()
        .filter(|key| new.contains_key(key))
        .collect();
    let after: Vec<&str> = new_order
        .iter()
        .copied()
        .filter(|key| old.contains_key(key))
        .collect();
    let (first, second) = if before == after {
        (my_order, new_order)
    } else {
        (new_order, my_order)
    };
    let mut order: Vec<&str> = first
        .into_iter()
        .filter(|key| kept.contains_key(key))
        .collect();
    let mut next = 0usize;
    for key in second {
        if let Some(at) = order.iter().position(|k| *k == key) {
            next = at.saturating_add(1);
        } else if kept.contains_key(key) {
            order.insert(next.min(order.len()), key);
            next = next.saturating_add(1);
        }
    }
    order.into_iter().map(|key| kept.remove(key)).collect()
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
        self.places_within(frame, here, 0.5)
    }

    fn places_within(self, frame: Rect, here: Rect, slack: f32) -> bool {
        let put = self.apply(frame);
        [
            (put.x, here.x),
            (put.y, here.y),
            (put.w, here.w),
            (put.h, here.h),
        ]
        .iter()
        .all(|(a, b)| (a - b).abs() <= slack)
    }

    /// The placement most parts agree on, so a part the author moved inside the copy does not
    /// speak for the rest. Among equals the one that fits most parts exactly wins, then the
    /// first.
    fn of(pairs: &[(Rect, Rect)]) -> Option<Self> {
        let mut best: Option<((usize, usize), Self)> = None;
        // Enough parts to outvote the moved ones, and still quick on a large component.
        for (home, here) in pairs.iter().take(32) {
            let fit = Self {
                home: *home,
                here: *here,
            };
            let count = |slack: f32| {
                pairs
                    .iter()
                    .filter(|(a, b)| fit.places_within(*a, *b, slack))
                    .count()
            };
            let agree = count(0.5);
            if agree == pairs.len() {
                return Some(fit);
            }
            let votes = (agree, count(0.01));
            if best.is_none_or(|(most, _)| votes > most) {
                best = Some((votes, fit));
            }
        }
        best.map(|(_, fit)| fit)
    }
}

/// Where `copy` stands, from the parts it still has in `objects`. The parts the author moved
/// on their own are asked last, so with two parts the one left in place decides.
fn copy_fit(theirs: &[(String, Object)], objects: &[Object], copy: &ComponentCopy) -> Option<Fit> {
    let here: BTreeMap<&str, Rect> = objects
        .iter()
        .filter(|o| o.group.as_deref() == Some(copy.group.as_str()))
        .map(|o| (o.id.as_str(), o.frame))
        .collect();
    let (moved, still): (Vec<_>, Vec<_>) = theirs
        .iter()
        .filter_map(|(source, o)| Some((source, (o.frame, *here.get(o.id.as_str())?))))
        .partition(|(source, _)| copy.moved.contains(*source));
    let pairs: Vec<(Rect, Rect)> = still
        .into_iter()
        .chain(moved)
        .map(|(_, pair)| pair)
        .collect();
    Fit::of(&pairs)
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

/// What `mine` has of its own compared with `source`, the component's version of it.
fn differences_of(source: &Object, fit: Option<Fit>, mine: &Object) -> Vec<ComponentAspect> {
    let mut found = BTreeSet::new();
    if fit.is_some_and(|fit| !fit.places(source.frame, mine.frame)) {
        found.insert(ComponentAspect::Other);
    }
    if let (Some(theirs), Some(own)) = (frameless(source), at_home(mine, source.frame)) {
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

/// The objects and triggers of the base layer, or of `layer`.
fn owner_ref<'a>(slide: &'a Slide, layer: Option<&str>) -> Option<(&'a [Object], &'a [Trigger])> {
    match layer {
        None => Some((&slide.objects, &slide.triggers)),
        Some(id) => slide
            .layer(id)
            .map(|l| (l.objects.as_slice(), l.triggers.as_slice())),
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

/// Drop everything on `slide` that names an object in `gone`: triggers, the conditions that
/// lock Next and Previous, drop targets, glue,
/// spotlight targets and the layers' own lists. Returns how many triggers went.
fn forget_objects(slide: &mut Slide, gone: &BTreeSet<String>) -> usize {
    if gone.is_empty() {
        return 0;
    }
    let keeps = |t: &Trigger| {
        let mut refs = BTreeSet::new();
        collect_trigger_refs(t, &mut refs);
        !refs.iter().any(|r| gone.contains(*r))
    };
    slide.drop_lock_conditions(|_, condition| {
        let mut refs = BTreeSet::new();
        collect_condition(condition, &mut refs);
        refs.iter().any(|r| gone.contains(*r))
    });
    let kept: Vec<bool> = slide.triggers.iter().map(keeps).collect();
    slide.triggers.retain(keeps);
    slide.keep_component_triggers(None, &kept);
    let layers: Vec<(String, Vec<bool>)> = slide
        .layers
        .iter()
        .map(|l| (l.id.clone(), l.triggers.iter().map(keeps).collect()))
        .collect();
    let dropped = kept
        .iter()
        .chain(layers.iter().flat_map(|(_, kept)| kept))
        .filter(|kept| !**kept)
        .count();
    for layer in &mut slide.layers {
        layer.triggers.retain(keeps);
        layer.hidden_base_objects.retain(|id| !gone.contains(id));
        for label in [&mut layer.dialog_label, &mut layer.dialog_description] {
            label.take_if(|id| gone.contains(&*id));
        }
    }
    for (layer, kept) in &layers {
        slide.keep_component_triggers(Some(layer), kept);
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
    dropped
}

/// Objects with the id each has in the component.
type Parts = Vec<(String, Object)>;

// ---------------------------------------------------------------- states in triggers

/// An object or group of a slide and a name of one of its states → another name for it.
type StateNames = BTreeMap<(String, String), String>;

fn state_list(o: &Object) -> Vec<&str> {
    o.states.iter().map(|s| s.name.as_str()).collect()
}

/// Call `f` with every object or group whose state a trigger names, and the name.
fn each_state(t: &mut Trigger, f: &mut dyn FnMut(&str, &mut String)) {
    if let Event::StateChanges {
        object,
        to: Some(state),
    } = &mut t.when
    {
        f(object, state);
    }
    each_set_state(t, f);
}

/// [`each_state`] without the event: the names here must be states the object has.
fn each_set_state(t: &mut Trigger, f: &mut dyn FnMut(&str, &mut String)) {
    if let Action::ChangeState { object, state } = &mut t.action {
        f(object, state);
    }
    if let Some(c) = &mut t.condition {
        each_condition_state(c, f);
    }
}

fn each_condition_state(c: &mut Condition, f: &mut dyn FnMut(&str, &mut String)) {
    match c {
        Condition::All(list) | Condition::Any(list) => {
            for c in list {
                each_condition_state(c, f);
            }
        }
        Condition::Not(c) => each_condition_state(c, f),
        Condition::ObjectState { object, state, .. } => f(object, state),
        Condition::Compare { .. } | Condition::ObjectVisited { .. } => {}
    }
}

fn rename_state(names: &StateNames, object: &str, state: &mut String) {
    if let Some(name) = names.get(&(object.to_owned(), state.clone())) {
        state.clone_from(name);
    }
}

/// A group has the states of its members: its triggers follow a rename when every member that
/// had the state renamed it alike.
fn name_group_states(names: &mut StateNames, parts: &[(String, Object)], group: &str) {
    if names.is_empty() {
        return;
    }
    let mut all: BTreeMap<&str, BTreeSet<Option<String>>> = BTreeMap::new();
    // A part deleted from the copy has no id.
    for (_, o) in parts.iter().filter(|(_, o)| !o.id.is_empty()) {
        for state in state_list(o) {
            let name = names.get(&(o.id.clone(), state.to_owned())).cloned();
            all.entry(state).or_default().insert(name);
        }
    }
    for (state, mut found) in all {
        if found.len() == 1
            && let Some(Some(name)) = found.pop_first()
        {
            names.insert((group.to_owned(), state.to_owned()), name);
        }
    }
}

/// The component's triggers as `copy` holds them: with the names it gave to its states.
fn own_triggers(content: Expansion, objects: &[Object], copy: &ComponentCopy) -> Vec<Trigger> {
    let mut names = StateNames::new();
    for (_, theirs) in &content.objects {
        if let Some(mine) = objects.iter().find(|m| is_part(m, copy, &theirs.id)) {
            for (from, to) in replaced(&state_list(theirs), &state_list(mine)) {
                names.insert((theirs.id.clone(), from.to_owned()), to.to_owned());
            }
        }
    }
    name_group_states(&mut names, &content.objects, &copy.group);
    let mut triggers = content.triggers;
    for t in &mut triggers {
        each_state(t, &mut |object, state| rename_state(&names, object, state));
    }
    triggers
}

/// The states renamed in the original or in a copy, for one step of the copy.
#[derive(Default)]
struct RenamedStates {
    /// The copy's names, by those of the original before the step.
    was: StateNames,
    /// The copy's names, by those of the original after it.
    now: StateNames,
    /// New names the copy takes over from the original, by the old ones.
    followed: StateNames,
}

impl RenamedStates {
    fn of(before: &Expansion, after: &Expansion, objects: &[Object], copy: &ComponentCopy) -> Self {
        let mut out = Self::default();
        for (source, n) in &after.objects {
            let (Some((_, o)), Some(mine)) = (
                before.objects.iter().find(|(id, _)| id == source),
                objects.iter().find(|m| is_part(m, copy, &n.id)),
            ) else {
                continue;
            };
            let renames = Renames::of(&state_list(o), &state_list(n), &state_list(mine));
            let of = |name: &str| (n.id.clone(), name.to_owned());
            for (from, to) in &renames.mine {
                let new = renames.new.get(from).unwrap_or(from);
                out.was.insert(of(from), (*to).to_owned());
                out.now.insert(of(new), (*to).to_owned());
            }
            for (from, to) in &renames.new {
                if !renames.mine.contains_key(from) {
                    out.followed.insert(of(from), (*to).to_owned());
                }
            }
        }
        name_group_states(&mut out.was, &before.objects, &copy.group);
        name_group_states(&mut out.now, &after.objects, &copy.group);
        name_group_states(&mut out.followed, &before.objects, &copy.group);
        out
    }

    /// Let what the author made on the slide follow the states renamed in the original:
    /// triggers, the question's condition, and the state a part or the group starts in.
    fn follow(&self, slide: &mut Slide) {
        let gone: StateNames = self
            .followed
            .iter()
            .filter(|((id, from), to)| match slide.object(id) {
                Some((o, _)) => {
                    let states = state_list(o);
                    !states.contains(&from.as_str()) && states.contains(&to.as_str())
                }
                None => !slide.group_has_state(id, from) && slide.group_has_state(id, to),
            })
            .map(|(from, to)| (from.clone(), to.clone()))
            .collect();
        if gone.is_empty() {
            return;
        }
        let mut rename = |object: &str, state: &mut String| rename_state(&gone, object, state);
        for t in all_triggers_mut(slide) {
            each_state(t, &mut rename);
        }
        if let Some(c) = slide
            .question
            .as_mut()
            .and_then(|q| q.correct_when.as_mut())
        {
            each_condition_state(c, &mut rename);
        }
        for c in slide.lock_conditions_mut() {
            each_condition_state(c, &mut rename);
        }
        for o in slide
            .objects
            .iter_mut()
            .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
        {
            rename_state(&gone, &o.id, &mut o.initial_state);
        }
        for g in slide
            .groups
            .iter_mut()
            .chain(slide.layers.iter_mut().flat_map(|l| l.groups.iter_mut()))
        {
            rename_state(&gone, &g.id, &mut g.initial_state);
        }
    }
}

fn all_triggers_mut(slide: &mut Slide) -> impl Iterator<Item = &mut Trigger> {
    slide
        .triggers
        .iter_mut()
        .chain(slide.layers.iter_mut().flat_map(|l| l.triggers.iter_mut()))
}

/// The parts of a copy that have states, as they are before a step.
fn parts_with_states(slide: &Slide, group: &str) -> Vec<Object> {
    slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|l| l.objects.iter()))
        .filter(|o| o.group.as_deref() == Some(group) && !o.states.is_empty())
        .cloned()
        .collect()
}

/// After a step that took states away from the parts `was` of group `group`: put back the ones
/// that something on the slide still names, so that the author's own triggers go on working.
fn keep_used_states(slide: &mut Slide, group: &str, was: &[Object]) {
    let mut lost: BTreeSet<(String, String)> = BTreeSet::new();
    for old in was {
        if let Some((now, _)) = slide.object(&old.id) {
            lost.extend(
                old.states
                    .iter()
                    .filter(|s| !now.has_state(&s.name))
                    .map(|s| (old.id.clone(), s.name.clone())),
            );
        }
    }
    if lost.is_empty() {
        return;
    }
    let mut used: BTreeSet<(String, String)> = BTreeSet::new();
    let mut note = |object: &str, state: &mut String| {
        used.insert((object.to_owned(), state.clone()));
    };
    for t in all_triggers_mut(slide) {
        // An event may name a built-in state that the object does not have.
        if matches!(&t.when, Event::StateChanges { to: Some(to), .. }
            if BUILTIN_STATES.contains(&to.as_str()) || is_auto_builtin_state(to))
        {
            each_set_state(t, &mut note);
        } else {
            each_state(t, &mut note);
        }
    }
    if let Some(c) = slide
        .question
        .as_mut()
        .and_then(|q| q.correct_when.as_mut())
    {
        each_condition_state(c, &mut note);
    }
    for c in slide.lock_conditions_mut() {
        each_condition_state(c, &mut note);
    }
    for g in slide
        .groups
        .iter_mut()
        .chain(slide.layers.iter_mut().flat_map(|l| l.groups.iter_mut()))
    {
        note(&g.id, &mut g.initial_state);
    }
    let of_group: BTreeSet<String> = used
        .iter()
        .filter(|(id, state)| id == group && !slide.group_has_state(group, state))
        .map(|(_, state)| state.clone())
        .collect();
    for o in slide
        .objects
        .iter_mut()
        .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
    {
        let Some(old) = was.iter().find(|old| old.id == o.id) else {
            continue;
        };
        let mut placed = old.clone();
        placed.set_frame_moving_states(o.frame);
        for state in placed.states {
            let key = (o.id.clone(), state.name.clone());
            if lost.contains(&key)
                && (o.initial_state == state.name
                    || used.contains(&key)
                    || of_group.contains(&state.name))
            {
                o.states.push(state);
            }
        }
    }
}

impl Expansion {
    /// Call the states by the names the copy gave them.
    fn name_states(&mut self, names: &StateNames) {
        if names.is_empty() {
            return;
        }
        for t in &mut self.triggers {
            each_state(t, &mut |object, state| rename_state(names, object, state));
        }
        for (_, o) in &mut self.objects {
            rename_state(names, &o.id, &mut o.initial_state);
        }
        if let Some(g) = &mut self.group {
            rename_state(names, &g.id, &mut g.initial_state);
        }
    }
}

/// Give a copy the states of the original that it deleted and now needs: for a trigger of
/// `after` that is new or changed and that the copy holds as it is, and for the state a part
/// starts in.
fn give_states_back(
    (objects, _, triggers): Owner<'_>,
    copy: &ComponentCopy,
    links: &[Option<usize>],
    before: &Expansion,
    after: &Expansion,
) {
    let mut needed: BTreeSet<(String, String)> = BTreeSet::new();
    for (link, trigger) in links.iter().zip(&after.triggers) {
        if link.and_then(|at| triggers.get(at)) == Some(trigger)
            && !before.triggers.contains(trigger)
        {
            each_state(&mut trigger.clone(), &mut |object, state| {
                needed.insert((object.to_owned(), state.clone()));
            });
        }
    }
    let here = |o: &Object| o.group.as_deref() == Some(copy.group.as_str());
    let held: BTreeSet<String> = objects
        .iter()
        .filter(|o| here(o))
        .flat_map(|o| o.states.iter().map(|s| s.name.clone()))
        .collect();
    for mine in objects.iter_mut().filter(|o| here(o)) {
        let Some((_, theirs)) = after.objects.iter().find(|(_, o)| o.id == mine.id) else {
            continue;
        };
        let wanted = |name: &String| {
            !mine.has_state(name)
                && (mine.initial_state == *name
                    || needed.contains(&(mine.id.clone(), name.clone()))
                    || (!held.contains(name)
                        && needed.contains(&(copy.group.clone(), name.clone()))))
        };
        if !theirs.states.iter().any(|s| wanted(&s.name)) {
            continue;
        }
        let mut placed = theirs.clone();
        placed.set_frame_moving_states(mine.frame);
        let back: Vec<_> = placed
            .states
            .into_iter()
            .filter(|s| wanted(&s.name))
            .collect();
        mine.states.extend(back);
    }
}

fn names_only(trigger: &Trigger, present: &BTreeSet<String>) -> bool {
    let mut refs = BTreeSet::new();
    collect_trigger_refs(trigger, &mut refs);
    refs.iter().all(|r| present.contains(*r))
}

/// Whether `mine` can be an edited `theirs`: it still has its event or its action, or names
/// one of the same objects.
fn resembles(mine: &Trigger, theirs: &Trigger) -> bool {
    if mine.when == theirs.when || mine.action == theirs.action {
        return true;
    }
    let (mut own, mut named) = (BTreeSet::new(), BTreeSet::new());
    collect_trigger_refs(mine, &mut own);
    collect_trigger_refs(theirs, &mut named);
    !own.is_disjoint(&named)
}

/// Where each trigger of the original stands in `list`: the copy's links, checked against the
/// list so that a file edited by hand cannot point one at an unrelated trigger. `theirs` are
/// the original's triggers as the copy holds them; `also` a second version of them, in the
/// same order, that counts as well.
fn trigger_places(
    copy: &ComponentCopy,
    list: &[Trigger],
    theirs: &[Trigger],
    also: &[Trigger],
) -> Vec<Option<usize>> {
    let known = copy.triggers.len() == theirs.len();
    let link = |i: usize| copy.triggers.get(i).copied().flatten().filter(|_| known);
    let alike = |i: usize, t: &Trigger| theirs.get(i) == Some(t) || also.get(i) == Some(t);
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut places: Vec<Option<usize>> = Vec::with_capacity(theirs.len());
    for i in 0..theirs.len() {
        places.push(
            link(i)
                .filter(|at| list.get(*at).is_some_and(|t| alike(i, t)))
                .filter(|at| used.insert(*at)),
        );
    }
    for (i, (place, wanted)) in places.iter_mut().zip(theirs).enumerate() {
        if place.is_some() || (known && link(i).is_none()) {
            continue;
        }
        *place = list
            .iter()
            .enumerate()
            .position(|(at, t)| !used.contains(&at) && alike(i, t))
            .or_else(|| {
                link(i).filter(|at| {
                    !used.contains(at) && list.get(*at).is_some_and(|t| resembles(t, wanted))
                })
            });
        used.extend(*place);
    }
    places
}

/// What happened to a copy's trigger list.
struct TriggerSync {
    /// For each trigger of the new original, where the copy's stands now.
    links: Vec<Option<usize>>,
    /// For each trigger that was in the list, where it is now.
    shifted: Vec<Option<usize>>,
}

/// Bring a copy's triggers from `old` to `new`. `places` says where those of `old` are. One the
/// author edited or deleted on the slide is a difference and stays as it is.
fn sync_triggers(
    list: &mut Vec<Trigger>,
    places: Vec<Option<usize>>,
    old: &[Trigger],
    new: &[Trigger],
    present: &BTreeSet<String>,
) -> TriggerSync {
    if old == new {
        return TriggerSync {
            links: places,
            shifted: (0..list.len()).map(Some).collect(),
        };
    }
    // Which trigger of `old` each one of `new` was: the same one, else the one in its place.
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
    if old.len() == new.len() {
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
    let mut slots: Vec<Option<Trigger>> = list.drain(..).map(Some).collect();
    let mut inserts: BTreeMap<usize, Vec<(usize, Trigger)>> = BTreeMap::new();
    let mut held: Vec<Option<usize>> = vec![None; new.len()];
    let mut after = places
        .iter()
        .flatten()
        .max()
        .map_or(slots.len(), |i| i.saturating_add(1));
    for (n, (trigger, source)) in new.iter().zip(&from).enumerate() {
        match source.map(|i| (i, places.get(i).copied().flatten())) {
            Some((i, Some(at))) => {
                if let Some(slot) = slots.get_mut(at)
                    && slot.as_ref() == old.get(i)
                    && names_only(trigger, present)
                {
                    *slot = Some(trigger.clone());
                }
                if let Some(slot) = held.get_mut(n) {
                    *slot = Some(at);
                }
                after = at.saturating_add(1);
            }
            // The author deleted this one on the slide.
            Some((_, None)) => {}
            None => {
                if names_only(trigger, present) {
                    inserts.entry(after).or_default().push((n, trigger.clone()));
                }
            }
        }
    }
    for (i, place) in places.iter().enumerate() {
        if matched.get(i) == Some(&false)
            && let Some(slot) = place.and_then(|at| slots.get_mut(at))
            && slot.as_ref() == old.get(i)
        {
            *slot = None;
        }
    }
    let mut shifted: Vec<Option<usize>> = Vec::with_capacity(slots.len());
    let mut links: Vec<Option<usize>> = vec![None; new.len()];
    let end = slots.len();
    for (i, slot) in slots.into_iter().chain([None]).enumerate() {
        for (n, trigger) in inserts.remove(&i).into_iter().flatten() {
            if let Some(link) = links.get_mut(n) {
                *link = Some(list.len());
            }
            list.push(trigger);
        }
        if i < end {
            shifted.push(slot.is_some().then_some(list.len()));
        }
        list.extend(slot);
    }
    for (link, at) in links.iter_mut().zip(held) {
        if let Some(at) = at {
            *link = shifted.get(at).copied().flatten();
        }
    }
    TriggerSync { links, shifted }
}

/// Where each trigger of `old` is in `new`, after an edit of the list: added, deleted and moved
/// triggers are told by comparing, and one that changed is the one still in its place.
fn trigger_moves(old: &[Trigger], new: &[Trigger]) -> Vec<Option<usize>> {
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let end = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
        .min(old.len().min(new.len()).saturating_sub(start));
    let (old_end, new_end) = (old.len().saturating_sub(end), new.len().saturating_sub(end));
    let mut used: BTreeSet<usize> = BTreeSet::new();
    let mut moves: Vec<Option<usize>> = Vec::with_capacity(old.len());
    for (i, trigger) in old.iter().enumerate() {
        moves.push(if i < start {
            Some(i)
        } else if i >= old_end {
            Some(new_end.saturating_add(i.saturating_sub(old_end)))
        } else {
            new.iter()
                .enumerate()
                .take(new_end)
                .skip(start)
                .find(|(at, t)| !used.contains(at) && *t == trigger)
                .map(|(at, _)| at)
                .filter(|at| used.insert(*at))
        });
    }
    let mut next = start;
    for (slot, trigger) in moves.iter_mut().zip(old).take(old_end).skip(start) {
        if slot.is_none()
            && next < new_end
            && !used.contains(&next)
            && new
                .get(next)
                .is_some_and(|t| old.len() == new.len() || resembles(t, trigger))
        {
            used.insert(next);
            *slot = Some(next);
        }
        if let Some(at) = *slot {
            next = at.saturating_add(1);
        }
    }
    moves
}

fn shift_links(copy: &mut ComponentCopy, shifted: &[Option<usize>]) {
    for link in &mut copy.triggers {
        *link = link.and_then(|at| shifted.get(at).copied().flatten());
    }
}

/// Add the new parts beside their neighbours. When the original's order changed, put the copy's
/// objects in it, in the places they already take between the slide's other objects; `was` is
/// the order before, and a copy that did not have it keeps its own. Without `was` the order is
/// always the original's.
fn order_and_insert(
    objects: &mut Vec<Object>,
    copy: &ComponentCopy,
    order: &[String],
    was: Option<&[String]>,
    mut added: BTreeMap<String, Object>,
) {
    let wanted: BTreeSet<&str> = order
        .iter()
        .map(String::as_str)
        .filter(|id| !id.is_empty())
        .collect();
    let slots: Vec<usize> = objects
        .iter()
        .enumerate()
        .filter(|(_, o)| {
            wanted.contains(o.id.as_str()) && o.group.as_deref() == Some(copy.group.as_str())
        })
        .map(|(i, _)| i)
        .collect();
    let mut parts: BTreeMap<String, Object> = slots
        .iter()
        .filter_map(|i| objects.get(*i))
        .map(|o| (o.id.clone(), o.clone()))
        .collect();
    let reorder = was.is_none_or(|was| {
        let here: Vec<&str> = slots
            .iter()
            .filter_map(|i| objects.get(*i))
            .map(|o| o.id.as_str())
            .collect();
        let in_copy = |ids: &[String]| -> Vec<String> {
            ids.iter()
                .filter(|id| parts.contains_key(*id))
                .cloned()
                .collect()
        };
        let before = in_copy(was);
        before != in_copy(order) && before == here
    });
    if reorder {
        let sorted: Vec<Object> = order.iter().filter_map(|id| parts.remove(id)).collect();
        for (slot, o) in slots.iter().zip(sorted) {
            if let Some(place) = objects.get_mut(*slot) {
                *place = o;
            }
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

/// Bring the copy at `index` from `old` to `new`. Returns how many triggers of the author's own
/// went, because they named a part that is gone.
fn sync_copy(
    slide: &mut Slide,
    index: usize,
    old: &Slide,
    new: &Slide,
    keep_frames: bool,
) -> usize {
    let Some(mut copy) = slide.component_copies.get(index).cloned() else {
        return 0;
    };
    let Some(layer) = slide.component_copy_layer(&copy) else {
        return 0;
    };
    let had = parts_with_states(slide, &copy.group);
    let mut before = expand(old, &copy, layer.as_deref());
    let mut taken = used_ids(slide);
    let added = name_new_parts(&mut copy, new, &mut taken);
    let mut after = expand(new, &copy, layer.as_deref());
    let order: Vec<String> = after.objects.iter().map(|(_, o)| o.id.clone()).collect();
    let was: Vec<String> = before.objects.iter().map(|(_, o)| o.id.clone()).collect();
    let gone: BTreeSet<String> = copy
        .parts
        .keys()
        .filter(|id| !new.objects.iter().any(|o| o.id == **id))
        .cloned()
        .collect();
    let Some((objects, groups, _)) = owner_mut(slide, layer.as_deref()) else {
        return 0;
    };
    let states = RenamedStates::of(&before, &after, objects, &copy);
    before.name_states(&states.was);
    after.name_states(&states.now);
    let fit = copy_fit(&before.objects, objects, &copy);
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
    order_and_insert(objects, &copy, &order, Some(&was), fresh);
    sync_group(
        groups,
        &copy.group,
        before.group.as_ref(),
        after.group.as_ref(),
    );
    let present = used_ids(slide);
    let mut shifted = Vec::new();
    if let Some((objects, _, triggers)) = owner_mut(slide, layer.as_deref()) {
        for o in objects
            .iter_mut()
            .filter(|o| o.group.as_deref() == Some(copy.group.as_str()))
        {
            drop_missing_links(o, &present);
        }
        // A course-wide command (a renamed variable) already updated both sides.
        let also: &[Trigger] = if before.triggers.len() == after.triggers.len() {
            &after.triggers
        } else {
            &[]
        };
        let places = trigger_places(&copy, triggers, &before.triggers, also);
        let synced = sync_triggers(
            triggers,
            places,
            &before.triggers,
            &after.triggers,
            &present,
        );
        copy.triggers = synced.links;
        shifted = synced.shifted;
    }
    states.follow(slide);
    if let Some(owner) = owner_mut(slide, layer.as_deref()) {
        give_states_back(owner, &copy, &copy.triggers, &before, &after);
    }
    keep_used_states(slide, &copy.group, &had);
    // The other copies on this layer count positions in the same list.
    slide.shift_component_triggers(layer.as_deref(), &shifted);
    let left: BTreeSet<String> = gone
        .iter()
        .filter_map(|id| copy.parts.get(id))
        .filter(|id| !id.is_empty() && !present.contains(*id))
        .cloned()
        .collect();
    copy.parts.retain(|source, _| !gone.contains(source));
    copy.moved.retain(|source| !gone.contains(source));
    if let Some(slot) = slide.component_copies.get_mut(index) {
        *slot = copy;
    }
    forget_objects(slide, &left)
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

/// What the copies on a slide looked like before an edit: see
/// [`Slide::follow_component_edit`].
#[derive(Debug, Clone, Default)]
pub struct CopyMarks {
    /// The trigger lists the copies count positions in, by layer.
    lists: BTreeMap<Option<String>, Vec<Trigger>>,
    /// By group.
    copies: BTreeMap<String, CopyMark>,
}

#[derive(Debug, Clone)]
struct CopyMark {
    layer: Option<String>,
    triggers: Vec<Option<usize>>,
    moved: BTreeSet<String>,
    /// Object id → frame.
    frames: BTreeMap<String, Rect>,
}

impl Slide {
    /// Remember the copies as they are, before an edit of this slide.
    #[must_use]
    pub fn component_marks(&self) -> CopyMarks {
        let mut marks = CopyMarks::default();
        for copy in &self.component_copies {
            let Some(layer) = self.component_copy_layer(copy) else {
                continue;
            };
            let Some((objects, triggers)) = owner_ref(self, layer.as_deref()) else {
                continue;
            };
            if !copy.triggers.is_empty() {
                marks
                    .lists
                    .entry(layer.clone())
                    .or_insert_with(|| triggers.to_vec());
            }
            marks.copies.insert(
                copy.group.clone(),
                CopyMark {
                    layer,
                    triggers: copy.triggers.clone(),
                    moved: copy.moved.clone(),
                    frames: objects
                        .iter()
                        .filter(|o| o.group.as_deref() == Some(copy.group.as_str()))
                        .map(|o| (o.id.clone(), o.frame))
                        .collect(),
                },
            );
        }
        marks
    }

    /// After an edit of this slide: keep the copies' links on the triggers they mean, and note
    /// the parts that moved without the rest of their copy. What the edit itself already wrote
    /// in a record stays.
    pub fn follow_component_edit(&mut self, before: &CopyMarks) {
        if before.copies.is_empty() || self.component_copies.is_empty() {
            return;
        }
        let mut copies = std::mem::take(&mut self.component_copies);
        for copy in &mut copies {
            let Some(mark) = before.copies.get(&copy.group) else {
                continue;
            };
            let Some(layer) = self.component_copy_layer(copy) else {
                continue;
            };
            let Some((objects, triggers)) = owner_ref(self, layer.as_deref()) else {
                continue;
            };
            if mark.triggers == copy.triggers
                && let Some(was) = before.lists.get(&mark.layer)
                && was.as_slice() != triggers
            {
                shift_links(copy, &trigger_moves(was, triggers));
            }
            if mark.moved == copy.moved {
                let here: BTreeMap<&str, Rect> =
                    objects.iter().map(|o| (o.id.as_str(), o.frame)).collect();
                let (moved, still): (Vec<_>, Vec<_>) = copy
                    .parts
                    .iter()
                    .filter_map(|(source, id)| {
                        let was = mark.frames.get(id)?;
                        Some((source.clone(), here.get(id.as_str())? != was))
                    })
                    .partition(|(_, moved)| *moved);
                if !still.is_empty() && !moved.is_empty() {
                    copy.moved
                        .extend(moved.into_iter().map(|(source, _)| source));
                    // Every part moved one after the other: the whole copy moved.
                    if still.iter().all(|(source, _)| copy.moved.contains(source)) {
                        copy.moved.clear();
                    }
                }
            }
        }
        self.component_copies = copies;
    }

    /// Point the links of the copies on `layer` at the new places of its triggers.
    fn shift_component_triggers(&mut self, layer: Option<&str>, shifted: &[Option<usize>]) {
        if shifted.iter().enumerate().all(|(i, at)| *at == Some(i)) {
            return;
        }
        let mut copies = std::mem::take(&mut self.component_copies);
        for copy in copies.iter_mut().filter(|c| !c.triggers.is_empty()) {
            if self
                .component_copy_layer(copy)
                .is_some_and(|l| l.as_deref() == layer)
            {
                shift_links(copy, shifted);
            }
        }
        self.component_copies = copies;
    }

    /// Say which triggers of the base layer, or of `layer`, stayed when some were left out;
    /// one entry for each there was before.
    pub fn keep_component_triggers(&mut self, layer: Option<&str>, kept: &[bool]) {
        if self.component_copies.is_empty() || kept.iter().all(|kept| *kept) {
            return;
        }
        let mut next = 0usize;
        let shifted: Vec<Option<usize>> = kept
            .iter()
            .map(|kept| {
                kept.then(|| {
                    let at = next;
                    next = next.saturating_add(1);
                    at
                })
            })
            .collect();
        self.shift_component_triggers(layer, &shifted);
    }

    /// Make the copy that is group `group` follow `new`, a version of the component it was made
    /// from, instead of `old`, the version it has now: what it shares with `old` follows, its
    /// differences stay. Returns how many triggers of the author's own went because they named a
    /// part `new` does not have; `None`, with nothing changed, when it is no copy of `old`.
    ///
    /// The copy holds as many parts as `new` afterwards; the caller checks that there is room.
    pub fn move_component_copy(&mut self, group: &str, old: &Slide, new: &Slide) -> Option<usize> {
        let index = self
            .component_copies
            .iter()
            .position(|c| c.group == group)?;
        let known: BTreeSet<&str> = old.objects.iter().map(|o| o.id.as_str()).collect();
        let copy = self.component_copies.get_mut(index)?;
        if copy.parts.is_empty() || !copy.parts.keys().all(|id| known.contains(id.as_str())) {
            return None;
        }
        copy.component.clone_from(&new.id);
        if old.objects != new.objects || old.triggers != new.triggers || old.groups != new.groups {
            return Some(sync_copy(self, index, old, new, false));
        }
        Some(0)
    }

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

    /// [`Slide::whole_component_copies`] for a clipboard that holds `triggers`, taken from this
    /// slide: the records' links are positions in that list.
    #[must_use]
    pub fn component_copies_with(
        &self,
        chosen: &BTreeSet<&str>,
        triggers: &[Trigger],
    ) -> Vec<ComponentCopy> {
        let mut copies = self.whole_component_copies(chosen);
        let mut used: BTreeSet<usize> = BTreeSet::new();
        for copy in &mut copies {
            let layer = self.component_copy_layer(copy).flatten();
            let list = owner_ref(self, layer.as_deref()).map_or(&[][..], |(_, list)| list);
            for link in &mut copy.triggers {
                *link = link.and_then(|at| list.get(at)).and_then(|wanted| {
                    triggers
                        .iter()
                        .enumerate()
                        .position(|(at, t)| !used.contains(&at) && t == wanted)
                });
                used.extend(*link);
            }
        }
        copies
    }

    /// Records for copies duplicated or pasted here, given what the new groups and objects
    /// are called. A part that was not copied along counts as deleted from the new copy. The
    /// links to triggers are taken as they are.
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
                triggers: copy.triggers.clone(),
                moved: copy.moved.clone(),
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

    /// What all the copies in the course hold together.
    #[must_use]
    pub fn component_copy_totals(&self) -> CopyTotals {
        self.slides_with_copies()
            .flat_map(|s| s.component_copies.iter())
            .map(CopyTotals::of_copy)
            .fold(CopyTotals::default(), CopyTotals::plus)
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
        let at_first = self.component_copy_totals();
        let mut total = at_first;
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
                    let Some(held) = slide
                        .component_copies
                        .get(index)
                        .filter(|c| c.component == id)
                        .map(CopyTotals::of_copy)
                    else {
                        continue;
                    };
                    // Asked before the copy grows, as it can hold much more than it did.
                    let rest = total.minus(held);
                    if rest
                        .plus(CopyTotals::of_component(&new))
                        .too_large(at_first)
                    {
                        return Err(ComponentError::TooLarge);
                    }
                    sync_copy(slide, index, old, &new, keep_frames);
                    changed.insert(slide.id.clone());
                    let now = slide.component_copies.get(index).map(CopyTotals::of_copy);
                    total = rest.plus(now.unwrap_or_default());
                }
            }
        }
        for slide in self.slides_with_copies_mut() {
            if changed.contains(&slide.id) {
                slide.prune_component_copies();
            }
        }
        Ok(changed.into_iter().collect())
    }

    /// [`Slide::component_marks`] of every slide that holds copies, by slide id.
    #[must_use]
    pub fn component_marks(&self) -> BTreeMap<String, CopyMarks> {
        self.slides_with_copies()
            .filter(|s| !s.component_copies.is_empty())
            .map(|s| (s.id.clone(), s.component_marks()))
            .collect()
    }

    /// [`Slide::follow_component_edit`] after a command that may have edited any slide.
    pub fn follow_component_edits(&mut self, before: &BTreeMap<String, CopyMarks>) {
        if before.is_empty() {
            return;
        }
        for slide in self.slides_with_copies_mut() {
            if let Some(marks) = before.get(&slide.id) {
                slide.follow_component_edit(marks);
            }
        }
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
        let held = self.component_copy_totals();
        if held.plus(CopyTotals::of_component(&source)).too_large(held) {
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
            triggers: Vec::new(),
            moved: BTreeSet::new(),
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
        copy.triggers = (triggers.len()..)
            .take(content.triggers.len())
            .map(Some)
            .collect();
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
        let taken: Vec<(usize, Trigger)> = triggers
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                let mut refs = BTreeSet::new();
                collect_trigger_refs(t, &mut refs);
                !refs.is_empty() && refs.iter().all(|r| present.contains(*r))
            })
            .map(|(at, t)| {
                let mut t = t.clone();
                if let Event::TimelineStarts { layer: slot }
                | Event::TimelineEnds { layer: slot }
                | Event::TimelineReaches { layer: slot, .. } = &mut t.when
                    && *slot == layer
                {
                    *slot = None;
                }
                (at, t)
            })
            .collect();
        // A trigger that needs the slide's layers, cue points or question stays on the slide.
        let (places, kept): (Vec<usize>, Vec<Trigger>) = taken
            .into_iter()
            .filter(|(_, t)| self.validate_trigger_errors(&out, None, t, false).is_none())
            .unzip();
        // Copies inside the component count positions in its own list.
        let mut shifted = vec![None; triggers.len()];
        for (new, old) in places.into_iter().enumerate() {
            if let Some(slot) = shifted.get_mut(old) {
                *slot = Some(new);
            }
        }
        out.shift_component_triggers(None, &shifted);
        out.triggers = kept;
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
        let mut copy = ComponentCopy {
            group: group.to_owned(),
            component: component.to_owned(),
            parts: source
                .objects
                .iter()
                .map(|o| (o.id.clone(), o.id.clone()))
                .collect(),
            triggers: Vec::new(),
            moved: BTreeSet::new(),
        };
        let Some(layer) = slide.component_copy_layer(&copy) else {
            return false;
        };
        let content = expand(&source, &copy, layer.as_deref());
        if let Some((_, list)) = owner_ref(slide, layer.as_deref()) {
            copy.triggers = trigger_places(&copy, list, &content.triggers, &[]);
        }
        let sets: BTreeMap<String, Option<String>> = content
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

    /// Give the copies in `groups` (group copied → group of the copy, on the same slide) the
    /// triggers of the copies they were made from, on the objects of their own (`objects`:
    /// object copied → its copy). A trigger the author edited comes as it is.
    pub fn copy_component_triggers(
        &mut self,
        slide_id: &str,
        groups: &BTreeMap<String, String>,
        objects: &BTreeMap<String, String>,
    ) {
        for (from, to) in groups {
            let Some(slide) = self.slide(slide_id) else {
                return;
            };
            let Some(source) = slide.component_copies.iter().find(|c| c.group == *from) else {
                continue;
            };
            let (Some(component), Some(layer)) = (
                self.component(&source.component),
                slide.component_copy_layer(source),
            ) else {
                continue;
            };
            let Some((held, list)) = owner_ref(slide, layer.as_deref()) else {
                continue;
            };
            let theirs = own_triggers(expand(component, source, layer.as_deref()), held, source);
            let places = trigger_places(source, list, &theirs, &[]);
            let mut names = objects.clone();
            names.insert(from.clone(), to.clone());
            let mut next = list.len();
            let mut links = Vec::with_capacity(places.len());
            let mut copied = Vec::new();
            for place in places {
                links.push(place.and_then(|at| list.get(at)).map(|t| {
                    let mut t = t.clone();
                    rename_trigger_refs(&mut t, &names);
                    copied.push(t);
                    let at = next;
                    next = next.saturating_add(1);
                    at
                }));
            }
            let Some(slide) = self.slide_mut(slide_id) else {
                return;
            };
            let Some(index) = slide.component_copies.iter().position(|c| c.group == *to) else {
                continue;
            };
            if let Some((_, _, triggers)) = owner_mut(slide, layer.as_deref()) {
                triggers.extend(copied);
            }
            if let Some(copy) = slide.component_copies.get_mut(index) {
                copy.triggers = links;
            }
        }
    }

    /// Whether the copy that is group `group` lacks a trigger of its component or has it
    /// changed. Triggers the author added are not the component's and do not count.
    #[must_use]
    pub fn component_triggers_differ(&self, slide: &Slide, group: &str) -> bool {
        let Some(copy) = slide.component_copies.iter().find(|c| c.group == group) else {
            return false;
        };
        let (Some(component), Some(layer)) = (
            self.component(&copy.component),
            slide.component_copy_layer(copy),
        ) else {
            return false;
        };
        let Some((held, list)) = owner_ref(slide, layer.as_deref()) else {
            return false;
        };
        let theirs = own_triggers(expand(component, copy, layer.as_deref()), held, copy);
        trigger_places(copy, list, &theirs, &[])
            .into_iter()
            .zip(&theirs)
            .any(|(place, t)| place.and_then(|at| list.get(at)) != Some(t))
    }

    /// The component's version of every part of `copy`, and the placement of the copy.
    fn component_parts(&self, slide: &Slide, copy: &ComponentCopy) -> Option<(Parts, Option<Fit>)> {
        let component = self.component(&copy.component)?;
        let layer = slide.component_copy_layer(copy)?;
        let content = expand(component, copy, layer.as_deref());
        let (objects, _) = owner_ref(slide, layer.as_deref())?;
        let fit = copy_fit(&content.objects, objects, copy);
        Some((content.objects, fit))
    }

    /// What `object`, a part of a copy on `slide`, has of its own. Empty when it is the same
    /// as the component, or is no part of one.
    #[must_use]
    pub fn component_differences(&self, slide: &Slide, object: &str) -> Vec<ComponentAspect> {
        slide
            .component_copy_of(object)
            .and_then(|copy| {
                let (parts, fit) = self.component_parts(slide, copy)?;
                let (_, source) = parts.iter().find(|(_, o)| o.id == object)?;
                Some(differences_of(source, fit, slide.object(object)?.0))
            })
            .unwrap_or_default()
    }

    /// [`Course::component_differences`] for every part of one copy at once, by object id.
    /// Empty when the component does not exist.
    #[must_use]
    pub fn component_copy_differences(
        &self,
        slide: &Slide,
        copy: &ComponentCopy,
    ) -> BTreeMap<String, Vec<ComponentAspect>> {
        let Some((parts, fit)) = self.component_parts(slide, copy) else {
            return BTreeMap::new();
        };
        let mine: BTreeMap<&str, &Object> = slide
            .objects
            .iter()
            .chain(slide.layers.iter().flat_map(|l| l.objects.iter()))
            .filter(|o| o.group.as_deref() == Some(copy.group.as_str()))
            .map(|o| (o.id.as_str(), o))
            .collect();
        parts
            .iter()
            .filter_map(|(_, source)| {
                let mine = mine.get(source.id.as_str())?;
                Some((source.id.clone(), differences_of(source, fit, mine)))
            })
            .collect()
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
        let Some(copy) = slide.component_copy_of(object) else {
            return false;
        };
        let group = copy.group.clone();
        let Some((parts, fit)) = self.component_parts(slide, copy) else {
            return false;
        };
        let Some((part, source)) = parts.into_iter().find(|(_, o)| o.id == object) else {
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
        if !reset.has_state(&reset.initial_state) {
            // The copy calls this state by another name, or does not have it.
            let name = replaced(&state_list(&source), &state_list(&reset))
                .get(reset.initial_state.as_str())
                .map_or_else(|| mine.initial_state.clone(), |name| (*name).to_owned());
            reset.initial_state = name;
        }
        let had = parts_with_states(slide, &group);
        let mut renamed = RenamedStates::default();
        for (from, to) in replaced(&state_list(mine), &state_list(&reset)) {
            renamed
                .followed
                .insert((object.to_owned(), from.to_owned()), to.to_owned());
        }
        let parts: Vec<(String, Object)> = had.iter().map(|o| (String::new(), o.clone())).collect();
        name_group_states(&mut renamed.followed, &parts, &group);
        let present = used_ids(slide);
        drop_missing_links(&mut reset, &present);
        let Some(slide) = self.slide_mut(slide_id) else {
            return false;
        };
        let Some(slot) = slide
            .objects
            .iter_mut()
            .chain(slide.layers.iter_mut().flat_map(|l| l.objects.iter_mut()))
            .find(|o| o.id == object && **o != reset)
        else {
            return false;
        };
        *slot = reset;
        // What names a state here goes on naming one that exists.
        renamed.follow(slide);
        keep_used_states(slide, &group, &had);
        if aspects.contains(&ComponentAspect::Other)
            && let Some(copy) = slide.component_copies.iter_mut().find(|c| c.group == group)
        {
            copy.moved.remove(&part);
        }
        true
    }

    /// Make a copy the same as its component again in `aspects`: `object` alone, or every
    /// part of `group`. With every aspect and no object, the parts deleted from the copy come
    /// back too, and so do the component's triggers, in place of the ones edited here. Returns
    /// whether anything changed.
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
        let fit = copy_fit(&content.objects, objects, &copy);
        copy.triggers = trigger_places(&copy, triggers, &content.triggers, &[]);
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
        order_and_insert(objects, &copy, &order, None, fresh);
        groups.retain(|g| g.id != copy.group);
        groups.extend(content.group);
        for (link, trigger) in copy.triggers.iter_mut().zip(content.triggers) {
            if let Some(slot) = link.and_then(|at| triggers.get_mut(at)) {
                *slot = trigger;
            } else {
                *link = Some(triggers.len());
                triggers.push(trigger);
            }
        }
        if let Some(slot) = slide.component_copies.get_mut(index) {
            *slot = copy;
        }
        *slide != was
    }
}
