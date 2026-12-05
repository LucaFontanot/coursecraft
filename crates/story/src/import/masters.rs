//! Masters and layouts (catalog page `masters.md`): each master's colours, fonts and
//! background, found from a slide's layout GUID, and the objects and triggers a master and
//! its layout draw and run on every slide made from the layout.

use std::collections::{HashMap, HashSet};

use craft_opc::Package;
use serde_json::{Map, Value, json};

use super::colors::{Palette, resolve, to_hex};
use super::context::{Ctx, soft_part};
use super::objects::{self, PendingTrigger, SlideCx};
use super::text::Fonts;
use super::timeline;
use super::triggers::{self, SlideInfo};
use super::values::g;
use crate::NoteKind;
use crate::model::{Bg, Element, Item, Layout, SolidFill};

/// Masters' colours, fonts and backgrounds, found from each layout's GUID.
pub(crate) struct Masters {
    list: Vec<(Palette, Fonts, Option<String>)>,
    /// Layout GUID → (master index, the layout's own background colour, layout index).
    by_layout: HashMap<String, (usize, Option<String>, usize)>,
    fallback: (Palette, Fonts, Option<String>),
    /// The masters' and layouts' parts, for their own objects.
    master_parts: Vec<Item>,
    layout_parts: Vec<Item>,
}

/// A part's solid background colour (`bg › solidFill`), as `#RRGGBB`.
pub(crate) fn bg_color(root: &Item, palette: &Palette) -> Option<String> {
    root.first::<Bg>()
        .and_then(|b| b.first::<SolidFill>())
        .and_then(|f| resolve(&f.children, palette))
        .map(to_hex)
}

/// Give a slide the background its layout or master paints when it has none of its own.
pub(crate) fn with_background(mut slide: Value, background: Option<&str>) -> Value {
    if let (Some(bg), Some(s)) = (background, slide.as_object_mut())
        && !s.contains_key("background")
    {
        s.insert("background".into(), json!(bg));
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
                let bg = bg_color(&master, &palette);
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
                        let bg = list.get(idx).and_then(|m| bg_color(&layout, &m.0));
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
    pub(crate) fn for_layout(&self, layout: Option<&str>) -> (&Palette, &Fonts, Option<&str>) {
        let found = layout.and_then(|g| self.by_layout.get(g));
        let entry = found
            .and_then(|(i, _, _)| self.list.get(*i))
            .unwrap_or(&self.fallback);
        let bg = found
            .and_then(|(_, bg, _)| bg.as_deref())
            .or(entry.2.as_deref());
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

/// Name the slide's master. The master's objects, groups and triggers stay on the
/// CourseCraft master, which plays them on every slide that uses it.
pub(crate) fn place_on_slide(slide: &mut Value, master: Option<&str>) {
    if let (Value::Object(s), Some(mid)) = (slide, master) {
        s.insert("master".into(), json!(mid));
    }
}

/// Whether a converted master trigger names a layer: a master has none, so such a
/// trigger cannot play there.
fn names_a_layer(t: &Value) -> bool {
    let action = t.get("action");
    action
        .and_then(|a| a.get("action"))
        .and_then(Value::as_str)
        .is_some_and(|a| matches!(a, "show_layer" | "hide_layer"))
        || action
            .and_then(|a| a.get("timeline"))
            .is_some_and(|tl| tl.get("layer").is_some())
        || t.get("when").and_then(|w| w.get("layer")).is_some()
}

/// What a Story master and one of its layouts draw and do on every slide made from
/// the layout, as one CourseCraft master: the master's objects under the layout's
/// (the published player shows both, whatever `showMasterSp` says), their groups, and
/// the master's triggers, then the layout's, then those its objects own. `None` when
/// the layout and its master have neither objects nor triggers.
pub(crate) fn convert(
    cx: &mut Ctx<'_>,
    (master, layout): (&Item, &Item),
    slide_no: usize,
    id: &str,
    palette: &Palette,
    fonts: &Fonts,
    background: Option<&str>,
) -> Option<Value> {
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
    let own: Vec<PendingTrigger<'_>> = [master, layout]
        .into_iter()
        .flat_map(objects::trigger_list)
        .map(|trig| PendingTrigger {
            layer: None,
            owner: None,
            choice: None,
            trig,
        })
        .collect();
    scx.triggers.splice(0..0, own);
    let info = SlideInfo {
        layer_ids: &[],
        slide_g: None,
        has_question: false,
        choices: &HashMap::new(),
    };
    let pending = std::mem::take(&mut scx.triggers);
    let mut trigs = Vec::new();
    for p in pending
        .iter()
        .filter(|p| p.layer.is_none() && p.choice.is_none())
    {
        for t in triggers::convert(cx, &scx, &info, p) {
            if names_a_layer(&t) {
                cx.report.note(
                    Some(slide_no),
                    NoteKind::Trigger,
                    "master or layout trigger that names a layer",
                );
            } else {
                trigs.push(t);
            }
        }
    }
    if objs.is_empty() && trigs.is_empty() {
        return None;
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
    if let Some(bg) = background {
        s.insert("background".into(), json!(bg));
    }
    s.insert("objects".into(), Value::Array(objs));
    if !groups.is_empty() {
        s.insert("groups".into(), Value::Array(groups));
    }
    if !trigs.is_empty() {
        s.insert("triggers".into(), Value::Array(trigs));
    }
    Some(Value::Object(s))
}
