//! Inner shadows: a shadow that falls inside an object's silhouette, from its edges.
//!
//! The silhouette is filled once more in the shadow's colour, and that mesh is faded out where
//! the silhouette, moved by the shadow's offset, covers it. The fade has the same shape as a drop
//! shadow's edge, turned inside out: full from half the blur outside the moved edge, gone at the
//! whole blur inside it. It is all triangles, so the editor, the web player and the offscreen
//! renderer draw the same pixels.

use coursecraft_course::ShapeKind;
use egui::{Painter, Pos2, Rect};

use crate::compose::ResolvedShadow;
use crate::shape_fill::{fill_contours, point_in_polygon};
use crate::shape_geometry::Pt;

use super::apply_dim;
use super::picture_fx::{PictureFx, distance_to_edges, fade_mesh, feather_mesh, outline_edges};
use super::shapes::screen_contours;

/// The narrowest fade in screen points, so a hard inner shadow has a clean edge.
const MIN_FADE: f32 = 1.5;

/// An object's shadows with what turns them into screen pixels.
pub(super) struct InnerShadows<'a> {
    shadow: Option<&'a ResolvedShadow>,
    scale: f32,
    dimmed: bool,
    opacity: f32,
}

impl<'a> InnerShadows<'a> {
    pub(super) fn new(
        shadow: Option<&'a ResolvedShadow>,
        scale: f32,
        dimmed: bool,
        opacity: f32,
    ) -> Self {
        Self {
            shadow,
            scale,
            dimmed,
            opacity,
        }
    }

    /// Whether there is an inner shadow to paint. Lite performance mode paints none.
    pub(super) fn any(&self, ctx: &egui::Context) -> bool {
        self.scale.is_finite()
            && self.scale > 0.0
            && self.shadow.is_some_and(|s| s.layers().any(|l| l.inner))
            && crate::design::paint_quality(ctx).layered_effects
    }
}

/// Paint the inner shadows of a shape-like object over its fill.
///
/// A soft edge fades them with the fill. A 3-D look moves the fill off the plain silhouette, so
/// an object with one has no inner shadow.
pub(super) fn paint_inner_shadows(
    painter: &Painter,
    rect: Rect,
    kind: ShapeKind,
    adjust: &[f32],
    shadows: &InnerShadows<'_>,
    fx: Option<&PictureFx>,
) {
    if !shadows.any(painter.ctx()) || fx.is_some_and(|fx| fx.three_d.is_some()) {
        return;
    }
    if let Some(contours) = screen_contours(rect, kind, adjust, painter.pixels_per_point()) {
        paint_in_contours(painter, &contours, shadows, fx.map_or(0.0, |fx| fx.soft));
    }
}

/// Paint the inner shadows of a silhouette given as screen-space contours.
pub(super) fn paint_in_contours(
    painter: &Painter,
    contours: &[Vec<Pt>],
    shadows: &InnerShadows<'_>,
    soft_edge: f32,
) {
    if !shadows.any(painter.ctx()) {
        return;
    }
    let (Some(shadow), Some(edges)) = (shadows.shadow, outline_edges(contours)) else {
        return;
    };
    let ppp = painter.pixels_per_point();
    for layer in shadow.layers().filter(|l| l.inner).rev() {
        let color = apply_dim(layer.color, shadows.dimmed, shadows.opacity);
        if color.a() == 0 {
            continue;
        }
        let blur = (layer.blur * shadows.scale).max(0.0);
        let (dx, dy) = (
            layer.offset_x * shadows.scale,
            layer.offset_y * shadows.scale,
        );
        if ![blur, dx, dy].iter().all(|v| v.is_finite()) {
            continue;
        }
        let width = (blur * 1.5).max(MIN_FADE);
        let plain = fill_contours(contours, color, ppp);
        let mut mesh = fade_mesh(&plain, width, |p| {
            // Where the moved silhouette covers `p`, the depth under its edge is positive.
            let moved = Pos2::new(p.x - dx, p.y - dy);
            let covered = contours
                .iter()
                .filter(|c| point_in_polygon((moved.x, moved.y), c))
                .count()
                % 2
                == 1;
            let edge = distance_to_edges(moved, &edges);
            let depth = if covered { edge } else { -edge };
            (width - (depth + width / 3.0)).max(0.0)
        });
        if soft_edge > 0.0 {
            mesh = feather_mesh(&mesh, contours, soft_edge);
        }
        if !mesh.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
    }
}
