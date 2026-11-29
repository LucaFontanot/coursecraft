//! Library icons (`ObjectKind::Icon`): SVG path data in a 24×24 box, fitted into
//! the item's frame and triangulated with the shape code, so the canvas, preview,
//! player, offscreen renders and wasm all draw the same mesh.
//!
//! Hostile input: path data is parsed by `kurbo` (an error draws nothing), the
//! flattened outline is capped by the Lottie flattener's point and contour caps,
//! and every number is checked before use.

use egui::{Color32, CornerRadius, Mesh, Painter, Rect, Stroke, StrokeKind, vec2};
use kurbo::{Affine, BezPath};

use crate::compose::{ResolvedIcon, ResolvedOutline};
use crate::lottie::{Contour, flatten_shape, flatten_tolerance, non_zero_contours};
use crate::path_geometry::Pt;
use crate::shape_fill::{fill_contours, stroke_path};

/// The box the path data is drawn in.
const VIEW_BOX: f64 = coursecraft_course::ICON_VIEW_BOX as f64;

/// Parse icon path data. `None` when it is empty, too long or malformed.
#[must_use]
pub fn parse_icon_path(path: &str) -> Option<BezPath> {
    if path.trim().is_empty() || path.len() > coursecraft_course::ICON_MAX_PATH {
        return None;
    }
    BezPath::from_svg(path).ok()
}

/// Where the glyph's 24×24 box goes inside `rect`: inset by the background's
/// padding, square and centred.
#[must_use]
pub fn glyph_rect(icon: &ResolvedIcon, rect: Rect) -> Rect {
    let short = rect.width().min(rect.height()).max(0.0);
    let pad = icon
        .background
        .as_ref()
        .map_or(0.0, |background| background.padding * short);
    let side = (short - 2.0 * pad).max(0.0);
    Rect::from_center_size(rect.center(), vec2(side, side))
}

/// The glyph's contours in screen space.
fn glyph_contours(icon: &ResolvedIcon, rect: Rect, pixels_per_point: f32) -> Vec<Contour> {
    let Some(path) = parse_icon_path(&icon.path) else {
        return Vec::new();
    };
    let target = glyph_rect(icon, rect);
    if !target.is_positive() || !target.min.x.is_finite() || !target.min.y.is_finite() {
        return Vec::new();
    }
    let scale = f64::from(target.width()) / VIEW_BOX;
    let affine = Affine::translate((f64::from(target.min.x), f64::from(target.min.y)))
        * Affine::scale(scale);
    if !affine.is_finite() {
        return Vec::new();
    }
    flatten_shape(&path, affine, flatten_tolerance(affine, pixels_per_point))
}

/// The background shape's outline polygon in screen space, for strokes and shadows.
fn background_rect(icon: &ResolvedIcon, rect: Rect) -> Option<(Rect, f32, bool)> {
    let background = icon.background.as_ref()?;
    let short = rect.width().min(rect.height());
    Some(match background.shape {
        coursecraft_course::IconBackgroundShape::Circle => (
            Rect::from_center_size(rect.center(), vec2(short, short)),
            short * 0.5,
            true,
        ),
        coursecraft_course::IconBackgroundShape::Square => (rect, 0.0, false),
        coursecraft_course::IconBackgroundShape::Rounded => (rect, short * 0.2, false),
    })
}

fn corner(radius: f32) -> CornerRadius {
    CornerRadius::same(radius.clamp(0.0, 255.0).round() as u8)
}

fn add_mesh(painter: &Painter, mesh: Mesh) {
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

fn stroke_contours(
    painter: &Painter,
    contours: &[Contour],
    outline: &ResolvedOutline,
    color: Color32,
    scale: f32,
    pixels_per_point: f32,
) {
    let width = outline.width * scale;
    if !width.is_finite() || width <= 0.0 || color.a() == 0 {
        return;
    }
    for contour in contours {
        if contour.points.len() < 2 {
            continue;
        }
        add_mesh(
            painter,
            stroke_path(
                &contour.points,
                contour.closed,
                color,
                width,
                outline.dash,
                pixels_per_point,
            ),
        );
    }
}

fn fill_glyph(painter: &Painter, icon: &ResolvedIcon, contours: &[Contour], color: Color32) {
    if color.a() == 0 || contours.is_empty() {
        return;
    }
    let polys: Vec<Vec<Pt>> = if icon.even_odd {
        contours.iter().map(|c| c.points.clone()).collect()
    } else {
        non_zero_contours(contours)
    };
    add_mesh(
        painter,
        fill_contours(&polys, color, painter.pixels_per_point()),
    );
}

/// Draw `icon` into `rect` (screen space). `tint` turns each stored colour into
/// the drawn one (dimming and opacity). Returns whether the glyph had any shape.
pub fn paint_icon(
    painter: &Painter,
    rect: Rect,
    scale: f32,
    icon: &ResolvedIcon,
    tint: impl Fn(Color32) -> Color32,
) -> bool {
    if !rect.is_positive() {
        return false;
    }
    let ppp = painter.pixels_per_point();
    if let (Some(background), Some((shape_rect, radius, circle))) =
        (icon.background.as_ref(), background_rect(icon, rect))
    {
        let fill = tint(background.fill);
        if circle {
            painter.circle_filled(shape_rect.center(), radius, fill);
        } else {
            painter.rect_filled(shape_rect, corner(radius), fill);
        }
        if let Some(outline) = &background.outline {
            let width = outline.width * scale;
            if width.is_finite() && width > 0.0 {
                let stroke = Stroke::new(width, tint(outline.color));
                if circle {
                    painter.circle_stroke(shape_rect.center(), radius - width * 0.5, stroke);
                } else {
                    painter.rect_stroke(shape_rect, corner(radius), stroke, StrokeKind::Inside);
                }
            }
        }
    }
    let contours = glyph_contours(icon, rect, ppp);
    fill_glyph(painter, icon, &contours, tint(icon.fill));
    if let Some(outline) = &icon.outline {
        stroke_contours(painter, &contours, outline, tint(outline.color), scale, ppp);
    }
    !contours.is_empty()
}

/// Draw the icon's silhouette in one colour, grown by `extra` screen pixels: the
/// shape a shadow or glow copy takes.
pub fn paint_icon_silhouette(
    painter: &Painter,
    rect: Rect,
    scale: f32,
    icon: &ResolvedIcon,
    color: Color32,
    extra: f32,
) {
    if !rect.is_positive() || color.a() == 0 {
        return;
    }
    let extra = if extra.is_finite() {
        extra.max(0.0)
    } else {
        0.0
    };
    if let Some((shape_rect, radius, circle)) = background_rect(icon, rect) {
        if circle {
            painter.circle_filled(shape_rect.center(), radius + extra, color);
        } else {
            painter.rect_filled(shape_rect.expand(extra), corner(radius + extra), color);
        }
        return;
    }
    let contours = glyph_contours(icon, rect, painter.pixels_per_point());
    fill_glyph(painter, icon, &contours, color);
    let outline_width = icon.outline.as_ref().map_or(0.0, |o| {
        if o.width.is_finite() {
            o.width * scale
        } else {
            0.0
        }
    });
    let width = outline_width + 2.0 * extra;
    if width > 0.0 {
        let grown = ResolvedOutline {
            color,
            width: width / scale.max(1e-3),
            dash: coursecraft_course::DashStyle::Solid,
            dash_pattern: None,
            join: coursecraft_course::LineJoin::Round,
            miter_limit: None,
        };
        stroke_contours(
            painter,
            &contours,
            &grown,
            color,
            scale,
            painter.pixels_per_point(),
        );
    }
}

/// The widest stroke the icon draws outside its frame, in slide pixels.
#[must_use]
pub fn outline_width(icon: &ResolvedIcon) -> f32 {
    let glyph = icon.outline.as_ref().map_or(0.0, |o| o.width);
    let background = icon
        .background
        .as_ref()
        .and_then(|b| b.outline.as_ref())
        .map_or(0.0, |o| o.width);
    let width = glyph.max(background);
    if width.is_finite() { width } else { 0.0 }
}

/// Screen point of a glyph-box coordinate, for tests.
#[cfg(test)]
pub(crate) fn glyph_point(icon: &ResolvedIcon, rect: Rect, x: f32, y: f32) -> egui::Pos2 {
    let target = glyph_rect(icon, rect);
    let s = target.width() / coursecraft_course::ICON_VIEW_BOX;
    egui::pos2(target.min.x + x * s, target.min.y + y * s)
}
