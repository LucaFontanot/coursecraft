//! Masters and layouts (catalog page `masters.md`): each master's colours, fonts and
//! background, found from a slide's layout GUID, and the objects a master and its layout
//! draw on every slide made from the layout.

use std::collections::{HashMap, HashSet};

use craft_opc::Package;
use serde_json::{Map, Value, json};

use super::colors::{Palette, resolve, to_hex};
use super::context::{Ctx, soft_part};
use super::objects::{self, SlideCx};
use super::text::Fonts;
use super::timeline;
use super::triggers::{self, SlideInfo};
use super::values::g;
use crate::model::{Bg, Element, Item, Layout, SolidFill};

/// Masters' colours, fonts and backgrounds, found from each layout's GUID.
pub(crate) struct Masters {
    list: Vec<(Palette, Fonts, Background)>,
    /// Layout GUID → (master index, the layout's own background, layout index).
    by_layout: HashMap<String, (usize, Background, usize)>,
    fallback: (Palette, Fonts, Background),
    /// The masters' and layouts' parts, for their own objects.
    master_parts: Vec<Item>,
    layout_parts: Vec<Item>,
}

/// A slide's, layout's or master's background: its colour and, for a gradient, the
/// `background_fill` drawn over it (the colour is then the gradient's first stop).
#[derive(Clone, Default)]
pub(crate) struct Background {
    pub(crate) color: Option<String>,
    pub(crate) fill: Option<Value>,
}

impl Background {
    /// A part's background (`bg › solidFill` or `bg › gradFill`), with a note to
    /// report when the gradient is drawn other than as written.
    pub(crate) fn of(root: &Item, palette: &Palette) -> (Self, Option<String>) {
        if let Some((fill, note)) = objects::gradient(root.child("bg"), palette) {
            let color = objects::fill(root.child("bg"), palette)
                .flatten()
                .map(to_hex);
            return (
                Self {
                    color,
                    fill: Some(fill),
                },
                note,
            );
        }
        let color = root
            .first::<Bg>()
            .and_then(|b| b.first::<SolidFill>())
            .and_then(|f| resolve(&f.children, palette))
            .map(to_hex);
        (Self { color, fill: None }, None)
    }

    fn is_empty(&self) -> bool {
        self.color.is_none() && self.fill.is_none()
    }

    /// Put the colour and fill on a slide or master object.
    pub(crate) fn apply(&self, s: &mut Map<String, Value>) {
        if let Some(c) = &self.color {
            s.insert("background".into(), json!(c));
        }
        if let Some(f) = &self.fill {
            s.insert("background_fill".into(), f.clone());
        }
    }
}

/// Give a slide the background its layout or master paints when it has none of its own.
pub(crate) fn with_background(mut slide: Value, background: &Background) -> Value {
    if let Some(s) = slide.as_object_mut()
        && !s.contains_key("background")
        && !s.contains_key("background_fill")
    {
        background.apply(s);
    }
    slide
}

impl Masters {
    pub(crate) fn read(pkg: &Package, story_part: &str) -> Self {
        let mut list = Vec::new();
        let mut by_layout = HashMap::new();
        let mut master_parts = Vec::new();
        let mut layout_parts = Vec::new();
        let theme = pkg
            .rels(story_part)
            .list
            .into_iter()
            .find(|r| r.kind() == "theme");
        if let Some(theme) = theme {
            for rel in pkg
                .rels(&theme.target)
                .list
                .iter()
                .filter(|r| r.kind() == "slideMaster")
                .take(200)
            {
                let Some(master) = soft_part(pkg, &rel.target) else {
                    continue;
                };
                let palette = Palette::from_master(&master);
                let (bg, _) = Background::of(&master, &palette);
                let fonts = Fonts::from_master(&master, &palette);
                list.push((palette, fonts, bg));
                master_parts.push(master);
                let idx = list.len().saturating_sub(1);
                for lrel in pkg
                    .rels(&rel.target)
                    .list
                    .iter()
                    .filter(|r| r.kind() == "slideLayout")
                    .take(500)
                {
                    if let Some(layout) = soft_part(pkg, &lrel.target) {
                        let bg = list
                            .get(idx)
                            .map(|m| Background::of(&layout, &m.0).0)
                            .unwrap_or_default();
                        let li = layout_parts.len();
                        // Slides name their layout by its `internalG`, or by `g`
                        // where the layout carries no `internalG`.
                        let keys = layout
                            .get::<Layout>()
                            .map(|l| [g(&l.internal_g), g(&l.g)])
                            .unwrap_or_default();
                        for key in keys.into_iter().flatten() {
                            by_layout
                                .entry(key.to_string())
                                .or_insert((idx, bg.clone(), li));
                        }
                        layout_parts.push(layout);
                    }
                }
            }
        }
        let fallback = list.first().cloned().unwrap_or_default();
        Self {
            list,
            by_layout,
            fallback,
            master_parts,
            layout_parts,
        }
    }

    /// Index of the master `layout` belongs to, for counting which master the
    /// slides use most.
    pub(crate) fn master_of(&self, layout: Option<&str>) -> Option<usize> {
        layout
            .and_then(|g| self.by_layout.get(g))
            .map(|(i, _, _)| *i)
    }

    /// The palette and fonts of master `index`.
    pub(crate) fn master(&self, index: usize) -> Option<(&Palette, &Fonts)> {
        self.list.get(index).map(|(p, f, _)| (p, f))
    }

    /// The palette, fonts and inherited background (the layout's, else the
    /// master's) for a slide on `layout`.
    pub(crate) fn for_layout(&self, layout: Option<&str>) -> (&Palette, &Fonts, &Background) {
        let found = layout.and_then(|g| self.by_layout.get(g));
        let entry = found
            .and_then(|(i, _, _)| self.list.get(*i))
            .unwrap_or(&self.fallback);
        let bg = found
            .map(|(_, bg, _)| bg)
            .filter(|bg| !bg.is_empty())
            .unwrap_or(&entry.2);
        (&entry.0, &entry.1, bg)
    }

    /// The layout index and the master and layout parts for a slide on `layout`.
    pub(crate) fn parts(&self, layout: Option<&str>) -> Option<(usize, &Item, &Item)> {
        let (mi, _, li) = layout.and_then(|g| self.by_layout.get(g))?;
        Some((
            *li,
            self.master_parts.get(*mi)?,
            self.layout_parts.get(*li)?,
        ))
    }
}

/// What a Story master and one of its layouts draw on every slide made from that
/// layout: the master's objects under the layout's (the published player shows both,
/// whatever `showMasterSp` says).
#[derive(Default)]
pub(crate) struct MasterParts {
    /// The CourseCraft master holding the objects that never change, when any.
    pub(crate) master: Option<Value>,
    /// Objects a master cannot hold: media, and objects that change state or move on a
    /// path (a master has no triggers). These are copied onto each slide's base layer
    /// instead, under the slide's own objects. Entrances, exits and timing stay on the
    /// master, which plays them on every slide from the slide's start.
    pub(crate) per_slide: Vec<Value>,
    /// The interactive groups the copied objects belong to (an object and the icons
    /// its states draw), added to each slide with them.
    pub(crate) per_slide_groups: Vec<Value>,
    /// The copied objects' own triggers (a layout's Back and Next buttons), added to
    /// each slide before the slide's own.
    pub(crate) per_slide_triggers: Vec<Value>,
}

/// Name the slide's master and add the master objects copied onto it (over its
/// picture background, under its own objects) with their interactive groups.
pub(crate) fn place_on_slide(slide: &mut Value, master: Option<&str>, parts: &MasterParts) {
    let Value::Object(s) = slide else { return };
    if let Some(mid) = master {
        s.insert("master".into(), json!(mid));
    }
    if !parts.per_slide.is_empty()
        && let Some(Value::Array(objs)) = s.get_mut("objects")
    {
        let at = usize::from(objs.first().is_some_and(super::slides::is_background));
        objs.splice(at..at, parts.per_slide.iter().cloned());
    }
    if !parts.per_slide_groups.is_empty()
        && let Value::Array(list) = s.entry("groups").or_insert_with(|| json!([]))
    {
        list.extend(parts.per_slide_groups.iter().cloned());
    }
    if !parts.per_slide_triggers.is_empty()
        && let Value::Array(list) = s.entry("triggers").or_insert_with(|| json!([]))
    {
        list.splice(0..0, parts.per_slide_triggers.iter().cloned());
    }
}

/// Whether a converted object needs a slide to play: media, objects that change
/// state, move or own triggers (`owners`), and members of an interactive group
/// (`interactive`).
fn plays(o: &Value, interactive: &HashSet<String>, owners: &HashSet<String>) -> bool {
    if o.get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| owners.contains(id))
    {
        return true;
    }
    if o.get("group")
        .and_then(Value::as_str)
        .is_some_and(|g| interactive.contains(g))
    {
        return true;
    }
    let media = o
        .get("kind")
        .and_then(|k| k.get("type"))
        .and_then(Value::as_str)
        .is_some_and(|t| matches!(t, "audio" | "video" | "lottie"));
    media
        || ["motion_paths", "states"]
            .iter()
            .any(|k| o.get(*k).is_some())
}

pub(crate) fn convert(
    cx: &mut Ctx<'_>,
    (master, layout): (&Item, &Item),
    slide_no: usize,
    id: &str,
    palette: &Palette,
    fonts: &Fonts,
    background: &Background,
) -> MasterParts {
    let mut scx = SlideCx::new(slide_no, palette, fonts);
    scx.in_master = true;
    let mut objs = objects::surface(cx, &mut scx, master.child("shapeLst"), None);
    objs.extend(objects::surface(
        cx,
        &mut scx,
        layout.child("shapeLst"),
        None,
    ));
    timeline::attach_paths(cx, &mut scx, &mut [&mut objs]);
    let interactive: HashSet<String> = scx
        .groups
        .iter()
        .filter(|g| g.get("interactive").and_then(Value::as_bool) == Some(true))
        .filter_map(|g| g.get("id").and_then(Value::as_str).map(str::to_string))
        .collect();
    let owners: HashSet<String> = scx
        .triggers
        .iter()
        .filter(|p| p.layer.is_none())
        .filter_map(|p| p.owner.clone())
        .collect();
    let (mut per_slide, objs): (Vec<Value>, Vec<Value>) = objs
        .into_iter()
        .partition(|o| plays(o, &interactive, &owners));
    // Objects on a master take no clicks, so only the copies' triggers are kept.
    let copied: HashSet<&str> = per_slide
        .iter()
        .filter_map(|o| o.get("id").and_then(Value::as_str))
        .collect();
    let info = SlideInfo {
        layer_ids: &[],
        slide_g: None,
        has_question: false,
        choices: &HashMap::new(),
    };
    let pending = std::mem::take(&mut scx.triggers);
    let per_slide_triggers: Vec<Value> = pending
        .iter()
        .filter(|p| p.layer.is_none() && p.owner.as_deref().is_some_and(|o| copied.contains(o)))
        .flat_map(|p| triggers::convert(cx, &scx, &info, p))
        .collect();
    // Groups stay with the master; a copied object draws on its own, except in an
    // interactive group, which goes to the slide with its members.
    for o in &mut per_slide {
        if let Value::Object(m) = o
            && !m
                .get("group")
                .and_then(Value::as_str)
                .is_some_and(|g| interactive.contains(g))
        {
            m.remove("group");
        }
    }
    let (per_slide_groups, rest): (Vec<Value>, Vec<Value>) =
        std::mem::take(&mut scx.groups).into_iter().partition(|g| {
            g.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| interactive.contains(id))
        });
    scx.groups = rest;
    if objs.is_empty() {
        return MasterParts {
            master: None,
            per_slide,
            per_slide_groups,
            per_slide_triggers,
        };
    }
    let used_groups: HashSet<&str> = objs
        .iter()
        .filter_map(|o| o.get("group").and_then(Value::as_str))
        .collect();
    let groups: Vec<Value> = std::mem::take(&mut scx.groups)
        .into_iter()
        .filter(|g| {
            g.get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| used_groups.contains(id))
        })
        .collect();
    let name = [layout, master]
        .iter()
        .filter_map(|e| e.attr("name"))
        .map(str::trim)
        .find(|n| !n.is_empty())
        .unwrap_or("Master");
    let mut s = Map::new();
    s.insert("id".into(), json!(id));
    s.insert(
        "title".into(),
        json!(name.chars().take(200).collect::<String>()),
    );
    background.apply(&mut s);
    s.insert("objects".into(), Value::Array(objs));
    if !groups.is_empty() {
        s.insert("groups".into(), Value::Array(groups));
    }
    MasterParts {
        master: Some(Value::Object(s)),
        per_slide,
        per_slide_groups,
        per_slide_triggers,
    }
}
