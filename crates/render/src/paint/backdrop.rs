//! Blend modes and backdrop blur.
//!
//! The painter only lays meshes over each other, so an object that mixes with what is beneath
//! it is worked out on the processor: the items beneath it and the object itself are drawn
//! into small images over the object's bounds, mixed there, and the result is painted as one
//! picture.
//!
//! That is slow, so the picture and the images it was mixed from are kept with a copy of what
//! went into them, and each is made again only when its own part has changed. Places are
//! measured from the slide's corner: panning the slide changes nothing. While the content
//! changes from pass to pass the mix is worked out in a small image; the full one follows once
//! it rests. Still pictures are always made in full.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use coursecraft_course::{Backdrop, BlendMode, Color, MAX_BACKDROPS_PER_SLIDE, Rgba, Theme};
use egui::{Color32, Painter, Pos2, Rect, Vec2, pos2, vec2};

use super::{
    Highlight, group_transformed_bounds, items_drawn_bounds, rect_is_finite, visual_media,
};
use crate::compose::{DrawItem, Hit, ObjectFx, Visual};
use crate::layout::SlideTransform;
use crate::media::{MediaCache, MediaFetch, MediaSource};
use crate::offscreen::{ItemRasterizer, ItemsView};

/// Longest side of the image the mix is worked out in.
const MAX_SIDE: f32 = 2048.0;

/// Most pixels in a sharp blend working image before it is coarsened: a whole slide on a screen
/// with two pixels per point stays sharp.
const MAX_WORK_PIXELS: f32 = 2048.0 * 1152.0;

/// Most pixels in a blurred backdrop working image before it is coarsened: a card of 512 by 512
/// points on a screen with two pixels per point is not.
const MAX_BLUR_PIXELS: f32 = 1024.0 * 1024.0;

/// Longest side of that image while the content keeps changing.
const REDUCED_SIDE: f32 = 256.0;

/// Passes the content must rest before the full image is made again.
const SETTLE_PASSES: u64 = 6;
/// The same in seconds: an idle host paints only a few passes a second.
const SETTLE_SECS: f64 = 0.25;

/// An object too large for one image is drawn where it shows, in steps of this many pixels.
const CELL: f32 = 256.0;

/// Widest half window of one blur pass, in image pixels.
const MAX_HALF_WINDOW: usize = 256;

/// Largest image kept for the next mix, in bytes.
const MAX_KEPT_BYTES: usize = 8 * 1024 * 1024;

/// Passes a picture may go unused before it is dropped. Several slides (the canvas, the
/// thumbnails) paint in one frame, and each paint call sweeps.
const KEEP_PASSES: u64 = 2;

/// Passes the drawing context may go unused before it is dropped with its decoded pictures.
const KEEP_RASTER_PASSES: u64 = 600;

const CACHE_ID: &str = "coursecraft-backdrop-cache";

/// What was painted for an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Painted {
    /// Nothing: draw the object as usual.
    Nothing,
    /// The blurred backdrop: draw the object over it.
    Backdrop,
    /// The object with its backdrop: it is done.
    Object,
}

/// What the painting needs beside the items.
pub(super) struct Scene<'a> {
    pub(super) painter: &'a Painter,
    pub(super) t: &'a SlideTransform,
    pub(super) highlight: &'a Highlight,
    pub(super) media: Option<(&'a MediaCache, &'a dyn MediaSource)>,
    pub(super) theme: Option<&'a Theme>,
    pub(super) slide_bg: Option<&'a Color>,
    pub(super) slide_bg_rgba: Option<Rgba>,
    pub(super) text_color: Color32,
    pub(super) accent_color: Color32,
    pub(super) offset: (f32, f32),
}

impl<'a> Scene<'a> {
    fn source(&self) -> Option<&'a dyn MediaSource> {
        self.media.map(|(_, source)| source)
    }
}

/// An item that mixes with what is beneath it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Mixing {
    pub(super) index: usize,
    /// Its place among the pieces of one object, for text shown piece by piece.
    piece: usize,
}

/// The items that mix with what is beneath them: those of the first objects that ask for it, up
/// to the limit for one slide. The pieces of one object count once, and an object counts
/// whether or not it shows now, so what one looks like never depends on another fading.
pub(super) fn mixing(items: &[DrawItem]) -> Vec<Mixing> {
    let mut found = Vec::new();
    let mut objects = 0;
    let mut last: Option<&Hit> = None;
    let mut piece = 0;
    for (index, item) in items.iter().enumerate() {
        if !can_mix(item) {
            continue;
        }
        if item.hit != Hit::None && last == Some(&item.hit) {
            piece += 1;
        } else {
            if objects == MAX_BACKDROPS_PER_SLIDE {
                break;
            }
            objects += 1;
            piece = 0;
            last = Some(&item.hit);
        }
        found.push(Mixing { index, piece });
    }
    found
}

/// Whether the item asks for something this module draws.
fn can_mix(item: &DrawItem) -> bool {
    item.backdrop.is_some_and(|look| {
        (look.blend != BlendMode::Normal && blends(&item.visual))
            || (look.blur > 0.0 && has_body(&item.visual))
    })
}

fn blends(visual: &Visual) -> bool {
    matches!(
        visual,
        Visual::Shape { .. }
            | Visual::Button { .. }
            | Visual::Text { .. }
            | Visual::Path(_)
            | Visual::Image { .. }
            | Visual::Icon(_)
    )
}

/// Whether [`silhouette`] finds a body in it.
fn has_body(visual: &Visual) -> bool {
    match visual {
        Visual::Shape { .. } | Visual::Button { .. } | Visual::Text { .. } => true,
        Visual::Path(path) => path.closed,
        _ => false,
    }
}

/// The item as a solid white body without text, outline or effects: where the blurred
/// backdrop shows. `None` for an item without a body.
fn silhouette(item: &DrawItem) -> Option<DrawItem> {
    let mut body = item.clone();
    body.backdrop = None;
    body.shadow = None;
    body.glow = None;
    if let Some(ga) = &mut body.group_anim {
        Arc::make_mut(ga).sample.tint = None;
    }
    let solid = |fx: &ObjectFx| ObjectFx {
        reflection: None,
        soft_edge: fx.soft_edge,
        effect_3d: fx.effect_3d.clone(),
    };
    match &mut body.visual {
        Visual::Shape {
            fill,
            fill_style,
            outline,
            text,
            hover_fill,
            down_fill,
            fx,
            ..
        } => {
            *fill = Color32::WHITE;
            *fill_style = None;
            *outline = None;
            *text = None;
            *hover_fill = None;
            *down_fill = None;
            *fx = solid(fx);
        }
        Visual::Button {
            label,
            runs,
            auto_ink,
            fill,
            fill_style,
            hover_fill,
            down_fill,
            icon,
            outline,
            fx,
            ..
        } => {
            label.clear();
            runs.clear();
            auto_ink.clear();
            *fill = Color32::WHITE;
            *fill_style = None;
            *hover_fill = None;
            *down_fill = None;
            *icon = None;
            *outline = None;
            *fx = solid(fx);
        }
        Visual::Text {
            runs,
            paragraphs,
            outline,
            fill,
            ..
        } => {
            runs.clear();
            paragraphs.clear();
            *outline = None;
            *fill = Some(Color32::WHITE);
        }
        Visual::Path(path) if path.closed => {
            path.fill = Some(Color32::WHITE);
            path.fill_style = None;
            path.outline = None;
            path.text = None;
        }
        _ => return None,
    }
    Some(body)
}

/// Whether the item shows something the images here cannot: a web page, a video that is or was
/// playing in its place, or an animated picture.
fn shows_live(item: &DrawItem, media: Option<(&MediaCache, &dyn MediaSource)>) -> bool {
    match &item.visual {
        Visual::Web { .. } => true,
        Visual::Video {
            playing,
            new_window: false,
            ..
        } => {
            *playing
                || matches!((&item.hit, media), (Hit::Object(id), Some((_, source)))
                    if source.video_frame(id).is_some())
        }
        visual => visual_media(visual)
            .zip(media)
            .is_some_and(|(src, (cache, _))| cache.plays_animation(src)),
    }
}

/// `bounds` grown to whole pixels, so the picture's pixels land on the screen's.
fn on_pixels(bounds: Rect, ppp: f32) -> Rect {
    grown_to(bounds, 1.0 / ppp)
}

/// `bounds` grown to a grid with cells of `cell` points.
fn grown_to(bounds: Rect, cell: f32) -> Rect {
    Rect::from_min_max(
        pos2(
            (bounds.min.x / cell).floor() * cell,
            (bounds.min.y / cell).floor() * cell,
        ),
        pos2(
            (bounds.max.x / cell).ceil() * cell,
            (bounds.max.y / cell).ceil() * cell,
        ),
    )
}

/// The items under `bounds`.
fn beneath<'a>(
    t: &SlideTransform,
    offset: (f32, f32),
    below: &'a [DrawItem],
    bounds: Rect,
) -> Vec<&'a DrawItem> {
    below
        .iter()
        .filter(|item| item.opacity > 0.0)
        .filter(|item| {
            // A moving group and a slide-wide effect reach further than their own frame.
            item.group_anim.is_some()
                || matches!(
                    item.visual,
                    Visual::Spotlight { .. } | Visual::DialogScrim { .. }
                )
                || items_drawn_bounds(t, std::slice::from_ref(*item), offset)
                    .is_some_and(|drawn| drawn.intersects(bounds))
        })
        .collect()
}

/// Where the slide is on the screen, split into whole pixels and the rest. The rest is rounded
/// to a quarter of a pixel, so the small noise of a pan does not change it.
fn split_place(place: f32, ppp: f32) -> (f32, f32) {
    let pixels = (place * ppp * 4.0).round() / 4.0;
    let whole = pixels.floor();
    (whole / ppp, (pixels - whole) / ppp)
}

/// How and where the images are drawn, beside the items in them.
#[derive(Clone, Debug, PartialEq)]
struct View {
    width: u32,
    height: u32,
    /// The part of the slide, measured from its corner's pixel.
    bounds: Rect,
    /// The rest of the slide's place that is no whole pixel.
    phase: Vec2,
    scale: f32,
    slide_size: Vec2,
    offset: (f32, f32),
    slide_bg: Option<Rgba>,
    text_color: Color32,
    accent_color: Color32,
    language: Option<String>,
    fonts: u64,
}

/// Some items as they are now.
struct Live<'a> {
    items: Vec<&'a DrawItem>,
    /// Which of them the pointer is over or presses.
    lights: Vec<(usize, bool)>,
    /// What the media source has for each picture in them.
    media: Vec<(&'a str, MediaFetch)>,
    /// The videos among them that cannot be played, with the message drawn on each.
    errors: Vec<(usize, &'a str)>,
    theme: Option<&'a coursecraft_course::Theme>,
}

impl<'a> Live<'a> {
    fn new(
        items: Vec<&'a DrawItem>,
        highlight: &Highlight,
        source: Option<&'a dyn MediaSource>,
        theme: Option<&'a coursecraft_course::Theme>,
    ) -> Self {
        let lit = |target: &Option<Hit>, item: &DrawItem| {
            item.hit != Hit::None && target.as_ref() == Some(&item.hit)
        };
        let lights = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                let pressed = lit(&highlight.pressed, item);
                (pressed || lit(&highlight.hovered, item)).then_some((i, pressed))
            })
            .collect();
        let media = source.map_or_else(Vec::new, |source| {
            items
                .iter()
                .filter_map(|item| visual_media(&item.visual))
                .map(|src| (src, source.get(src)))
                .collect()
        });
        let errors = source.map_or_else(Vec::new, |source| {
            items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| match &item.hit {
                    Hit::Object(id) => Some((i, source.video_error(id)?)),
                    _ => None,
                })
                .collect()
        });
        Self {
            items,
            lights,
            media,
            errors,
            theme,
        }
    }
}

/// Some items as they were when an image of them was drawn, without their own backdrops: an
/// object sees the ones beneath it plain, so stacked ones cost one drawing each.
struct Kept {
    items: Vec<DrawItem>,
    lights: Vec<(usize, bool)>,
    media: Vec<(String, MediaFetch)>,
    errors: Vec<(usize, String)>,
    theme: Option<coursecraft_course::Theme>,
}

impl Kept {
    fn new(live: &Live<'_>) -> Self {
        Self {
            items: live
                .items
                .iter()
                .map(|item| {
                    let mut item = (*item).clone();
                    item.backdrop = None;
                    item
                })
                .collect(),
            lights: live.lights.clone(),
            media: live
                .media
                .iter()
                .map(|(src, fetch)| ((*src).to_owned(), fetch.clone()))
                .collect(),
            errors: live
                .errors
                .iter()
                .map(|(i, text)| (*i, (*text).to_owned()))
                .collect(),
            theme: live.theme.cloned(),
        }
    }

    fn is(&self, live: &Live<'_>) -> bool {
        self.items.len() == live.items.len()
            && self.lights == live.lights
            && self.media.len() == live.media.len()
            && self.theme.as_ref() == live.theme
            && self
                .errors
                .iter()
                .map(|(i, text)| (*i, text.as_str()))
                .eq(live.errors.iter().copied())
            && self
                .items
                .iter()
                .zip(&live.items)
                .all(|(a, b)| same_but_backdrop(a, b))
            && self
                .media
                .iter()
                .zip(&live.media)
                .all(|((a, was), (b, now))| a == b && was == now)
    }
}

fn same_but_backdrop(a: &DrawItem, b: &DrawItem) -> bool {
    // Every field is named, so a new one cannot be forgotten here.
    let DrawItem {
        hit,
        rect,
        visual,
        dimmed,
        opacity,
        clip,
        rotation,
        flip_h,
        flip_v,
        shadow,
        glow,
        backdrop: _,
        media_time_ms,
        links,
        show_table_overflow,
        clip_rect,
        mark,
        is_state_extra,
        // It says nothing about how the item looks.
        owner: _,
        anim,
        group_anim,
        stretch,
    } = a;
    *rect == b.rect
        && *opacity == b.opacity
        && *dimmed == b.dimmed
        && *rotation == b.rotation
        && *flip_h == b.flip_h
        && *flip_v == b.flip_v
        && *media_time_ms == b.media_time_ms
        && *stretch == b.stretch
        && *is_state_extra == b.is_state_extra
        && *show_table_overflow == b.show_table_overflow
        && *clip == b.clip
        && *clip_rect == b.clip_rect
        && *mark == b.mark
        && *hit == b.hit
        && *anim == b.anim
        && *group_anim == b.group_anim
        && *shadow == b.shadow
        && *glow == b.glow
        && *links == b.links
        && *visual == b.visual
}

type Image = Arc<Vec<u8>>;

/// One mixed picture with what went into it.
struct Entry {
    view: View,
    look: Backdrop,
    reduced: bool,
    under: Arc<Kept>,
    own: Arc<Kept>,
    /// The images it was mixed from, unless they are too large to keep.
    behind_image: Option<Image>,
    own_image: Option<Image>,
    mask_image: Option<Image>,
    texture: egui::TextureHandle,
    used: u64,
}

/// The pictures of one object: one for each place it is painted at.
#[derive(Default)]
struct Slot {
    entries: Vec<Entry>,
    /// The latest pass that found the content changed, and the one before it.
    changed: Option<Moment>,
    changed_before: Option<Moment>,
}

/// A pass and its time in seconds.
#[derive(Clone, Copy)]
struct Moment {
    pass: u64,
    secs: f64,
}

impl Moment {
    fn now(ctx: &egui::Context) -> Self {
        Self {
            pass: ctx.cumulative_pass_nr(),
            secs: ctx.input(|i| i.time),
        }
    }

    /// Whether `self` is so soon after `earlier` that content which changed at both moves.
    fn follows(self, earlier: Self) -> bool {
        self.pass.saturating_sub(earlier.pass) <= SETTLE_PASSES
            && self.secs - earlier.secs <= SETTLE_SECS
    }
}

impl Slot {
    /// Note that the content is new at `now`. Returns whether it has been changing.
    fn note_change(&mut self, now: Moment) -> bool {
        // Two places painted in one pass are one change.
        if self.changed.is_none_or(|last| last.pass != now.pass) {
            self.changed_before = self.changed.replace(now);
        }
        self.changed_before
            .is_some_and(|before| now.follows(before))
    }

    fn rests(&self, now: Moment) -> bool {
        self.changed.is_none_or(|last| !now.follows(last))
    }
}

#[derive(Default)]
struct BackdropCache {
    slots: HashMap<(Hit, usize), Slot>,
    raster: Option<ItemRasterizer>,
    raster_used: u64,
    /// Images drawn so far.
    #[cfg(test)]
    drawn: usize,
}

type SharedCache = Arc<Mutex<BackdropCache>>;

fn existing_cache(ctx: &egui::Context) -> Option<SharedCache> {
    ctx.data(|d| d.get_temp::<SharedCache>(egui::Id::unique(CACHE_ID)))
}

fn shared_cache(ctx: &egui::Context) -> SharedCache {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<SharedCache>(egui::Id::unique(CACHE_ID))
            .clone()
    })
}

fn locked(cache: &SharedCache) -> std::sync::MutexGuard<'_, BackdropCache> {
    match cache.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

/// Paint the backdrop of `items[mixing.index]`, or the whole item when it blends. The items
/// before it are the ones beneath it.
pub(super) fn paint_backdrop(scene: &Scene<'_>, items: &[DrawItem], mixing: Mixing) -> Painted {
    let (Some(item), Some(below)) = (items.get(mixing.index), items.get(..mixing.index)) else {
        return Painted::Nothing;
    };
    let Some(look) = item.backdrop else {
        return Painted::Nothing;
    };
    if item.dimmed
        || item.opacity <= 0.0
        || !crate::design::paint_quality(scene.painter.ctx()).layered_effects
    {
        return Painted::Nothing;
    }
    paint_mixed(scene, below, item, look, mixing.piece).unwrap_or(Painted::Nothing)
}

#[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
fn paint_mixed(
    scene: &Scene<'_>,
    below: &[DrawItem],
    item: &DrawItem,
    look: Backdrop,
    piece: usize,
) -> Option<Painted> {
    let ctx = scene.painter.ctx();
    let ppp = {
        let p = scene.painter.pixels_per_point();
        if p.is_finite() && p > 0.0 { p } else { 1.0 }
    };
    let blend = look.blend != BlendMode::Normal && blends(&item.visual);
    let blur_shows = look.blur > 0.0 && has_body(&item.visual);

    // The slide as if its corner were on the screen's first pixel.
    let corner = scene.t.slide_rect().min;
    let (left, phase_x) = split_place(corner.x, ppp);
    let (top, phase_y) = split_place(corner.y, ppp);
    let (shift, phase) = (vec2(left, top), vec2(phase_x, phase_y));
    // The scale is worked out from the place too, so its last bits are noise as well.
    let scale = {
        let exact = scene.t.scale();
        let round = (exact * 16384.0).round() / 16384.0;
        if round > 0.0 { round } else { exact }
    };
    let slide_size = scene.t.slide_size();
    let slide = Rect::from_min_size(phase.to_pos2(), slide_size * scale);
    let t = SlideTransform::from_parts(scale, slide, slide_size);

    let drawn = {
        let base = items_drawn_bounds(&t, std::slice::from_ref(item), scene.offset)?;
        match item.group_anim.as_ref() {
            Some(ga) => group_transformed_bounds(&t, base, ga, scene.offset).expand(2.0),
            None => base.expand(2.0),
        }
    };
    let clip = {
        let clip = scene.painter.clip_rect().translate(-shift);
        if rect_is_finite(clip) { clip } else { slide }
    };
    if !rect_is_finite(drawn) || !drawn.intersects(clip) {
        return None;
    }
    let stills = crate::offscreen::draws_stills(ctx);
    let shown = if clip.expand(2.0).contains_rect(drawn) {
        drawn
    } else if stills {
        drawn.intersect(clip)
    } else {
        let cell = (CELL / ppp).min(clip.width().min(clip.height()).max(1.0));
        drawn.intersect(grown_to(clip.expand(cell * 0.5), cell))
    };
    let bounds = on_pixels(shown, ppp);
    let longest = bounds.width().max(bounds.height()) * ppp;
    if !rect_is_finite(bounds) || !bounds.is_positive() || !longest.is_finite() || longest < 1.0 {
        return None;
    }

    let under = beneath(&t, scene.offset, below, bounds);
    // What moves by itself is not in the images: draw plain rather than over a still of it.
    if shows_live(item, scene.media) || under.iter().any(|item| shows_live(item, scene.media)) {
        return None;
    }

    let max_pixels = if blur_shows {
        MAX_BLUR_PIXELS
    } else {
        MAX_WORK_PIXELS
    };
    let raw_pixels = (bounds.width() * ppp) * (bounds.height() * ppp);
    let area_scale = if raw_pixels > max_pixels && raw_pixels.is_finite() {
        (max_pixels / raw_pixels).sqrt()
    } else {
        1.0
    };
    let size = |limit: f32| {
        let eff_ppp = ppp * (limit / longest).min(1.0).min(area_scale);
        let side = |points: f32| (points * eff_ppp).round().clamp(1.0, MAX_SIDE) as u32;
        (side(bounds.width()), side(bounds.height()), eff_ppp)
    };
    let (width, height, _) = size(MAX_SIDE);
    let view = View {
        width,
        height,
        bounds,
        phase,
        scale,
        slide_size,
        offset: scene.offset,
        slide_bg: scene.slide_bg_rgba,
        text_color: scene.text_color,
        accent_color: scene.accent_color,
        language: crate::text_layout::text_language(ctx),
        fonts: crate::font::font_epoch(ctx),
    };
    let under = Live::new(under, scene.highlight, scene.source(), scene.theme);
    let own = Live::new(vec![item], scene.highlight, scene.source(), scene.theme);

    let now = Moment::now(ctx);
    let pass = now.pass;
    let cache = shared_cache(ctx);
    let mut cache = locked(&cache);
    let cache = &mut *cache;
    let slot = cache.slots.entry((item.hit.clone(), piece)).or_default();

    let paint = |texture: &egui::TextureHandle| {
        // The image is drawn at one zoom for both sides, the smaller one.
        let [w, h] = texture.size().map(|side| side as f32);
        let zoom = (w / bounds.width()).min(h / bounds.height());
        let uv = Rect::from_min_max(
            Pos2::ZERO,
            pos2(
                (bounds.width() * zoom / w).clamp(0.0, 1.0),
                (bounds.height() * zoom / h).clamp(0.0, 1.0),
            ),
        );
        scene
            .painter
            .image(texture.id(), bounds.translate(shift), uv, Color32::WHITE);
        Some(if blend {
            Painted::Object
        } else {
            Painted::Backdrop
        })
    };

    let found = slot
        .entries
        .iter()
        .position(|e| e.view == view && e.look == look && e.under.is(&under) && e.own.is(&own));
    let rests = slot.rests(now);
    if let Some(entry) = found.and_then(|i| slot.entries.get_mut(i))
        && (!entry.reduced || !rests)
    {
        entry.used = pass;
        if entry.reduced {
            ctx.request_repaint();
        }
        return paint(&entry.texture);
    }
    let changing = found.is_none() && slot.note_change(now);
    let reduced = changing && !stills && longest > REDUCED_SIDE;
    let (width, height, image_ppp) = size(if reduced { REDUCED_SIDE } else { MAX_SIDE });

    // Take over the images whose own part is the same.
    let alike = || {
        slot.entries
            .iter()
            .filter(|e| e.view == view && e.reduced == reduced)
    };
    let kept_under = slot.entries.iter().find(|e| e.under.is(&under));
    let kept_under = kept_under.map(|e| Arc::clone(&e.under));
    let kept_own = slot.entries.iter().find(|e| e.own.is(&own));
    let kept_own = kept_own.map(|e| Arc::clone(&e.own));
    let behind_image = alike()
        .filter(|e| e.under.is(&under))
        .find_map(|e| e.behind_image.clone());
    let own_image = alike()
        .filter(|_| blend)
        .filter(|e| e.own.is(&own))
        .find_map(|e| e.own_image.clone());
    let mask_image = alike()
        .filter(|_| blur_shows)
        .filter(|e| e.own.is(&own))
        .find_map(|e| e.mask_image.clone());
    let under = kept_under.unwrap_or_else(|| Arc::new(Kept::new(&under)));
    let own = kept_own.unwrap_or_else(|| Arc::new(Kept::new(&own)));

    let raster = cache.raster.get_or_insert_with(ItemRasterizer::new);
    cache.raster_used = pass;
    #[cfg(test)]
    let drawn_so_far = &mut cache.drawn;
    let mut draw = |items: &[DrawItem], media: &[(String, MediaFetch)], highlight: &Highlight| {
        #[cfg(test)]
        {
            *drawn_so_far += 1;
        }
        Arc::new(raster.draw(
            ctx,
            &ItemsView {
                t: &t,
                bounds,
                width,
                height,
                highlight,
                media: scene.source(),
                theme: scene.theme,
                slide_bg: scene.slide_bg,
                offset: scene.offset,
            },
            items,
            media,
        ))
    };
    let behind_image = behind_image.unwrap_or_else(|| {
        if under.items.is_empty() {
            Arc::new(vec![0; width as usize * height as usize * 4])
        } else {
            draw(&under.items, &under.media, scene.highlight)
        }
    });
    let own_image =
        own_image.or_else(|| blend.then(|| draw(&own.items, &own.media, scene.highlight)));
    let mask_image = mask_image.or_else(|| {
        let body = own.items.first().filter(|_| blur_shows)?;
        let body = silhouette(body)?;
        Some(draw(
            std::slice::from_ref(&body),
            &[],
            &Highlight::default(),
        ))
    });

    let zoom = (width as f32 / bounds.width()).min(height as f32 / bounds.height());
    let pixels = mix(
        &Layers {
            behind: &behind_image,
            ground: scene.slide_bg_rgba.map_or([255; 3], |c| [c.r, c.g, c.b]),
            slide: Rect::from_min_size(
                ((slide.min - bounds.min) * zoom).to_pos2(),
                slide.size() * zoom,
            ),
            own: own_image.as_ref().map(|image| image.as_slice()),
            mask: mask_image.as_ref().map(|image| image.as_slice()),
        },
        width as usize,
        height as usize,
        look.blend,
        half_window(look.blur * scale * image_ppp),
    )?;
    let texture = ctx.load_texture(
        "coursecraft-backdrop",
        egui::ColorImage {
            size: [width as usize, height as usize],
            source_size: vec2(width as f32, height as f32),
            pixels,
        },
        egui::TextureOptions::LINEAR,
    );
    if reduced {
        // Come back for the full one.
        ctx.request_repaint();
    }
    let painted = paint(&texture);
    let small = |image: &Image| image.len() <= MAX_KEPT_BYTES;
    if let Some(old) = found
        && old < slot.entries.len()
    {
        slot.entries.swap_remove(old);
    }
    slot.entries.push(Entry {
        view,
        look,
        reduced,
        under,
        own,
        behind_image: Some(behind_image).filter(small),
        own_image: own_image.filter(small),
        mask_image: mask_image.filter(small),
        texture,
        used: pass,
    });
    painted
}

/// Drop the pictures no paint call has used lately.
pub(super) fn evict_stale_backdrops(ctx: &egui::Context) {
    let Some(shared) = existing_cache(ctx) else {
        return;
    };
    let now = Moment::now(ctx);
    let pass = now.pass;
    let mut cache = locked(&shared);
    cache.slots.retain(|_, slot| {
        slot.entries
            .retain(|entry| entry.used.saturating_add(KEEP_PASSES) >= pass);
        !slot.entries.is_empty() || !slot.rests(now)
    });
    if cache.slots.is_empty() && cache.raster_used.saturating_add(KEEP_RASTER_PASSES) < pass {
        cache.raster = None;
        ctx.data_mut(|d| d.remove::<SharedCache>(egui::Id::unique(CACHE_ID)));
    }
}

/// How many images were drawn so far, and whether each kept picture is a reduced one.
#[cfg(test)]
pub(crate) fn backdrop_work(ctx: &egui::Context) -> (usize, Vec<bool>) {
    existing_cache(ctx).map_or((0, Vec::new()), |cache| {
        let cache = locked(&cache);
        let reduced = cache
            .slots
            .values()
            .flat_map(|slot| slot.entries.iter().map(|entry| entry.reduced))
            .collect();
        (cache.drawn, reduced)
    })
}

/// The half window of each of the three blur passes for a blur `radius` in image pixels.
fn half_window(radius: f32) -> usize {
    if radius.is_finite() && radius > 0.0 {
        ((radius / 2.0).round() as usize).clamp(1, MAX_HALF_WINDOW)
    } else {
        0
    }
}

/// The images to mix, as premultiplied RGBA bytes of one size.
struct Layers<'a> {
    behind: &'a [u8],
    /// The slide's colour under `behind`.
    ground: [u8; 3],
    /// Where the slide is in the images. There is no ground beside it.
    slide: Rect,
    /// The object itself, when it blends.
    own: Option<&'a [u8]>,
    /// Where the blurred backdrop shows, in its alpha.
    mask: Option<&'a [u8]>,
}

/// What to paint over the slide, premultiplied. `None` when an image has another size.
fn mix(
    layers: &Layers<'_>,
    width: usize,
    height: usize,
    blend: BlendMode,
    half: usize,
) -> Option<Vec<Color32>> {
    let count = width.checked_mul(height)?;
    let bytes = count.checked_mul(4)?;
    let fits = |image: Option<&[u8]>| image.is_none_or(|i| i.len() == bytes);
    if count == 0 || layers.behind.len() != bytes || !fits(layers.own) || !fits(layers.mask) {
        return None;
    }
    #[cfg(debug_assertions)]
    crate::media::test_counts::note_backdrop_pixels(count as u64);
    let behind: Vec<[u8; 4]> = layers
        .behind
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .map(|(i, &[r, g, b, a])| {
            let centre = pos2((i % width) as f32 + 0.5, (i / width) as f32 + 0.5);
            if !layers.slide.contains(centre) {
                return [r, g, b, a];
            }
            let under = |ground: u8| (u32::from(ground) * (255 - u32::from(a)) + 127) / 255;
            let [gr, gg, gb] = layers.ground;
            let [r, g, b] = [(r, gr), (g, gg), (b, gb)]
                .map(|(over, ground)| (u32::from(over) + under(ground)).min(255) as u8);
            [r, g, b, 255]
        })
        .collect();
    let blurred = layers
        .mask
        .map(|_| blur(behind.clone(), width, height, half));
    let pixel = |image: Option<&[u8]>, i: usize| -> [f32; 4] {
        image
            .and_then(|image| image.as_chunks::<4>().0.get(i))
            .map_or([0.0; 4], |p| p.map(|v| f32::from(v) / 255.0))
    };
    let out = behind
        .iter()
        .enumerate()
        .map(|(i, back)| {
            let [_, _, _, mask] = pixel(layers.mask, i);
            let own = pixel(layers.own, i);
            let alpha = own[3];
            let soft = blurred.as_ref().and_then(|b| b.get(i)).unwrap_or(back);
            // The backdrop the object lies on, premultiplied: blurred where its body is.
            let [sharp, soft] = [back, soft].map(|p| p.map(|v| f32::from(v) / 255.0));
            let ground = sharp[3] + (soft[3] - sharp[3]) * mask;
            let mut rgb = [0.0_f32; 3];
            for (c, value) in rgb.iter_mut().enumerate() {
                *value = (1.0 - alpha) * mask * soft[c];
                if alpha > 0.0 {
                    // Over nothing the object keeps its own colour.
                    *value += own[c] * (1.0 - ground);
                    if ground > 0.0 {
                        let under = ((sharp[c] + (soft[c] - sharp[c]) * mask) / ground).min(1.0);
                        *value += alpha * ground * blend.mix(under, (own[c] / alpha).min(1.0));
                    }
                }
            }
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let a = byte((1.0 - alpha) * mask * soft[3] + alpha);
            // Rounding must not leave a colour above its alpha.
            let [r, g, b] = rgb.map(|v| byte(v).min(a));
            Color32::from_rgba_premultiplied(r, g, b, a)
        })
        .collect();
    Some(out)
}

/// Three box passes each way, close to a Gaussian, with the edge pixels carried outwards.
fn blur(mut image: Vec<[u8; 4]>, width: usize, height: usize, half: usize) -> Vec<[u8; 4]> {
    if half == 0 || width == 0 || height == 0 {
        return image;
    }
    for _ in 0..3 {
        let turned = box_pass(&image, width, height, half);
        image = box_pass(&turned, height, width, half);
    }
    image
}

/// One box blur along the rows. The result is turned, columns as rows, so the next call blurs
/// the other way.
fn box_pass(image: &[[u8; 4]], width: usize, height: usize, half: usize) -> Vec<[u8; 4]> {
    let mut out = vec![[0_u8; 4]; image.len()];
    let window = 2 * half as u32 + 1;
    for (y, row) in image.chunks_exact(width).enumerate() {
        let last = width - 1;
        let mut sum = [0_u32; 4];
        let add = |sum: &mut [u32; 4], x: usize| {
            for (total, value) in sum.iter_mut().zip(row[x.min(last)]) {
                *total += u32::from(value);
            }
        };
        // The window around the first pixel: its left half is that pixel over and over.
        for _ in 0..half {
            add(&mut sum, 0);
        }
        for x in 0..=half {
            add(&mut sum, x);
        }
        for x in 0..width {
            if let Some(slot) = out.get_mut(x * height + y) {
                *slot = sum.map(|total| ((total + window / 2) / window) as u8);
            }
            add(&mut sum, x + half + 1);
            for (total, value) in sum.iter_mut().zip(row[x.saturating_sub(half)]) {
                *total = total.saturating_sub(u32::from(value));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blur_keeps_a_flat_image_and_spreads_an_edge() {
        let flat = vec![[10, 200, 30, 255]; 12 * 7];
        assert_eq!(blur(flat.clone(), 12, 7, 3), flat);
        // Black left half, white right half.
        let edge: Vec<[u8; 4]> = (0..40 * 5)
            .map(|i| if i % 40 < 20 { [0; 4] } else { [255; 4] })
            .collect();
        let soft = blur(edge, 40, 5, 2);
        assert_eq!(soft[0], [0; 4], "far from the edge");
        assert_eq!(soft[39], [255; 4]);
        assert!(soft[18][0] > 0 && soft[21][0] < 255, "{:?}", &soft[15..25]);
        assert!(
            soft[..40].windows(2).all(|w| w[0][0] <= w[1][0]),
            "it only rises"
        );
        // A window wider than the image, and a one-pixel image, are fine.
        assert_eq!(blur(vec![[7; 4]], 1, 1, MAX_HALF_WINDOW), [[7; 4]]);
    }

    #[test]
    fn a_multiplied_pixel_takes_the_colour_beneath_and_a_clear_one_stays_clear() {
        let layers = Layers {
            behind: &[0; 8],
            ground: [0, 128, 255],
            slide: Rect::from_min_size(Pos2::ZERO, vec2(2.0, 1.0)),
            own: Some(&[255, 255, 0, 255, 0, 0, 0, 0]),
            mask: None,
        };
        let out = mix(&layers, 2, 1, BlendMode::Multiply, 0).expect("mixed");
        assert_eq!(out[0], Color32::from_rgb(0, 128, 0));
        assert_eq!(out[1], Color32::TRANSPARENT);
        assert!(mix(&layers, 3, 1, BlendMode::Multiply, 0).is_none());
    }

    #[test]
    fn beside_the_slide_an_object_keeps_its_own_colour() {
        let layers = Layers {
            behind: &[0; 8],
            ground: [0, 128, 255],
            slide: Rect::from_min_size(Pos2::ZERO, vec2(1.0, 1.0)),
            own: Some(&[255, 255, 0, 255, 255, 255, 0, 255]),
            mask: None,
        };
        let out = mix(&layers, 2, 1, BlendMode::Multiply, 0).expect("mixed");
        assert_eq!(out[0], Color32::from_rgb(0, 128, 0), "on the slide");
        assert_eq!(out[1], Color32::from_rgb(255, 255, 0), "beside it");
        // Blurred, there is nothing to show through beside the slide either.
        let layers = Layers {
            own: None,
            mask: Some(&[255; 8]),
            ..layers
        };
        let out = mix(&layers, 2, 1, BlendMode::Normal, 0).expect("mixed");
        assert_eq!(out[0], Color32::from_rgb(0, 128, 255));
        assert_eq!(out[1], Color32::TRANSPARENT);
    }

    fn item(id: &str, look: Option<Backdrop>) -> DrawItem {
        let json = serde_json::json!({
            "schema_version": 1, "id": "s", "title": "S",
            "slide_size": { "w": 1000, "h": 600 },
            "scenes": [{ "id": "sc", "title": "S", "slides": [{
                "id": "sl", "title": "One", "duration_ms": 5000, "objects": [
                    { "id": id, "kind": { "type": "text", "text": "Text" },
                      "frame": { "x": 100, "y": 100, "w": 400, "h": 200 } }
                ] }] }]
        });
        let course = coursecraft_course::Course::from_json(&json.to_string()).expect("course");
        let slide = course.slide("sl").expect("slide");
        let mut item = crate::compose_authoring(&course, slide, None)
            .into_iter()
            .find(|i| i.hit == Hit::Object(id.into()))
            .expect("item");
        item.backdrop = look;
        item
    }

    #[test]
    fn the_first_objects_mix_and_the_pieces_of_one_count_once() {
        let look = Some(Backdrop {
            blend: BlendMode::Multiply,
            blur: 0.0,
        });
        let mut hidden = item("b", look);
        hidden.opacity = 0.0;
        let items = [
            item("plain", None),
            item("a", look),
            item("a", look),
            item("a", look),
            hidden,
            item("c", look),
            item("d", look),
            item("e", look),
        ];
        let found: Vec<(usize, usize)> =
            mixing(&items).iter().map(|m| (m.index, m.piece)).collect();
        assert_eq!(
            found,
            [(1, 0), (2, 1), (3, 2), (4, 0), (5, 0), (6, 0)],
            "a hidden one keeps its place, and the fifth object is over the limit"
        );
    }

    #[test]
    fn a_pan_moves_whole_pixels_and_keeps_the_rest() {
        let (whole, rest) = split_place(10.5, 2.0);
        assert_eq!((whole, rest), (10.5, 0.0));
        let (whole, rest) = split_place(10.25, 1.0);
        assert_eq!((whole, rest), (10.0, 0.25));
        assert_eq!(split_place(810.250_06, 1.0).1, 0.25, "noise is dropped");
        assert_eq!(split_place(-0.25, 1.0), (-1.0, 0.75));
    }

    #[test]
    fn every_blend_mode_stays_between_black_and_white() {
        for mode in BlendMode::ALL {
            for under in 0..=20 {
                for over in 0..=20 {
                    let value = mode.mix(under as f32 / 20.0, over as f32 / 20.0);
                    assert!((-1e-5..=1.00001).contains(&value), "{mode:?} {value}");
                }
            }
        }
    }
}
