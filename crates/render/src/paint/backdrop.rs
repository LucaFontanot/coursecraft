//! Blend modes and backdrop blur.
//!
//! The painter only lays meshes over each other, so an object that mixes with what is beneath
//! it is worked out on the processor: the items beneath it and the object itself are drawn
//! into small images over the object's bounds, mixed there, and the result is painted as one
//! picture. The picture is kept while nothing in it changes.

use coursecraft_course::{Backdrop, BlendMode, Color, Rgba, Theme};
use egui::{Color32, Painter, Pos2, Rect, pos2, vec2};

use super::{
    FnvWriter, GroupTextureKey, Highlight, fnv1a_u64, group_run_bounds, group_run_fingerprint,
    items_drawn_bounds, run_has_volatile_media,
};
use crate::compose::{DrawItem, ObjectFx, Visual};
use crate::layout::SlideTransform;
use crate::media::MediaSource;

/// Most objects of one slide that mix with what is beneath them; further ones draw plain.
pub(super) const MAX_BACKDROPS_PER_SLIDE: usize = 4;

/// Longest side of the image the mix is worked out in.
const MAX_SIDE: f32 = 2048.0;

/// Widest half window of one blur pass, in image pixels.
const MAX_HALF_WINDOW: usize = 256;

/// Passes a picture may go unused before it is dropped. Several slides (the canvas, the
/// thumbnails) paint in one frame, and each paint call sweeps.
const KEEP_PASSES: u64 = 2;

const CACHE_ID: &str = "coursecraft-backdrop-cache";
const FLAG_ID: &str = "coursecraft-backdrop-active";

type BackdropCache = std::collections::HashMap<GroupTextureKey, (u64, egui::TextureHandle)>;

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
    pub(super) media: Option<&'a dyn MediaSource>,
    pub(super) theme: Option<&'a Theme>,
    pub(super) slide_bg: Option<&'a Color>,
    pub(super) slide_bg_rgba: Option<Rgba>,
    pub(super) text_color: Color32,
    pub(super) accent_color: Color32,
    pub(super) offset: (f32, f32),
}

/// Whether the item asks for something this module draws.
pub(super) fn wants_backdrop(item: &DrawItem) -> bool {
    item.backdrop.is_some_and(|b| !b.is_none()) && !item.dimmed && item.opacity > 0.0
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

/// The item as a solid white body without text, outline or effects: where the blurred
/// backdrop shows. `None` for an item without a body.
fn silhouette(item: &DrawItem) -> Option<DrawItem> {
    let mut body = item.clone();
    body.backdrop = None;
    body.shadow = None;
    body.glow = None;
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

/// Whether what the item shows moves by itself, outside the images drawn here.
fn plays_video(item: &DrawItem) -> bool {
    matches!(
        item.visual,
        Visual::Video {
            playing: true,
            new_window: false,
            ..
        }
    )
}

/// `bounds` grown to whole pixels, so the picture's pixels land on the screen's.
fn on_pixels(bounds: Rect, ppp: f32) -> Rect {
    Rect::from_min_max(
        pos2(
            (bounds.min.x * ppp).floor() / ppp,
            (bounds.min.y * ppp).floor() / ppp,
        ),
        pos2(
            (bounds.max.x * ppp).ceil() / ppp,
            (bounds.max.y * ppp).ceil() / ppp,
        ),
    )
}

/// The items under `bounds`, plain: an object sees the ones beneath it without their own
/// backdrops, so stacked ones cost one drawing each.
fn beneath(scene: &Scene<'_>, below: &[DrawItem], bounds: Rect) -> Vec<DrawItem> {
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
                || items_drawn_bounds(scene.t, std::slice::from_ref(*item), scene.offset)
                    .is_some_and(|drawn| drawn.intersects(bounds))
        })
        .cloned()
        .map(|mut item| {
            item.backdrop = None;
            item
        })
        .collect()
}

/// Paint `item`'s backdrop, or the whole item when it blends. `below` holds the items drawn
/// before it.
pub(super) fn paint_backdrop(scene: &Scene<'_>, below: &[DrawItem], item: &DrawItem) -> Painted {
    let Some(look) = item.backdrop else {
        return Painted::Nothing;
    };
    let ctx = scene.painter.ctx();
    if !wants_backdrop(item) || !crate::design::paint_quality(ctx).layered_effects {
        return Painted::Nothing;
    }
    let blend = look.blend != BlendMode::Normal && blends(&item.visual);
    let body = if look.blur > 0.0 {
        silhouette(item)
    } else {
        None
    };
    if !blend && body.is_none() {
        return Painted::Nothing;
    }
    paint_mixed(scene, below, item, look, blend, body.as_ref()).unwrap_or(Painted::Nothing)
}

fn paint_mixed(
    scene: &Scene<'_>,
    below: &[DrawItem],
    item: &DrawItem,
    look: Backdrop,
    blend: bool,
    body: Option<&DrawItem>,
) -> Option<Painted> {
    let ctx = scene.painter.ctx();
    let t = scene.t;
    let ppp = {
        let p = scene.painter.pixels_per_point();
        if p.is_finite() && p > 0.0 { p } else { 1.0 }
    };
    let bounds = on_pixels(
        group_run_bounds(
            t,
            t.slide_rect(),
            scene.painter.clip_rect(),
            t.scale(),
            std::slice::from_ref(item),
            scene.offset,
        )?,
        ppp,
    );
    let longest = (bounds.width() * ppp).max(bounds.height() * ppp);
    if !longest.is_finite() || longest < 1.0 {
        return None;
    }
    let image_ppp = ppp * (MAX_SIDE / longest).min(1.0);
    let side = |points: f32| (points * image_ppp).round().clamp(1.0, MAX_SIDE) as u32;
    let (width, height) = (side(bounds.width()), side(bounds.height()));

    let under = beneath(scene, below, bounds);
    // A playing video's frames are not in the images: draw plain rather than over a still.
    if under.iter().any(plays_video) {
        return None;
    }
    let mut plain = item.clone();
    plain.backdrop = None;

    let key = GroupTextureKey {
        id: format!("{:?}", item.hit),
        pixel_w: width,
        pixel_h: height,
        fingerprint: fingerprint(scene, &under, &plain, look, bounds),
    };
    let volatile = run_has_volatile_media(&under, scene.media)
        || run_has_volatile_media(std::slice::from_ref(&plain), scene.media);
    let pass = ctx.cumulative_pass_nr();
    let cache_id = egui::Id::unique(CACHE_ID);
    let cached = if volatile {
        None
    } else {
        ctx.data_mut(|d| {
            d.get_temp_mut_or_default::<BackdropCache>(cache_id)
                .get_mut(&key)
                .map(|(used, texture)| {
                    *used = pass;
                    texture.clone()
                })
        })
    };
    let texture = match cached {
        Some(texture) => texture,
        None => {
            let draw = |items: &[DrawItem], highlight: Highlight| {
                crate::offscreen::render_items_to_rgba(
                    ctx,
                    t,
                    bounds,
                    width,
                    height,
                    items,
                    highlight,
                    scene.media,
                    scene.theme,
                    scene.slide_bg,
                    scene.offset,
                )
                .map(|image| image.pixels)
            };
            let count = width as usize * height as usize;
            let behind = if under.is_empty() {
                vec![0; count * 4]
            } else {
                draw(&under, scene.highlight.clone())?
            };
            let own = if blend {
                Some(draw(std::slice::from_ref(&plain), scene.highlight.clone())?)
            } else {
                None
            };
            let mask = match body {
                Some(body) => Some(draw(std::slice::from_ref(body), Highlight::default())?),
                None => None,
            };
            let ground = scene.slide_bg_rgba.map_or([255; 3], |c| [c.r, c.g, c.b]);
            let half = half_window(look.blur * t.scale() * image_ppp);
            let pixels = mix(
                &Layers {
                    behind: &behind,
                    ground,
                    own: own.as_deref(),
                    mask: mask.as_deref(),
                },
                width as usize,
                height as usize,
                look.blend,
                half,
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
            ctx.data_mut(|d| {
                d.get_temp_mut_or_default::<BackdropCache>(cache_id)
                    .insert(key, (pass, texture.clone()));
                d.insert_temp(egui::Id::unique(FLAG_ID), true);
            });
            texture
        }
    };
    // The images are drawn at one zoom for both sides, the smaller one.
    let zoom = (width as f32 / bounds.width()).min(height as f32 / bounds.height());
    let uv = Rect::from_min_max(
        Pos2::ZERO,
        pos2(
            (bounds.width() * zoom / width as f32).clamp(0.0, 1.0),
            (bounds.height() * zoom / height as f32).clamp(0.0, 1.0),
        ),
    );
    scene
        .painter
        .image(texture.id(), bounds, uv, Color32::WHITE);
    Some(if blend {
        Painted::Object
    } else {
        Painted::Backdrop
    })
}

fn fingerprint(
    scene: &Scene<'_>,
    under: &[DrawItem],
    item: &DrawItem,
    look: Backdrop,
    bounds: Rect,
) -> u64 {
    use std::fmt::Write as _;

    let language = crate::text_layout::text_language(scene.painter.ctx());
    let hash = |run: &[DrawItem], language: Option<String>| {
        group_run_fingerprint(
            language,
            "backdrop",
            run,
            bounds,
            scene.highlight,
            scene.t.scale(),
            scene.offset,
            scene.slide_bg_rgba,
            scene.text_color,
            scene.accent_color,
        )
    };
    let mut h = hash(under, language);
    h = fnv1a_u64(h, &hash(std::slice::from_ref(item), None).to_le_bytes());
    let mut writer = FnvWriter(h);
    // The slide's own place matters too: the images are cut out of it.
    let _ = write!(writer, "{look:?}|{:?}", scene.t.slide_rect());
    for group in under.iter().filter_map(|item| item.group_anim.as_ref()) {
        let _ = write!(writer, "|{group:?}");
    }
    writer.0
}

/// Drop the pictures no paint call has used lately.
pub(super) fn evict_stale_backdrops(ctx: &egui::Context) {
    let flag = egui::Id::unique(FLAG_ID);
    if !ctx.data(|d| d.get_temp::<bool>(flag).unwrap_or(false)) {
        return;
    }
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| {
        let cache = d.get_temp_mut_or_default::<BackdropCache>(egui::Id::unique(CACHE_ID));
        cache.retain(|_, (used, _)| used.saturating_add(KEEP_PASSES) >= pass);
        let active = !cache.is_empty();
        d.insert_temp(flag, active);
    });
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
    let behind: Vec<[u8; 3]> = layers
        .behind
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[r, g, b, a]| {
            let under = |ground: u8| (u32::from(ground) * (255 - u32::from(a)) + 127) / 255;
            let [gr, gg, gb] = layers.ground;
            [(r, gr), (g, gg), (b, gb)]
                .map(|(over, ground)| (u32::from(over) + under(ground)).min(255) as u8)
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
            let mut rgb = [0.0_f32; 3];
            for (c, value) in rgb.iter_mut().enumerate() {
                let (sharp, soft) = (f32::from(back[c]) / 255.0, f32::from(soft[c]) / 255.0);
                *value = (1.0 - alpha) * mask * soft;
                if alpha > 0.0 {
                    let under = sharp + (soft - sharp) * mask;
                    *value += alpha * blend.mix(under, (own[c] / alpha).min(1.0));
                }
            }
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let a = byte(mask * (1.0 - alpha) + alpha);
            // Rounding must not leave a colour above its alpha.
            let [r, g, b] = rgb.map(|v| byte(v).min(a));
            Color32::from_rgba_premultiplied(r, g, b, a)
        })
        .collect();
    Some(out)
}

/// Three box passes each way, close to a Gaussian, with the edge pixels carried outwards.
fn blur(mut image: Vec<[u8; 3]>, width: usize, height: usize, half: usize) -> Vec<[u8; 3]> {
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
fn box_pass(image: &[[u8; 3]], width: usize, height: usize, half: usize) -> Vec<[u8; 3]> {
    let mut out = vec![[0_u8; 3]; image.len()];
    let window = 2 * half as u32 + 1;
    for (y, row) in image.chunks_exact(width).enumerate() {
        let last = width - 1;
        let mut sum = [0_u32; 3];
        let add = |sum: &mut [u32; 3], x: usize| {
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
        let flat = vec![[10, 200, 30]; 12 * 7];
        assert_eq!(blur(flat.clone(), 12, 7, 3), flat);
        // Black left half, white right half.
        let edge: Vec<[u8; 3]> = (0..40 * 5)
            .map(|i| if i % 40 < 20 { [0; 3] } else { [255; 3] })
            .collect();
        let soft = blur(edge, 40, 5, 2);
        assert_eq!(soft[0], [0; 3], "far from the edge");
        assert_eq!(soft[39], [255; 3]);
        assert!(soft[18][0] > 0 && soft[21][0] < 255, "{:?}", &soft[15..25]);
        assert!(
            soft[..40].windows(2).all(|w| w[0][0] <= w[1][0]),
            "it only rises"
        );
        // A window wider than the image, and a one-pixel image, are fine.
        assert_eq!(blur(vec![[7; 3]], 1, 1, MAX_HALF_WINDOW), [[7; 3]]);
    }

    #[test]
    fn a_multiplied_pixel_takes_the_colour_beneath_and_a_clear_one_stays_clear() {
        let layers = Layers {
            behind: &[0; 8],
            ground: [0, 128, 255],
            own: Some(&[255, 255, 0, 255, 0, 0, 0, 0]),
            mask: None,
        };
        let out = mix(&layers, 2, 1, BlendMode::Multiply, 0).expect("mixed");
        assert_eq!(out[0], Color32::from_rgb(0, 128, 0));
        assert_eq!(out[1], Color32::TRANSPARENT);
        assert!(mix(&layers, 3, 1, BlendMode::Multiply, 0).is_none());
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
