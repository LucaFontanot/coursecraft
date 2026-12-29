//! Inner shadows: a shadow that falls inside an object's silhouette, from its edges.
//!
//! The silhouette is filled once more in the shadow's colour, and that mesh is faded out where
//! the silhouette, moved by the shadow's offset, covers it. The fade has the same shape as a drop
//! shadow's edge, turned inside out: full from half the blur outside the moved edge, gone at the
//! whole blur inside it. It is all triangles, so the editor, the web player and the offscreen
//! renderer draw the same pixels.

use coursecraft_course::ShapeKind;
use egui::{Painter, Rect, vec2};

use crate::compose::{ResolvedPath, ResolvedShadow};
use crate::shape_fill::fill_contours;
use crate::shape_geometry::Pt;

use super::apply_dim;
use super::picture_fx::{
    OutlineIndex, PictureFx, clip_mesh_to_rect, fade_mesh_with_budget, feather_mesh,
};
use super::shapes::{InnerShadowSpec, paint_inner_shadow_of_path, paint_inner_shadow_of_shape};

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

    /// The inner shadows that show, the lowest first.
    fn specs(&self, soft_edge: f32) -> Vec<InnerShadowSpec> {
        self.shadow
            .into_iter()
            .flat_map(|shadow| shadow.layers().rev())
            .filter(|layer| layer.inner)
            .map(|layer| InnerShadowSpec {
                color: apply_dim(layer.color, self.dimmed, self.opacity),
                offset: vec2(layer.offset_x, layer.offset_y) * self.scale,
                blur: (layer.blur * self.scale).max(0.0),
                soft_edge,
            })
            .filter(|spec| {
                spec.color.a() > 0
                    && [spec.offset.x, spec.offset.y, spec.blur]
                        .iter()
                        .all(|v| v.is_finite())
            })
            .collect()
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
    let ppp = painter.pixels_per_point();
    for spec in shadows.specs(fx.map_or(0.0, |fx| fx.soft)) {
        paint_inner_shadow_of_shape(painter, rect, kind, adjust, &spec, |contours, visible| {
            inner_shadow_mesh(contours, &spec, ppp, visible)
        });
    }
}

/// Paint the inner shadows of a filled path.
pub(super) fn paint_path_inner_shadows(
    painter: &Painter,
    rect: Rect,
    path: &ResolvedPath,
    shadows: &InnerShadows<'_>,
) {
    if !shadows.any(painter.ctx()) {
        return;
    }
    let ppp = painter.pixels_per_point();
    for spec in shadows.specs(0.0) {
        paint_inner_shadow_of_path(painter, rect, path, &spec, |contours, visible| {
            inner_shadow_mesh(contours, &spec, ppp, visible)
        });
    }
}

fn inner_shadow_mesh(
    contours: &[Vec<Pt>],
    spec: &InnerShadowSpec,
    ppp: f32,
    visible: Option<Rect>,
) -> egui::Mesh {
    let Some(index) = OutlineIndex::from_contours(contours) else {
        return egui::Mesh::default();
    };
    let width = (spec.blur * 1.5).max(MIN_FADE);
    let mut plain = fill_contours(contours, spec.color, ppp);
    if let Some(clip) = visible {
        plain = clip_mesh_to_rect(&plain, clip);
        if plain.is_empty() {
            return plain;
        }
    }
    let cap = width * 0.7 + 1.0;
    let mesh = fade_mesh_with_budget(&plain, width, index.edge_count(), |p| {
        // Where the moved silhouette covers `p`, the depth under its edge is positive.
        // Beyond `width * 2 / 3` inside the moved silhouette the shadow fades to 0, so
        // distance queries can prune any BVH branch farther than `cap`.
        let moved = p - spec.offset;
        let covered = index.contains(moved);
        let edge = if covered {
            index.distance_capped(moved, cap)
        } else {
            index.distance(moved)
        };
        let depth = if covered { edge } else { -edge };
        (width - (depth + width / 3.0)).max(0.0)
    });
    if spec.soft_edge > 0.0 {
        feather_mesh(&mesh, contours, spec.soft_edge)
    } else {
        mesh
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_inner_shadow_is_built_once_and_moves_with_the_object() {
        let shadow = ResolvedShadow {
            color: egui::Color32::BLACK,
            offset_x: 4.0,
            offset_y: 4.0,
            blur: 8.0,
            inner: true,
            more: Vec::new(),
        };
        let ctx = egui::Context::default();
        let paint_at = |x: f32, scale: f32| {
            let before = crate::media::test_counts::shape_mesh_miss_count();
            let rect = Rect::from_min_size(egui::pos2(x, 20.0), vec2(200.0, 100.0));
            ctx.run_ui(egui::RawInput::default(), |ui| {
                paint_inner_shadows(
                    ui.painter(),
                    rect,
                    ShapeKind::Ellipse,
                    &[],
                    &InnerShadows::new(Some(&shadow), scale, false, 1.0),
                    None,
                );
            })
            .drop_without_applying_deltas();
            crate::media::test_counts::shape_mesh_miss_count() - before
        };
        assert_eq!(paint_at(10.0, 1.0), 1);
        assert_eq!(paint_at(10.0, 1.0), 0);
        assert_eq!(paint_at(90.0, 1.0), 0, "only its place has changed");
        assert_eq!(paint_at(90.0, 2.0), 1, "a wider shadow is another mesh");
    }
}
