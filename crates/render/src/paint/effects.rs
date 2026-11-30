//! Shadows, glows, reflections, and effect overlays.

use coursecraft_course::{Align, ShapeKind, VAlign};
use egui::{Color32, Painter, Rect, pos2, vec2};

use crate::compose::{ResolvedOutline, ResolvedTextRun};

use super::shapes::{paint_outline, paint_shape};
use super::{apply_dim, transform_painted_shapes};

pub(super) fn active_max_effect_layers(ctx: &egui::Context) -> usize {
    crate::design::paint_quality(ctx).max_effect_layers.max(1)
}

/// The offset/expansion/alpha copies used to fake a blur.
///
/// A shadow's copies run from `radius / 2` inside the silhouette to `radius / 2`
/// outside it, and a glow's from the edge to `radius` outside. Each copy has the
/// same alpha, chosen so the copies stacked over the middle reach about 90 % of
/// the colour. Where fewer copies overlap the colour fades, so the edge is a soft
/// ramp rather than a hard copy of the shape.
pub(super) fn effect_copies(
    offset: (f32, f32),
    radius: f32,
    glow: bool,
    max_effect_layers: usize,
    opacity: f32,
) -> Vec<(f32, f32, f32, f32)> {
    // An object fading in draws as one picture in the player, so its own fill hides
    // the shadow under it. Drawn apart here, the shadow would show through the
    // half-faded fill and darken it: the effect fades in with the square of the
    // object's opacity, which keeps that show-through faint.
    let strength = {
        let o = if opacity.is_finite() {
            opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        o * o
    };
    if !radius.is_finite() || radius <= 0.1 {
        return if glow {
            Vec::new()
        } else {
            vec![(offset.0, offset.1, 0.0, strength)]
        };
    }
    let layers = max_effect_layers.max(1).saturating_add(1);
    // The stacked copies cover 90 % at full strength; each copy's alpha is chosen
    // so the stack's coverage scales with `strength`, not each copy's.
    let coverage = 0.9 * strength;
    let alpha = 1.0 - (1.0 - coverage).powf(1.0 / layers as f32);
    let (from, to) = if glow {
        (0.0, radius)
    } else {
        (-radius * 0.5, radius * 0.5)
    };
    (0..layers)
        .map(|i| {
            let frac = i as f32 / (layers - 1) as f32;
            (offset.0, offset.1, from + (to - from) * frac, alpha)
        })
        .collect()
}

/// Grow `rect` by `amount` on every side; a negative amount shrinks it, never
/// past a 1-point-wide rect around its centre.
pub(super) fn expand_clamped(rect: Rect, amount: f32) -> Rect {
    let floor = -((rect.width().min(rect.height()) - 1.0) * 0.5).max(0.0);
    rect.expand(amount.max(floor))
}

/// Paint a shape or rectangle silhouette behind an object for a shadow or glow.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_shape_effect(
    painter: &Painter,
    rect: Rect,
    kind: ShapeKind,
    adjust: &[f32],
    color: Color32,
    offset: (f32, f32),
    radius: f32,
    glow: bool,
    dimmed: bool,
    opacity: f32,
) {
    let base = apply_dim(color, dimmed, 1.0);
    let max_layers = active_max_effect_layers(painter.ctx());
    for (dx, dy, expansion, alpha) in effect_copies(offset, radius, glow, max_layers, opacity) {
        if alpha <= 0.0 {
            continue;
        }
        let layer_color = base.gamma_multiply(alpha.clamp(0.0, 1.0));
        let layer_rect = expand_clamped(rect.translate(vec2(dx, dy)), expansion);
        paint_shape(painter, layer_rect, kind, adjust, layer_color);
    }
}

/// Paint an outline-only shadow or glow behind a shape when its fill is off.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_shape_outline_effect(
    painter: &Painter,
    rect: Rect,
    kind: ShapeKind,
    adjust: &[f32],
    outline: &ResolvedOutline,
    scale: f32,
    color: Color32,
    offset: (f32, f32),
    radius: f32,
    glow: bool,
    dimmed: bool,
    opacity: f32,
) {
    if !scale.is_finite() || scale <= 0.0 || !outline.width.is_finite() || outline.width <= 0.0 {
        return;
    }
    let base = apply_dim(color, dimmed, 1.0);
    if base.a() == 0 {
        return;
    }
    let max_layers = active_max_effect_layers(painter.ctx());
    for (dx, dy, expansion, alpha) in effect_copies(offset, radius, glow, max_layers, opacity) {
        if alpha <= 0.0 {
            continue;
        }
        let layer_color = base.gamma_multiply(alpha.clamp(0.0, 1.0));
        if layer_color.a() == 0 {
            continue;
        }
        let layer_rect = rect.translate(vec2(dx, dy));
        let layer_width = (outline.width + (expansion * 2.0) / scale).max(0.5 / scale);
        if !layer_width.is_finite() {
            continue;
        }
        let layer_outline = ResolvedOutline {
            color: layer_color,
            width: layer_width,
            dash: outline.dash,
            dash_pattern: outline.dash_pattern.clone(),
            join: outline.join,
            miter_limit: outline.miter_limit,
        };
        paint_outline(painter, layer_rect, kind, adjust, &layer_outline, scale);
    }
}

/// Paint glyph silhouettes behind text for a shadow or glow.
///
/// The same layout, wrapping, bullets and alignment are drawn again in one flat
/// colour, then drawn at every blur copy. Text shadows therefore rotate and
/// mirror with the object exactly like its glyphs.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_text_effect(
    painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    runs: &[ResolvedTextRun],
    paragraphs: &[coursecraft_course::Paragraph],
    align: &Align,
    valign: &VAlign,
    autofit: coursecraft_course::Autofit,
    color: Color32,
    offset: (f32, f32),
    radius: f32,
    glow: bool,
    (wrap, insets, direction): (
        bool,
        Option<coursecraft_course::TextInsets>,
        coursecraft_course::TextDirection,
    ),
    dimmed: bool,
    opacity: f32,
) {
    if runs.is_empty() {
        return;
    }
    // The same box as the text itself: its insets, its wrap and its direction.
    let Some((text_rect, layout_rect, rot_deg)) =
        crate::text_layout::text_box_layout(screen_rect, scale, insets, direction)
    else {
        return;
    };
    let base = apply_dim(color, dimmed, 1.0);
    let flat: Vec<ResolvedTextRun> = runs
        .iter()
        .map(|run| ResolvedTextRun {
            color: if run.color.a() == 0 {
                Color32::TRANSPARENT
            } else {
                base
            },
            underline: false,
            link: None,
            highlight: None,
            shadow: false,
            ..run.clone()
        })
        .collect();
    let laid = crate::text_layout::layout_text_with_wrap(
        painter.ctx(),
        layout_rect,
        scale,
        &flat,
        paragraphs,
        *align,
        *valign,
        autofit,
        wrap,
    );
    let dir_marker = (rot_deg != 0.0).then(|| painter.add(egui::Shape::Noop));
    let max_layers = active_max_effect_layers(painter.ctx());
    for (dx, dy, _expansion, alpha) in effect_copies(offset, radius, glow, max_layers, opacity) {
        if alpha <= 0.0 {
            continue;
        }
        // The offset is on screen; the text is laid out before its quarter turn, so
        // turn the offset back into the layout's axes.
        let shift = crate::compose::rotate_point(pos2(dx, dy), pos2(0.0, 0.0), -rot_deg).to_vec2();
        let tint = base.gamma_multiply(alpha.clamp(0.0, 1.0));
        for paragraph in &laid.paragraphs {
            painter.galley(paragraph.pos + shift, paragraph.galley.clone(), tint);
            if let Some(marker) = &paragraph.marker {
                painter.galley(marker.pos + shift, marker.galley.clone(), tint);
            }
        }
    }
    if let Some(marker) = dir_marker {
        transform_painted_shapes(
            painter,
            marker,
            &crate::mesh_post::MeshPost::turn(text_rect.center(), rot_deg, false, false),
        );
    }
}
