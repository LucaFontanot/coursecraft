//! A kept context that draws slide items into small images, for what is mixed on the
//! processor. Setting up the fonts and laying the text out anew for every image costs far more
//! than the drawing, so one context serves them all.

use std::collections::HashMap;

use egui::{Pos2, Rect, TextureId, vec2};

use super::{MIN_RENDER_WIDTH, StoredTexture, apply_texture_deltas, mark_still, rasterise_shapes};
use crate::compose::DrawItem;
use crate::layout::SlideTransform;
use crate::media::{MediaCache, MediaFetch, MediaSource};
use crate::paint::Highlight;

/// Longest side of an image, in pixels.
const MAX_SIDE: u32 = 2048;
/// Decoded pictures kept between images.
const PICTURE_BUDGET: u64 = 64 * 1024 * 1024;
/// Most passes for one image: a font found missing takes one more.
const MAX_PASSES: usize = 6;
/// Draws after which a picture none of them used is forgotten, so the files of earlier slides
/// do not stay in memory.
const FORGET_DRAWS: u64 = 64;

/// What to draw the items with.
pub(crate) struct ItemsView<'a> {
    pub(crate) t: &'a SlideTransform,
    /// The part to draw, in `t`'s screen points.
    pub(crate) bounds: Rect,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) highlight: &'a Highlight,
    pub(crate) media: Option<&'a dyn MediaSource>,
    pub(crate) theme: Option<&'a coursecraft_course::Theme>,
    pub(crate) slide_bg: Option<&'a coursecraft_course::Color>,
    pub(crate) offset: (f32, f32),
}

pub(crate) struct ItemRasterizer {
    ctx: egui::Context,
    textures: HashMap<TextureId, StoredTexture>,
    /// Textures the last pass let go of; its shapes may still use them.
    freed: Vec<TextureId>,
    media: MediaCache,
    /// What each picture was when it was decoded, and the last draw that used it.
    seen: HashMap<String, (MediaFetch, u64)>,
    draws: u64,
    /// The font revision of the context the images are for.
    fonts: Option<u64>,
}

impl ItemRasterizer {
    pub(crate) fn new() -> Self {
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(1.0);
        mark_still(&ctx);
        ctx.data_mut(|d| {
            d.insert_temp(
                egui::Id::unique("coursecraft-clear-color"),
                egui::Color32::TRANSPARENT,
            );
        });
        crate::font::install_line_breaker(&ctx);
        let mut media = MediaCache::new();
        media.set_svg_debounce(false);
        media.set_picture_budget(PICTURE_BUDGET);
        Self {
            ctx,
            textures: HashMap::new(),
            freed: Vec::new(),
            media,
            seen: HashMap::new(),
            draws: 0,
            fonts: None,
        }
    }

    /// Draw `items` into a transparent image of premultiplied RGBA bytes. `sources` holds what
    /// the media source has now for each picture in them.
    pub(crate) fn draw(
        &mut self,
        outer: &egui::Context,
        view: &ItemsView<'_>,
        items: &[DrawItem],
        sources: &[(String, MediaFetch)],
    ) -> Vec<u8> {
        self.follow_fonts(outer);
        self.follow_media(sources);
        let language = crate::text_layout::text_language(outer);
        crate::text_layout::set_text_language(&self.ctx, language.as_deref());

        let width = view.width.clamp(1, MAX_SIDE);
        let height = view.height.clamp(1, MAX_SIDE);
        let (buf_w, buf_h) = (width.max(MIN_RENDER_WIDTH), height.max(MIN_RENDER_WIDTH));
        let zoom = (width as f32 / view.bounds.width().max(1e-4))
            .min(height as f32 / view.bounds.height().max(1e-4));
        let slide = view.t.slide_rect();
        let t = SlideTransform::from_parts(
            view.t.scale() * zoom,
            Rect::from_min_size(
                ((slide.min - view.bounds.min) * zoom).to_pos2(),
                slide.size() * zoom,
            ),
            view.t.slide_size(),
        );
        let clip = Rect::from_min_size(Pos2::ZERO, vec2(width as f32, height as f32));
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(buf_w as f32, buf_h as f32),
            )),
            time: Some(0.0),
            predicted_dt: 1.0 / 60.0,
            max_texture_side: Some(8192),
            ..Default::default()
        };

        let mut shapes = Vec::new();
        for pass in 0..MAX_PASSES {
            for id in self.freed.drain(..) {
                self.textures.remove(&id);
            }
            self.media.begin_frame();
            let mut pending_fonts = false;
            let media = &mut self.media;
            let mut output = self.ctx.run_pass(input.clone(), |ctx| {
                let painter = ctx
                    .layer_painter(egui::LayerId::background())
                    .with_clip_rect(clip);
                crate::paint::paint_items_with_clip(
                    &painter,
                    &t,
                    items,
                    view.highlight.clone(),
                    view.media.map(|source| (&mut *media, source)),
                    view.theme,
                    view.slide_bg,
                    view.offset,
                    crate::paint::PaintClip::Painter,
                );
                pending_fonts = crate::font::fonts_pending_apply(ctx);
            });
            apply_texture_deltas(&self.ctx, &mut self.textures, &output.textures_delta);
            self.freed
                .extend(output.textures_delta.free.iter().copied());
            let settled = !pending_fonts && (pass > 0 || output.textures_delta.set.is_empty());
            shapes = std::mem::take(&mut output.shapes);
            output.textures_delta.clear();
            if settled {
                break;
            }
        }
        let image = rasterise_shapes(&self.ctx, shapes, &self.textures, buf_w, buf_h, 1.0);
        crop(image.pixels, buf_w, width, height)
    }

    /// Take over the fonts of `outer` when they have changed.
    fn follow_fonts(&mut self, outer: &egui::Context) {
        let revision = crate::font::font_epoch(outer);
        if self.fonts == Some(revision) {
            return;
        }
        self.fonts = Some(revision);
        match crate::font::active_font_defs(outer) {
            Some(defs) => {
                crate::font::set_fonts_and_track(&self.ctx, (*defs).clone(), "inter_regular");
            }
            None => crate::font::install_fonts(&self.ctx),
        }
    }

    /// Forget the pictures that have arrived, gone or changed since they were decoded.
    fn follow_media(&mut self, sources: &[(String, MediaFetch)]) {
        self.draws = self.draws.saturating_add(1);
        let draws = self.draws;
        let mut stale: Vec<String> = Vec::new();
        for (src, now) in sources {
            let then = self.seen.insert(src.clone(), (now.clone(), draws));
            if then.is_some_and(|(then, _)| then != *now) {
                stale.push(src.clone());
            }
        }
        self.seen.retain(|src, (_, used)| {
            let keep = used.saturating_add(FORGET_DRAWS) >= draws;
            if !keep {
                stale.push(src.clone());
            }
            keep
        });
        self.media.invalidate(&stale);
    }
}

/// The first `width` by `height` pixels of an image `stride` pixels wide.
fn crop(pixels: Vec<u8>, stride: u32, width: u32, height: u32) -> Vec<u8> {
    let row = width as usize * 4;
    let bytes = row * height as usize;
    if stride == width {
        let mut pixels = pixels;
        pixels.truncate(bytes);
        return pixels;
    }
    let mut out = Vec::with_capacity(bytes);
    for line in pixels
        .chunks_exact(stride as usize * 4)
        .take(height as usize)
    {
        out.extend(line.iter().take(row));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_no_draw_uses_is_forgotten() {
        let mut raster = ItemRasterizer::new();
        raster.follow_media(&[("old.png".into(), MediaFetch::Pending)]);
        let other = [("new.png".to_owned(), MediaFetch::Pending)];
        for _ in 0..FORGET_DRAWS {
            raster.follow_media(&other);
        }
        assert!(raster.seen.contains_key("old.png"));
        raster.follow_media(&other);
        assert!(!raster.seen.contains_key("old.png"));
        assert!(raster.seen.contains_key("new.png"));
    }

    #[test]
    fn a_crop_keeps_the_top_left_corner() {
        let pixels: Vec<u8> = (0..3 * 2 * 4).collect();
        assert_eq!(crop(pixels.clone(), 3, 1, 2), [0, 1, 2, 3, 12, 13, 14, 15]);
        assert_eq!(crop(pixels.clone(), 3, 3, 1), pixels[..12]);
    }
}
