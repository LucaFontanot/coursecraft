//! Slide objects: each element of a `shapeLst` becomes a CourseCraft object
//! (JSON in the course model's own shape), or a report note when it has no
//! equivalent yet. See `docs/formats/story/slides.md`.

use std::collections::{HashMap, HashSet};

use coursecraft_course::{MAX_OBJECT_FRAME_SIZE, shape_kind_for_ooxml};
use craft_drawingml::color::Rgba;
use craft_xml::El;
use serde_json::{Map, Value, json};

use crate::NoteKind;
use crate::color::{Palette, resolve, to_hex};
use crate::convert::Ctx;
use crate::text::{self, Fonts, RichText};
use crate::xml::{first_child, flag, guid, iso_duration_ms, ms, num, num_f32};

/// One trigger waiting for every object id on its slide to be known.
pub(crate) struct PendingTrigger<'a> {
    /// `None` for the base layer, `Some(i)` for layer `i`.
    pub(crate) layer: Option<usize>,
    /// The CourseCraft id of the object that owns the trigger, if an object does.
    pub(crate) owner: Option<String>,
    pub(crate) trig: &'a El,
}

/// A motion path waiting for its target object.
pub(crate) struct PendingPath {
    pub(crate) target_guid: String,
    pub(crate) path_guid: String,
    pub(crate) value: Value,
    /// A reversed straight path: the object starts at `offset` and arrives where it
    /// sits. Such a path started with its object can become part of the entrance.
    pub(crate) arrive: Option<Arrival>,
}

/// A reversed straight path, as [`fold_arrival`] needs it.
#[derive(Clone, Copy)]
pub(crate) struct Arrival {
    /// Where the object starts, relative to where it sits.
    pub(crate) offset: (f32, f32),
    pub(crate) duration_ms: u32,
    pub(crate) easing: &'static str,
}

/// Per-slide conversion state.
pub(crate) struct SlideCx<'a> {
    pub(crate) slide_no: usize,
    pub(crate) palette: &'a Palette,
    pub(crate) fonts: &'a Fonts,
    /// Source GUID → CourseCraft id, for objects, layers and groups on this slide.
    pub(crate) ids: HashMap<String, String>,
    /// Source motion-path GUID → (object id, path id).
    pub(crate) paths: HashMap<String, (String, String)>,
    /// Object id → its state names as CourseCraft stores them.
    pub(crate) states: HashMap<String, Vec<String>>,
    /// Object id → the variable an input object (slider, dial, text entry) writes.
    pub(crate) input_vars: HashMap<String, String>,
    /// Object id → the time its timeline starts, ms.
    pub(crate) starts: HashMap<String, u32>,
    pub(crate) groups: Vec<Value>,
    pub(crate) pending_paths: Vec<PendingPath>,
    pub(crate) triggers: Vec<PendingTrigger<'a>>,
    /// Converting a master's and layout's own objects: layout placeholders are
    /// left out and ids start with `m`, so they never meet a slide's ids.
    pub(crate) in_master: bool,
    /// The slide layout's placeholders by GUID: a slide object linked to one by a
    /// `ph@g` child takes the alignment it leaves unset (`not`) from it.
    pub(crate) placeholders: HashMap<&'a str, &'a El>,
    counter: u32,
}

impl<'a> SlideCx<'a> {
    pub(crate) fn new(slide_no: usize, palette: &'a Palette, fonts: &'a Fonts) -> Self {
        Self {
            slide_no,
            palette,
            fonts,
            ids: HashMap::new(),
            paths: HashMap::new(),
            states: HashMap::new(),
            input_vars: HashMap::new(),
            starts: HashMap::new(),
            groups: Vec::new(),
            pending_paths: Vec::new(),
            triggers: Vec::new(),
            in_master: false,
            placeholders: HashMap::new(),
            counter: 0,
        }
    }

    /// A fresh id on this slide (`{prefix}{n}`), remembered under `source` when given.
    pub(crate) fn new_id(&mut self, prefix: &str, source: Option<&str>) -> String {
        self.counter = self.counter.saturating_add(1);
        let m = if self.in_master { "m" } else { "" };
        let id = format!("{m}{prefix}{}", self.counter);
        if let Some(g) = source {
            self.ids.insert(g.to_string(), id.clone());
        }
        id
    }
}

/// Convert every object of one `shapeLst` (a slide's base layer or one layer).
pub(crate) fn surface<'a>(
    cx: &mut Ctx<'_>,
    scx: &mut SlideCx<'a>,
    shape_list: Option<&'a El>,
    layer: Option<usize>,
) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(list) = shape_list else { return out };
    let stored: Vec<&El> = list.elements().take(cx.limits.max_objects).collect();
    let children = draw_order(&stored);
    // Groups first, so members can name the group whatever order they are stored in.
    for el in &children {
        if el.name == "group" {
            let id = scx.new_id("group", guid(el, "g"));
            let name = el.attr("name").unwrap_or_default();
            scx.groups
                .push(json!({ "id": id, "name": clip(name, 200) }));
        }
    }
    let group_els: HashMap<&str, &El> = children
        .iter()
        .filter(|e| e.name == "group")
        .filter_map(|e| guid(e, "g").map(|g| (g, *e)))
        .collect();
    for el in children {
        if el.name == "group" {
            collect_triggers(scx, el, layer, None);
            continue;
        }
        // A layout's placeholders shape the slides made from it; they are not drawn.
        if scx.in_master && matches!(el.name.as_str(), "ph" | "btnPh") {
            continue;
        }
        if let Some(mut obj) = object(cx, scx, el) {
            inherit_group_animation(cx, scx, el, &group_els, &mut obj);
            let owner = obj.get("id").and_then(Value::as_str).map(str::to_string);
            collect_triggers(scx, el, layer, owner);
            out.push(obj);
        }
    }
    out
}

/// A group's entrance and exit play on the members that have none of their own,
/// from the nearest group up the tree that has one. CourseCraft groups carry no
/// animation, and a group is shown when its first member starts (its own timing
/// context is not kept up to date), so the members keep their own timing.
fn inherit_group_animation(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    el: &El,
    groups: &HashMap<&str, &El>,
    obj: &mut Value,
) {
    let Value::Object(obj) = obj else { return };
    for (key, field) in [("entr", "entrance"), ("exit", "exit")] {
        if obj.contains_key(field) {
            continue;
        }
        let mut parent = guid(el, "parentG");
        // Bounded walk: a malformed file may loop its parents.
        for _ in 0..32 {
            let Some(group) = parent.and_then(|g| groups.get(g)) else {
                break;
            };
            if let Some(a) = group
                .child("animEffect")
                .and_then(|a| a.child(key))
                .and_then(first_child)
            {
                obj.insert(field.into(), animation(cx, scx, a));
                break;
            }
            parent = guid(group, "parentG");
        }
    }
}

/// Order a `shapeLst` for drawing, back to front. Group members are stored as
/// siblings naming their group in `parentG`, and `zOrder` counts within the parent,
/// so the order is a walk of the group tree with each level sorted by `zOrder`.
/// Elements the walk does not reach keep their stored order at the end.
fn draw_order<'a>(stored: &[&'a El]) -> Vec<&'a El> {
    let z = |e: &El| {
        e.attr("zOrder")
            .and_then(|v| v.trim().parse::<i64>().ok())
            .unwrap_or(i64::MAX)
    };
    let groups: HashSet<&str> = stored
        .iter()
        .filter(|e| e.name == "group")
        .filter_map(|e| guid(e, "g"))
        .collect();
    let mut roots: Vec<usize> = Vec::new();
    let mut members: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, e) in stored.iter().enumerate() {
        match guid(e, "parentG").filter(|p| groups.contains(p) && guid(e, "g") != Some(*p)) {
            Some(p) => members.entry(p).or_default().push(i),
            None => roots.push(i),
        }
    }
    let by_z = |list: &mut Vec<usize>| {
        list.sort_by_key(|i| stored.get(*i).map_or(i64::MAX, |e| z(e)));
    };
    by_z(&mut roots);
    for list in members.values_mut() {
        by_z(list);
    }
    let mut seen = vec![false; stored.len()];
    let mut out = Vec::with_capacity(stored.len());
    // Depth-first, with an explicit stack so hostile nesting cannot overflow it.
    let mut stack: Vec<usize> = roots.into_iter().rev().collect();
    while let Some(i) = stack.pop() {
        let (Some(e), Some(done)) = (stored.get(i), seen.get_mut(i)) else {
            continue;
        };
        if std::mem::replace(done, true) {
            continue;
        }
        out.push(*e);
        if e.name == "group"
            && let Some(list) = guid(e, "g").and_then(|g| members.get(g))
        {
            stack.extend(list.iter().rev());
        }
    }
    for (e, done) in stored.iter().zip(&seen) {
        if !done {
            out.push(*e);
        }
    }
    out
}

fn collect_triggers<'a>(
    scx: &mut SlideCx<'a>,
    el: &'a El,
    layer: Option<usize>,
    owner: Option<String>,
) {
    if let Some(list) = el.child("trigLst") {
        for trig in list.children("trig") {
            scx.triggers.push(PendingTrigger {
                layer,
                owner: owner.clone(),
                trig,
            });
        }
    }
}

/// Elements that belong to a question and are converted with it (or dropped with it).
pub(crate) fn is_question_part(name: &str) -> bool {
    name.ends_with("Intr") || name == "radio"
}

fn object(cx: &mut Ctx<'_>, scx: &mut SlideCx<'_>, el: &El) -> Option<Value> {
    let name = el.name.as_str();
    if is_question_part(name) {
        // Questions are read by the slide (convert.rs); their parts never become objects.
        return None;
    }
    if is_motion_path(name) {
        motion_path(cx, scx, el);
        return None;
    }
    let kind = match name {
        "textBox" | "ph" | "feedbackTextBox" => text_kind(scx, el)?,
        "pic" | "char" => image_kind(cx, scx, el)?,
        "sound" | "tts" => media_kind(cx, scx, el, "audio")?,
        "video" => media_kind(cx, scx, el, "video")?,
        "textEntry" => text_entry_kind(cx, scx, el)?,
        "slider" => slider_kind(cx, scx, el)?,
        "dial" => dial_kind(cx, scx, el)?,
        "line" => line_kind(scx, el),
        "importedVector" | "freeForm" => match vector_kind(scx, el) {
            Some(kind) => kind,
            None => {
                let what = readable_kind(name);
                cx.report.note(
                    Some(scx.slide_no),
                    NoteKind::Object,
                    format!("{what} object"),
                );
                return None;
            }
        },
        // An invisible click area: a transparent rectangle that still takes clicks.
        "clkAreaRect" => json!({ "type": "shape", "shape": "rectangle", "fill": "#00000000" }),
        "btnPh" if rich(scx, el).is_none_or(|t| t.is_blank()) => return None,
        _ => match shape_name(el) {
            Some(shape) => shape_kind(cx, scx, el, &shape),
            None => {
                let what = readable_kind(name);
                cx.report.note(
                    Some(scx.slide_no),
                    NoteKind::Object,
                    format!("{what} object"),
                );
                return None;
            }
        },
    };
    Some(finish(cx, scx, el, kind))
}

/// The common fields every object carries, around an already-built `kind`.
fn finish(cx: &mut Ctx<'_>, scx: &mut SlideCx<'_>, el: &El, mut kind: Value) -> Value {
    apply_normal_state(scx, el, &mut kind);
    let id = scx.new_id("obj", guid(el, "g"));
    let mut obj = Map::new();
    obj.insert("id".into(), json!(id));
    let name = el.attr("name").unwrap_or_default();
    if !name.is_empty() {
        obj.insert("name".into(), json!(clip(name, 200)));
    }
    if let Some(var) = kind.get("variable").and_then(Value::as_str) {
        scx.input_vars.insert(id.clone(), var.to_string());
    }
    obj.insert("kind".into(), kind);
    obj.insert("frame".into(), frame(el));
    let mut timing = timing(el);
    // An entrance played by paragraph starts when the first paragraph does, earlier
    // or later than the object's own start: the published player shows the object
    // with its first paragraph.
    let by_paragraph = el
        .child("animEffect")
        .and_then(|a| a.child("entr"))
        .and_then(first_child)
        .and_then(|e| e.attr("lvl"))
        .is_some_and(|l| l.starts_with("txt"));
    if by_paragraph && let Some(first) = paragraph_start(el) {
        let t = timing.get_or_insert_with(|| json!({}));
        if let Value::Object(m) = t {
            if first > 0 {
                m.insert("start_ms".into(), json!(first));
            } else {
                m.remove("start_ms");
            }
        }
    }
    if let Some(t) = timing {
        if let Some(start) = t.get("start_ms").and_then(Value::as_u64) {
            scx.starts
                .insert(id.clone(), u32::try_from(start).unwrap_or(u32::MAX));
        }
        obj.insert("timing".into(), t);
    }
    if let Some(r) = num_f32(el, "rot").filter(|r| *r > 0.0 && *r < 360.0) {
        obj.insert("rotation".into(), json!(r));
    }
    if let Some(anim) = el.child("animEffect") {
        for (key, field) in [("entr", "entrance"), ("exit", "exit")] {
            if let Some(a) = anim.child(key).and_then(first_child) {
                obj.insert(field.into(), animation(cx, scx, a));
            }
        }
    }
    if let Some(group) = guid(el, "parentG").and_then(|g| scx.ids.get(g))
        && group.starts_with("group")
    {
        obj.insert("group".into(), json!(group));
    }
    let states = states(scx, el, &obj);
    if !states.is_empty() {
        let names: Vec<String> = states
            .iter()
            .filter_map(|s| s.get("name").and_then(Value::as_str).map(str::to_string))
            .collect();
        scx.states.insert(id.clone(), names);
        obj.insert("states".into(), Value::Array(states));
    }
    if hidden_on_timeline(el) {
        // The eye on the timeline: hidden while editing and left out of the player.
        obj.insert("editor_hidden".into(), json!(true));
        obj.insert("initial_state".into(), json!("hidden"));
    } else if let Some(initial) = el.attr("initState").filter(|s| !s.is_empty()) {
        let initial = state_name(initial);
        if initial == "hidden" || scx.states.get(&id).is_some_and(|n| n.contains(&initial)) {
            obj.insert("initial_state".into(), json!(initial));
        }
    }
    Value::Object(obj)
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn readable_kind(name: &str) -> &str {
    match name {
        "freeForm" => "freeform shape",
        "importedVector" => "vector graphic",
        "table" => "table",
        "clkAreaRect" => "hotspot",
        "checkBox" => "checkbox",
        "webObject" | "web" => "web",
        other => other,
    }
}

/// The object's rectangle from `loc` (absolute slide pixels).
/// Hidden with the timeline's eye toggle: bit `0x20` of the object's `state` flags.
/// The published player leaves such an object out until a trigger shows it.
fn hidden_on_timeline(el: &El) -> bool {
    el.attr("state")
        .and_then(|s| s.parse::<u64>().ok())
        .is_some_and(|f| f & 0x20 != 0)
}

/// Text padding from `bounds`, the text area inside the object (`textMargin` plus
/// `margins`, with `-1` margins already resolved to the defaults), as distances
/// from the object's edges in slide pixels. `None` when it is missing or does not
/// fit inside the object.
fn text_insets(el: &El) -> Option<Value> {
    let loc = el.child("loc")?;
    let b = el.child("bounds")?;
    let w = (num_f32(loc, "r")? - num_f32(loc, "l")?).abs();
    let h = (num_f32(loc, "b")? - num_f32(loc, "t")?).abs();
    let (l, t, r, bt) = (
        num_f32(b, "l")?,
        num_f32(b, "t")?,
        num_f32(b, "r")?,
        num_f32(b, "b")?,
    );
    let ins = [l, t, w - r, h - bt];
    let ok = ins
        .iter()
        .all(|v| v.is_finite() && (0.0..=2_000.0).contains(v))
        && l + (w - r) < w
        && t + (h - bt) < h;
    let round = |v: f32| (v * 10.0).round() / 10.0;
    ok.then(|| {
        json!({ "left": round(ins[0]), "top": round(ins[1]), "right": round(ins[2]), "bottom": round(ins[3]) })
    })
}

pub(crate) fn frame(el: &El) -> Value {
    let loc = el.child("loc");
    let get = |k: &str| loc.and_then(|l| num_f32(l, k)).unwrap_or(0.0);
    let (l, t, r, b) = (get("l"), get("t"), get("r"), get("b"));
    let w = (r - l).abs().clamp(1.0, MAX_OBJECT_FRAME_SIZE);
    let h = (b - t).abs().clamp(1.0, MAX_OBJECT_FRAME_SIZE);
    json!({ "x": l.min(r), "y": t.min(b), "w": w, "h": h })
}

/// When the object shows on its timeline: `start`, and an end unless it stays to the end.
/// The earliest paragraph start (`parLst › p › tmCtxLst › paraTmCtx@start`), ms on
/// the slide's timeline.
fn paragraph_start(el: &El) -> Option<u32> {
    el.child("parLst")?
        .children("p")
        .take(1000)
        .filter_map(|p| p.child("tmCtxLst").and_then(first_child))
        .filter_map(|c| ms(c, "start"))
        .min()
}

fn timing(el: &El) -> Option<Value> {
    let ctx = el.child("tmCtxLst").and_then(first_child)?;
    let start = ms(ctx, "start").unwrap_or(0);
    let dur = ms(ctx, "dur").unwrap_or(0);
    let stays = flag(ctx, "untilEnd").unwrap_or(true) || flag(ctx, "alwysShw").unwrap_or(false);
    let mut t = Map::new();
    if start > 0 {
        t.insert("start_ms".into(), json!(start));
    }
    if !stays && dur > 0 {
        t.insert("end_ms".into(), json!(start.saturating_add(dur)));
    }
    (!t.is_empty()).then_some(Value::Object(t))
}

fn animation(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, effect: &El) -> Value {
    let (id, takes_side) = match effect.name.as_str() {
        "fade" => ("fade", false),
        "fly" => ("fly_in", true),
        "float" => ("rise", false),
        "growShrink" => ("grow", false),
        "wipe" => ("wipe", true),
        "split" => ("split", false),
        "wheel" => ("wheel", false),
        "zoom" => ("zoom", false),
        "spin" | "spinGrow" => ("spin", false),
        "swivel" => ("swivel", false),
        "bounce" => ("bounce", false),
        "shpMask" => ("shape", false),
        other => {
            cx.report.note(
                Some(scx.slide_no),
                NoteKind::Animation,
                format!("{other} effect played as fade"),
            );
            ("fade", false)
        }
    };
    let mut e = Map::new();
    e.insert("type".into(), json!(id));
    // `dir` is often `none` while `wd` holds the wipe's side.
    let dir = ["wd", "dir"]
        .iter()
        .find_map(|k| effect.attr(k).and_then(side));
    if takes_side && let Some(side) = dir {
        e.insert("from".into(), json!(side));
    }
    if id == "shape" {
        let shape = match effect.attr("mask") {
            Some("box") => "box",
            Some("diamond") => "diamond",
            Some("plus") => "plus",
            _ => "circle",
        };
        e.insert("shape".into(), json!(shape));
        let inout = if effect.attr("maskDir") == Some("in") {
            "in"
        } else {
            "out"
        };
        e.insert("inout".into(), json!(inout));
    }
    let duration = effect
        .attr("dur")
        .and_then(iso_duration_ms)
        .unwrap_or(500)
        .clamp(1, 60_000);
    json!({ "effect": e, "duration_ms": duration, "easing": easing(effect) })
}

fn side(code: &str) -> Option<&'static str> {
    Some(match code {
        "t" => "top",
        "b" => "bottom",
        "l" => "left",
        "r" => "right",
        "tl" => "top_left",
        "tr" => "top_right",
        "bl" => "bottom_left",
        "br" => "bottom_right",
        _ => return None,
    })
}

fn easing(el: &El) -> &'static str {
    match (el.attr("easingType"), el.attr("easingDir")) {
        (Some("lin") | None, _) | (_, Some("none")) => "linear",
        (_, Some("in")) => "ease_in",
        (_, Some("inOut" | "both")) => "ease_in_out",
        _ => "ease_out",
    }
}

fn rich(scx: &SlideCx<'_>, el: &El) -> Option<RichText> {
    rich_at(scx, el, 0)
}

/// [`rich`], following at most one placeholder link for the style of plain text.
fn rich_at(scx: &SlideCx<'_>, el: &El, depth: u8) -> Option<RichText> {
    if let Some(t) = el
        .child("parLst")
        .and_then(|pl| text::read_paragraphs(pl, scx.palette, scx.fonts))
        .filter(|t| !t.is_blank())
    {
        return Some(t);
    }
    for field in ["text", "fmtText"] {
        if let Some(f) = el.child(field)
            && let Some(t) = text::read(f, scx.palette, scx.fonts)
            && !t.is_blank()
        {
            return Some(t);
        }
    }
    // Text typed into a layout placeholder may be stored as plain text only; it
    // takes the placeholder's look (the style of the placeholder's own sample text).
    let plain = el.child_text("plain")?;
    let plain = plain.trim();
    if plain.is_empty() {
        return None;
    }
    let ph = placeholder(scx, el).filter(|_| depth == 0);
    let mut style = ph
        .and_then(|ph| rich_at(scx, ph, depth.saturating_add(1)))
        .map(|t| t.style)
        .unwrap_or_default();
    if let Some(defaults) = ph.and_then(|ph| ph.child("defaults")) {
        style.extend(text::defaults_style(defaults, scx.palette, scx.fonts));
    }
    Some(RichText {
        text: plain.chars().take(MAX_PLAIN_TEXT).collect(),
        style,
        runs: Vec::new(),
        paragraphs: Vec::new(),
    })
}

/// Longest plain-only text kept from one object.
const MAX_PLAIN_TEXT: usize = 10_000;

/// The layout placeholder `el` is made from, when it names one.
fn placeholder<'a>(scx: &SlideCx<'a>, el: &El) -> Option<&'a El> {
    let g = el.child("ph").and_then(|p| guid(p, "g"))?;
    scx.placeholders.get(g).copied()
}

/// `el`'s own value for `key`, else its placeholder's when `el` leaves it unset (`not`).
fn own_or_placeholder<'e>(el: &'e El, ph: Option<&'e El>, key: &str) -> Option<&'e str> {
    let set = |v: &&str| !v.is_empty() && *v != "not";
    el.attr(key)
        .filter(set)
        .or_else(|| ph.and_then(|p| p.attr(key)).filter(set))
}

fn valign(el: &El, ph: Option<&El>) -> Option<&'static str> {
    match own_or_placeholder(el, ph, "vertAlign")? {
        "m" | "ctr" => Some("middle"),
        "b" => Some("bottom"),
        _ => None,
    }
}

/// The element's own horizontal alignment, used when its paragraphs set none.
fn halign(el: &El, ph: Option<&El>) -> Option<&'static str> {
    match own_or_placeholder(el, ph, "horzAlign")? {
        "c" | "ctr" => Some("center"),
        "r" => Some("right"),
        _ => None,
    }
}

fn styled(mut t: RichText, el: &El, ph: Option<&El>) -> Map<String, Value> {
    if let Some(v) = valign(el, ph) {
        t.style.insert("valign".into(), json!(v));
    }
    if !t.style.contains_key("align")
        && let Some(a) = halign(el, ph)
    {
        t.style.insert("align".into(), json!(a));
    }
    if let Some(i) = text_insets(el) {
        t.style.insert("insets".into(), i);
    }
    let mut m = Map::new();
    m.insert("text".into(), json!(t.text));
    m.insert("style".into(), Value::Object(t.style));
    if !t.runs.is_empty() {
        m.insert("runs".into(), Value::Array(t.runs));
    }
    if !t.paragraphs.is_empty() {
        m.insert("paragraphs".into(), Value::Array(t.paragraphs));
    }
    m
}

fn text_kind(scx: &SlideCx<'_>, el: &El) -> Option<Value> {
    let t = rich(scx, el)?;
    let mut m = styled(t, el, placeholder(scx, el));
    m.insert("type".into(), json!("text"));
    Some(Value::Object(m))
}

/// The CourseCraft shape for an element, by its element name (and `prstGeom` child).
fn shape_name(el: &El) -> Option<String> {
    let tag = el.name.as_str();
    let ooxml = match tag {
        "btn" | "btnPh" | "feedBackBtn" | "rsltBtn" | "roundRect" => "roundRect",
        "oval" => "ellipse",
        "star" => "star5",
        "pentagonArrow" => "homePlate",
        "rectCallout" => "wedgeRectCallout",
        "roundRectCallout" | "origRoundRectCallout" => "wedgeRoundRectCallout",
        "multiply" => "mathMultiply",
        other => other,
    };
    let kind = shape_kind_for_ooxml(ooxml)?;
    serde_json::to_value(kind)
        .ok()?
        .as_str()
        .map(str::to_string)
}

/// `solidFill` / `noFill` / `gradFill` in `bG`: `Some(None)` is "no fill", `None` is
/// "not set here" (inherit the default).
fn fill(bg: Option<&El>, palette: &Palette) -> Option<Option<Rgba>> {
    let bg = bg?;
    if bg.child("noFill").is_some() {
        return Some(None);
    }
    if let Some(solid) = bg.child("solidFill") {
        return Some(resolve(solid, palette));
    }
    if let Some(grad) = bg.child("gradFill") {
        // A gradient is approximated by its first stop.
        let stop = grad.child("stops").and_then(|s| s.children("stop").next());
        return Some(stop.and_then(|s| resolve(s, palette)));
    }
    None
}

fn outline(bg: Option<&El>, palette: &Palette) -> Option<Value> {
    let bg = bg?;
    if bg.child("noLine").is_some() {
        return None;
    }
    let color = match bg.child("solidLine") {
        Some(line) => resolve(line, palette)?,
        // A gradient outline is approximated by its first stop.
        None => bg
            .child("gradLine")?
            .child("stops")
            .and_then(|s| s.children("stop").next())
            .and_then(|s| resolve(s, palette))?,
    };
    let width = bg
        .child("lineStyle")
        .and_then(|l| num_f32(l, "w"))
        .filter(|w| *w > 0.0)
        .unwrap_or(1.0)
        .clamp(0.25, 50.0);
    Some(json!({ "color": to_hex(color), "width": width }))
}

fn shape_kind(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, el: &El, shape: &str) -> Value {
    let bg = el.child("bG");
    let picture = bg.and_then(|b| b.child("picFill")).and_then(|p| {
        Some((
            cx.media_for(guid(p, "assetG"), scx.slide_no, "picture fill")?,
            flag(p, "tile") == Some(true),
        ))
    });
    let fill = match fill(bg, scx.palette) {
        Some(Some(c)) => to_hex(c),
        Some(None) => "#00000000".to_string(),
        None => to_hex(scx.palette.accent()),
    };
    let mut m = Map::new();
    m.insert("type".into(), json!("shape"));
    m.insert("shape".into(), json!(shape));
    m.insert("fill".into(), json!(fill));
    if let Some((src, tile)) = picture {
        let mode = if tile { "tile" } else { "stretch" };
        m.insert(
            "fill_style".into(),
            json!({ "type": "picture", "src": src, "mode": mode }),
        );
    }
    if let Some(o) = outline(bg, scx.palette) {
        m.insert("outline".into(), o);
    }
    if let Some(t) = rich(scx, el) {
        m.insert("text".into(), shape_text(t, el, placeholder(scx, el)));
    }
    if shape == "rounded_rectangle"
        && let Some(r) = corner_fraction(el)
    {
        m.insert("adjust".into(), json!([r]));
    }
    Value::Object(m)
}

/// A shape's text: the element's alignment when the paragraphs set none (buttons
/// centre by default), vertically centred unless the element says otherwise.
fn shape_text(t: RichText, el: &El, ph: Option<&El>) -> Value {
    let is_button = matches!(
        el.name.as_str(),
        "btn" | "btnPh" | "feedBackBtn" | "rsltBtn"
    );
    let mut st = styled(t, el, ph);
    if let Some(Value::Object(style)) = st.get_mut("style") {
        if is_button && !style.contains_key("align") {
            style.insert("align".into(), json!("center"));
        }
        if !style.contains_key("valign") {
            style.insert("valign".into(), json!("middle"));
        }
    }
    Value::Object(st)
}

/// Rounded corners (`rndC`) as the model's corner adjustment: a fraction of the
/// shorter side, `0.5` fully round. Corners given in pixels (`usePc="false"`) are
/// divided by the shorter side; the largest corner is kept.
fn corner_fraction(el: &El) -> Option<f32> {
    let c = el.child("rndC")?;
    let r = ["rTL", "rTR", "rBL", "rBR"]
        .iter()
        .filter_map(|k| num_f32(c, k))
        .filter(|v| v.is_finite() && *v >= 0.0)
        .fold(None, |acc: Option<f32>, v| {
            Some(acc.map_or(v, |a| a.max(v)))
        })?;
    let fraction = if flag(c, "usePc") == Some(false) {
        let loc = el.child("loc");
        let get = |k: &str| loc.and_then(|l| num_f32(l, k)).unwrap_or(0.0);
        let short = (get("r") - get("l")).abs().min((get("b") - get("t")).abs());
        if short < 1.0 {
            return None;
        }
        r / short
    } else {
        r
    };
    Some(fraction.clamp(0.0, 0.5))
}

/// A `Normal` state that carries its own copy of the object replaces the base
/// look: the published player draws the copy's fill and text, not the base's.
fn apply_normal_state(scx: &SlideCx<'_>, el: &El, kind: &mut Value) {
    let Some(copy) = el.child("stateLst").and_then(|list| {
        list.elements()
            .take(32)
            .find(|s| state_name(s.attr("name").unwrap_or_default()) == "normal")
            .and_then(|s| s.child("shapeLst"))
            .and_then(first_child)
    }) else {
        return;
    };
    let Value::Object(k) = kind else { return };
    match k.get("type").and_then(Value::as_str) {
        Some("shape") => {
            if k.get("fill_style").is_none() {
                match fill(copy.child("bG"), scx.palette) {
                    Some(Some(c)) => {
                        k.insert("fill".into(), json!(to_hex(c)));
                    }
                    Some(None) => {
                        k.insert("fill".into(), json!("#00000000"));
                    }
                    None => {}
                }
            }
            if let Some(t) = rich(scx, copy) {
                k.insert("text".into(), shape_text(t, el, placeholder(scx, el)));
            }
        }
        Some("text") => {
            if let Some(t) = rich(scx, copy) {
                for key in ["text", "style", "runs", "paragraphs"] {
                    k.remove(key);
                }
                k.extend(styled(t, el, placeholder(scx, el)));
            }
        }
        _ => {}
    }
}

fn line_kind(scx: &SlideCx<'_>, el: &El) -> Value {
    let loc = el.child("loc");
    let get = |k: &str| loc.and_then(|l| num_f32(l, k)).unwrap_or(0.0);
    let (w, h) = ((get("r") - get("l")).abs(), (get("b") - get("t")).abs());
    let shape = if h < 2.0 {
        "line_horizontal"
    } else if w < 2.0 {
        "line_vertical"
    } else {
        "line_diagonal_down"
    };
    let color = el
        .child("bG")
        .and_then(|bg| bg.child("solidLine"))
        .and_then(|l| resolve(l, scx.palette))
        .unwrap_or_else(|| scx.palette.text());
    json!({ "type": "shape", "shape": shape, "fill": to_hex(color) })
}

fn image_kind(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, el: &El) -> Option<Value> {
    let src = cx.media_for(guid(el, "assetG"), scx.slide_no, "picture")?;
    let alt = el
        .child_text("alt")
        .map(|a| a.trim().to_string())
        .filter(|a| !looks_like_path(a))
        .map(|a| clip(&a, 2_000))
        .unwrap_or_default();
    Some(json!({ "type": "image", "src": src, "alt": alt }))
}

/// Alt text that is only the file path the picture came from. Importers fill it in
/// from the source file, and a path names a machine and its user, so it is dropped.
fn looks_like_path(alt: &str) -> bool {
    let mut chars = alt.chars();
    let drive = matches!(
        (chars.next(), chars.next(), chars.next()),
        (Some(d), Some(':'), Some('\\' | '/')) if d.is_ascii_alphabetic()
    );
    drive || alt.starts_with(['/', '\\', '~']) || alt.starts_with("file:")
}

fn media_kind(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, el: &El, kind: &str) -> Option<Value> {
    let src = cx.media_for(guid(el, "assetG"), scx.slide_no, kind)?;
    let mut m = Map::new();
    m.insert("type".into(), json!(kind));
    m.insert("src".into(), json!(src));
    m.insert("autoplay".into(), json!(true));
    if let Some(props) = el.child("sndProps")
        && let Some(v) = num(props, "volume")
    {
        let v = (v / 100.0).clamp(0.0, 1.0);
        if v < 1.0 {
            m.insert("volume".into(), json!(v));
        }
    }
    Some(Value::Object(m))
}

fn variable_or_note(
    cx: &mut Ctx<'_>,
    scx: &SlideCx<'_>,
    g: Option<&str>,
    what: &str,
) -> Option<String> {
    let name = g.and_then(|g| cx.variable_name(g));
    if name.is_none() {
        cx.report.note(
            Some(scx.slide_no),
            NoteKind::Object,
            format!("{what} without a variable"),
        );
    }
    name
}

fn text_entry_kind(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, el: &El) -> Option<Value> {
    let variable = variable_or_note(
        cx,
        scx,
        guid(el, "createVarG").or(guid(el, "varG")),
        "text entry",
    )?;
    let placeholder = el
        .child_text("plain")
        .map(|p| clip(p.trim(), 500))
        .unwrap_or_default();
    let mut m = Map::new();
    m.insert("type".into(), json!("text_entry"));
    m.insert("variable".into(), json!(variable));
    if !placeholder.is_empty() {
        m.insert("placeholder".into(), json!(placeholder));
    }
    if flag(el, "multi") == Some(true) {
        m.insert("multiline".into(), json!(true));
    }
    if let Some(n) = el.attr_u32("maxLength").filter(|n| *n > 0) {
        m.insert("max_chars".into(), json!(n.min(100_000)));
    }
    Some(Value::Object(m))
}

fn range(lo: Option<f64>, hi: Option<f64>, default_hi: f64) -> (f64, f64) {
    let lo = lo.unwrap_or(0.0).clamp(-1.0e9, 1.0e9);
    let hi = hi.unwrap_or(default_hi).clamp(-1.0e9, 1.0e9);
    if hi > lo { (lo, hi) } else { (lo, lo + 1.0) }
}

fn slider_kind(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, el: &El) -> Option<Value> {
    let variable = variable_or_note(cx, scx, guid(el, "varG"), "slider")?;
    let track = el.child("track");
    let (min, max) = range(
        track.and_then(|t| num(t, "start")),
        track.and_then(|t| num(t, "end")),
        10.0,
    );
    Some(json!({ "type": "slider", "variable": variable, "min": min, "max": max, "step": 1.0 }))
}

fn dial_kind(cx: &mut Ctx<'_>, scx: &SlideCx<'_>, el: &El) -> Option<Value> {
    let data = el.child("dialData");
    let variable = variable_or_note(cx, scx, data.and_then(|d| guid(d, "varG")), "dial")?;
    let values = data.and_then(|d| d.child("values"));
    let (min, max) = range(
        values.and_then(|v| num(v, "start")),
        values.and_then(|v| num(v, "end")),
        10.0,
    );
    let step = data
        .and_then(|d| num(d, "increment"))
        .unwrap_or(1.0)
        .clamp(0.0, max - min);
    Some(json!({ "type": "dial", "variable": variable, "min": min, "max": max, "step": step }))
}

/// Built-in state names as CourseCraft spells them; custom names kept as written.
pub(crate) fn state_name(name: &str) -> String {
    match name {
        "Normal" => "normal".into(),
        "Hover" => "hover".into(),
        "Down" => "down".into(),
        "Visited" => "visited".into(),
        "Selected" => "selected".into(),
        "Disabled" => "disabled".into(),
        "Hidden" => "hidden".into(),
        other => clip(other.trim(), 64),
    }
}

/// States other than Normal, each as a `StateDef` carrying what differs from the
/// base object: text, fill or picture.
fn states(scx: &SlideCx<'_>, el: &El, base: &Map<String, Value>) -> Vec<Value> {
    let Some(list) = el.child("stateLst") else {
        return Vec::new();
    };
    let base_kind = base.get("kind");
    let mut out: Vec<Value> = Vec::new();
    for state in list.elements().take(32) {
        let name = state_name(state.attr("name").unwrap_or_default());
        if name.is_empty() || name == "normal" || name == "hidden" {
            continue;
        }
        if out
            .iter()
            .any(|s| s.get("name").and_then(Value::as_str) == Some(name.as_str()))
        {
            continue;
        }
        let mut def = Map::new();
        def.insert("name".into(), json!(name));
        if let Some(copy) = state.child("shapeLst").and_then(first_child) {
            state_overrides(scx, copy, base_kind, &mut def);
        }
        out.push(Value::Object(def));
    }
    out
}

fn state_overrides(
    scx: &SlideCx<'_>,
    copy: &El,
    base_kind: Option<&Value>,
    def: &mut Map<String, Value>,
) {
    let base_type = base_kind
        .and_then(|k| k.get("type"))
        .and_then(Value::as_str);
    if base_type == Some("shape")
        && let Some(Some(c)) = fill(copy.child("bG"), scx.palette)
    {
        let hex = to_hex(c);
        if base_kind
            .and_then(|k| k.get("fill"))
            .and_then(Value::as_str)
            != Some(hex.as_str())
        {
            def.insert("fill".into(), json!(hex));
        }
    }
    if matches!(base_type, Some("shape" | "text"))
        && let Some(t) = rich(scx, copy)
    {
        let base_text = match base_type {
            Some("shape") => base_kind
                .and_then(|k| k.get("text"))
                .and_then(|t| t.get("text")),
            _ => base_kind.and_then(|k| k.get("text")),
        };
        if base_text.and_then(Value::as_str) != Some(t.text.as_str()) {
            def.insert("text".into(), json!(t.text));
        }
    }
}

fn is_motion_path(name: &str) -> bool {
    matches!(
        name,
        "linePath" | "arcPath" | "turnPath" | "customPath" | "shapePath"
    )
}

/// A straight-line motion path becomes a relative two-point path on its target.
/// Curved and freeform paths are reported: their geometry is not decoded yet.
fn motion_path(cx: &mut Ctx<'_>, scx: &mut SlideCx<'_>, el: &El) {
    let (Some(target), Some(path)) = (guid(el, "shapeG"), guid(el, "g")) else {
        return;
    };
    if el.name != "linePath" {
        cx.report.note(
            Some(scx.slide_no),
            NoteKind::MotionPath,
            format!("{} path", el.name),
        );
        return;
    }
    let loc = el.child("loc");
    let get = |k: &str| loc.and_then(|l| num_f32(l, k)).unwrap_or(0.0);
    let (dx, dy) = (get("r") - get("l"), get("b") - get("t"));
    let duration = el
        .attr("aniDur")
        .and_then(iso_duration_ms)
        .unwrap_or(1000)
        .clamp(1, 60_000);
    // A reversed path runs from its far end back to where the object sits, so the
    // object arrives at its authored place.
    let reversed = flag(el, "reverse") == Some(true);
    let points = if reversed {
        json!([{ "x": dx, "y": dy }, { "x": 0.0, "y": 0.0 }])
    } else {
        json!([{ "x": 0.0, "y": 0.0 }, { "x": dx, "y": dy }])
    };
    let value = json!({
        "points": points,
        "duration_ms": duration,
        "easing": easing(el),
        "relative": true,
    });
    let arrive = reversed.then_some(Arrival {
        offset: (dx, dy),
        duration_ms: duration,
        easing: easing(el),
    });
    scx.pending_paths.push(PendingPath {
        target_guid: target.to_string(),
        path_guid: path.to_string(),
        value,
        arrive,
    });
}

/// Attach motion paths to the objects they move, once every object has an id.
pub(crate) fn attach_paths(
    cx: &mut Ctx<'_>,
    scx: &mut SlideCx<'_>,
    surfaces: &mut [&mut Vec<Value>],
) {
    for p in std::mem::take(&mut scx.pending_paths) {
        let Some(obj_id) = scx.ids.get(&p.target_guid).cloned() else {
            cx.report.note(
                Some(scx.slide_no),
                NoteKind::MotionPath,
                "path on an object that was not imported",
            );
            continue;
        };
        let Some(obj) = surfaces
            .iter_mut()
            .flat_map(|s| s.iter_mut())
            .find(|o| o.get("id").and_then(Value::as_str) == Some(obj_id.as_str()))
        else {
            continue;
        };
        if let Some(arrival) = p.arrive
            && let Some(i) = starter_trigger(scx, &obj_id, &p.path_guid)
            && fold_arrival(obj, arrival)
        {
            scx.triggers.remove(i);
            continue;
        }
        let path_id = scx.new_id("path", None);
        let mut value = p.value;
        if let Value::Object(m) = &mut value {
            m.insert("id".into(), json!(path_id));
        }
        if let Value::Object(o) = obj {
            match o.get_mut("motion_paths") {
                Some(Value::Array(list)) => list.push(value),
                _ => {
                    o.insert("motion_paths".into(), json!([value]));
                }
            }
        }
        scx.paths.insert(p.path_guid, (obj_id, path_id));
    }
}

/// The only trigger that uses path `path_guid`, when it is the object's own "move
/// when my timeline starts" with no delay, condition or other owner.
fn starter_trigger(scx: &SlideCx<'_>, obj_id: &str, path_guid: &str) -> Option<usize> {
    let uses = |t: &PendingTrigger<'_>| {
        t.trig
            .child("data")
            .and_then(|d| d.child("other"))
            .and_then(|o| guid(o, "motionPathG"))
            == Some(path_guid)
    };
    let mut found = scx.triggers.iter().enumerate().filter(|(_, t)| uses(t));
    let (i, t) = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let data = t.trig.child("data")?;
    let immediate = data
        .child("other")
        .and_then(|o| o.attr("time"))
        .and_then(iso_duration_ms)
        .unwrap_or(0)
        == 0;
    let unconditional = t
        .trig
        .child("condLst")
        .is_none_or(|c| c.elements().next().is_none());
    (t.owner.as_deref() == Some(obj_id)
        && data.attr("event") == Some("OnStart")
        && data.attr("action") == Some("Move")
        && flag(data, "enabled") != Some(false)
        && immediate
        && unconditional)
        .then_some(i)
}

/// Fold a path that brings the object in as it appears into its entrance, as the
/// published player does: a wipe that also travels is Peek in (from the wipe's
/// side), a fade or no entrance that travels is Float in (from where the object
/// comes). False, leaving the path as it is, for any other entrance.
fn fold_arrival(obj: &mut Value, a: Arrival) -> bool {
    let entrance = obj.get("entrance");
    let effect = entrance
        .and_then(|e| e.get("effect"))
        .and_then(|e| e.get("type"))
        .and_then(Value::as_str);
    let (dx, dy) = a.offset;
    let comes_from = if dx.abs() >= dy.abs() {
        if dx < 0.0 { "left" } else { "right" }
    } else if dy < 0.0 {
        "top"
    } else {
        "bottom"
    };
    let (id, from) = match effect {
        Some("wipe") => {
            let side = entrance
                .and_then(|e| e.get("effect"))
                .and_then(|e| e.get("from"))
                .and_then(Value::as_str)
                .filter(|s| matches!(*s, "left" | "right" | "top" | "bottom"))
                .unwrap_or(comes_from);
            ("peek", side.to_string())
        }
        Some("fade") | None => ("float", comes_from.to_string()),
        _ => return false,
    };
    let own = entrance
        .and_then(|e| e.get("duration_ms"))
        .and_then(Value::as_u64)
        .and_then(|d| u32::try_from(d).ok())
        .unwrap_or(0);
    let Value::Object(o) = obj else { return false };
    o.insert(
        "entrance".into(),
        json!({
            "effect": { "type": id, "from": from },
            "duration_ms": own.max(a.duration_ms).clamp(1, 60_000),
            "easing": a.easing,
        }),
    );
    true
}

/// Most points in one path outline (the model's limit).
const MAX_PATH_POINTS: usize = 2_000;
/// Most extra outlines (subpaths) kept from one vector graphic.
const MAX_SUBPATHS: usize = 200;
/// Samples per cubic segment used only to measure a curve's bounds.
const BOUNDS_STEPS: usize = 16;

/// One figure of a vector graphic as a Bézier chain: the start point, then each
/// segment's two controls and its end. A line repeats its ends as controls.
struct Figure {
    chain: Vec<(f32, f32)>,
    closed: bool,
}

/// A vector graphic stored as a GDI+-style path: `points/point@x,y` and a base64
/// `types` byte per point (0 starts a figure, 1 line, 3 Bézier, flag 0x80 closes it).
/// It becomes a `bezier` path, so the curves stay curves and are drawn at any size:
/// the first figure is the outline and the rest its `subpaths`, filled with the
/// even-odd rule so holes stay open. The curves' bounds are fitted to the frame.
fn vector_kind(scx: &SlideCx<'_>, el: &El) -> Option<Value> {
    let pts: Vec<(f32, f32)> = el
        .child("points")?
        .children("point")
        .take(20_000)
        .filter_map(|p| Some((num_f32(p, "x")?, num_f32(p, "y")?)))
        .collect();
    let types = decode_base64(el.child_text("types")?.trim())?;
    let mut figures: Vec<Figure> = figures(&pts, &types)
        .into_iter()
        .filter(|f| f.chain.len() >= 4)
        .take(MAX_SUBPATHS.saturating_add(1))
        .collect();
    for f in &mut figures {
        fit_points(f);
    }
    let (x0, y0, x1, y1) = chain_bounds(&figures)?;
    let (w, h) = ((x1 - x0).max(1e-3), (y1 - y0).max(1e-3));
    let fit = |f: &Figure| -> Vec<Value> {
        f.chain
            .iter()
            .map(|(x, y)| json!({ "x": ((x - x0) / w).clamp(0.0, 1.0), "y": ((y - y0) / h).clamp(0.0, 1.0) }))
            .collect()
    };
    let mut iter = figures.iter();
    let first = iter.next()?;
    let subpaths: Vec<Value> = iter
        .map(|f| json!({ "points": fit(f), "closed": f.closed }))
        .collect();
    let bg = el.child("bG");
    let fill = match fill(bg, scx.palette) {
        Some(Some(c)) => Some(to_hex(c)),
        Some(None) => None,
        None => Some(to_hex(scx.palette.text())),
    };
    let closed = first.closed || fill.is_some();
    let mut m = Map::new();
    m.insert("type".into(), json!("path"));
    m.insert("style".into(), json!("bezier"));
    m.insert("points".into(), Value::Array(fit(first)));
    if closed {
        m.insert("closed".into(), json!(true));
        if let Some(f) = fill {
            m.insert("fill".into(), json!(f));
        }
    }
    if !subpaths.is_empty() {
        m.insert("subpaths".into(), Value::Array(subpaths));
    }
    let outline =
        outline(bg, scx.palette).unwrap_or_else(|| json!({ "color": "#00000000", "width": 0.0 }));
    m.insert("outline".into(), outline);
    Some(Value::Object(m))
}

/// Split GDI+ path points into Bézier-chain figures. A malformed curve (fewer than
/// three points left) ends the figure with a line to its first point.
fn figures(pts: &[(f32, f32)], types: &[u8]) -> Vec<Figure> {
    let mut out: Vec<Figure> = Vec::new();
    let mut cur: Vec<(f32, f32)> = Vec::new();
    let mut i = 0usize;
    while let Some(&p) = pts.get(i) {
        let t = types.get(i).copied().unwrap_or(1);
        let mut last_flag = t;
        if t & 0x07 == 0 || cur.is_empty() {
            if cur.len() >= 4 {
                out.push(Figure {
                    chain: std::mem::take(&mut cur),
                    closed: false,
                });
            }
            cur.clear();
            cur.push(p);
            i = i.saturating_add(1);
        } else if let (3, Some(&c2), Some(&end)) = (
            t & 0x07,
            pts.get(i.saturating_add(1)),
            pts.get(i.saturating_add(2)),
        ) {
            cur.extend([p, c2, end]);
            last_flag = types.get(i.saturating_add(2)).copied().unwrap_or(t);
            i = i.saturating_add(3);
        } else {
            let from = cur.last().copied().unwrap_or(p);
            cur.extend([from, p, p]);
            i = i.saturating_add(1);
        }
        if last_flag & 0x80 != 0 && cur.len() >= 4 {
            out.push(Figure {
                chain: std::mem::take(&mut cur),
                closed: true,
            });
        }
    }
    if cur.len() >= 4 {
        out.push(Figure {
            chain: cur,
            closed: false,
        });
    }
    out
}

/// Keep a figure within the model's point limit. A longer one is sampled down to
/// straight segments, which keeps its shape roughly.
fn fit_points(f: &mut Figure) {
    if f.chain.len() <= MAX_PATH_POINTS {
        return;
    }
    let ends: Vec<(f32, f32)> = f.chain.iter().copied().step_by(3).collect();
    let step = ends.len().div_ceil(MAX_PATH_POINTS / 3).max(1);
    let kept: Vec<(f32, f32)> = ends.into_iter().step_by(step).collect();
    let mut chain = Vec::with_capacity(kept.len().saturating_mul(3));
    for (i, p) in kept.iter().enumerate() {
        match chain.last().copied() {
            Some(from) if i > 0 => chain.extend([from, *p, *p]),
            _ => chain.push(*p),
        }
    }
    f.chain = chain;
}

/// The bounds of the drawn curves (not of their control points).
fn chain_bounds(figures: &[Figure]) -> Option<(f32, f32, f32, f32)> {
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    let mut grow = |(x, y): (f32, f32)| {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    };
    for f in figures {
        let Some(&start) = f.chain.first() else {
            continue;
        };
        grow(start);
        let mut from = start;
        for &[c1, c2, end] in f.chain.get(1..).unwrap_or_default().as_chunks::<3>().0 {
            for s in 1..=BOUNDS_STEPS {
                grow(cubic(from, c1, c2, end, s as f32 / BOUNDS_STEPS as f32));
            }
            from = end;
        }
    }
    (x0 <= x1 && y0 <= y1).then_some((x0, y0, x1, y1))
}

fn cubic(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let u = 1.0 - t;
    let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
    (
        a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
        a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
    )
}

/// Standard base64 (RFC 4648), padding optional; `None` on any other character.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len().saturating_mul(3) / 4);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in text.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((acc >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use craft_xml::parse;

    use super::{draw_order, looks_like_path};

    #[test]
    fn group_members_draw_in_tree_order_by_z() {
        // A group holding a card (z 0) and a nested group (z 1) whose members are
        // stored before the card.
        let list = parse(
            br#"<shapeLst>
  <textBox g="t" zOrder="0" />
  <oval g="dot" parentG="inner" zOrder="0" />
  <pic g="icon" parentG="inner" zOrder="1" />
  <roundRect g="card" parentG="outer" zOrder="0" />
  <group g="inner" parentG="outer" zOrder="1" />
  <group g="outer" zOrder="2" />
  <textBox g="late" zOrder="1" />
  <oval g="orphan" parentG="missing" />
</shapeLst>"#,
        )
        .unwrap();
        let stored: Vec<_> = list.elements().collect();
        let order: Vec<&str> = draw_order(&stored)
            .iter()
            .map(|e| e.attr("g").unwrap())
            .collect();
        assert_eq!(
            order,
            [
                "t", "late", "outer", "card", "inner", "dot", "icon", "orphan"
            ]
        );
    }

    #[test]
    fn file_paths_are_not_alt_text() {
        for path in [
            "/home/someone/logo.png",
            "C:\\Users\\someone\\pic.jpg",
            "\\\\server\\share\\a.png",
            "file:///tmp/a.png",
            "~/a.png",
        ] {
            assert!(looks_like_path(path), "{path}");
        }
        for alt in ["A dot", "Logo of the company", "3:4 ratio chart", "and/or"] {
            assert!(!looks_like_path(alt), "{alt}");
        }
    }
}
