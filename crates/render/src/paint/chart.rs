//! Draws a chart from the geometry of [`crate::chart_layout`].

use coursecraft_course::ChartType;
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use super::apply_dim;
use crate::chart_layout::{layout_chart, slice_outline, turn_direction};
use crate::compose::ResolvedChart;

/// Paint one chart inside `screen_rect`.
pub(super) fn paint_chart(
    painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    resolved: &ResolvedChart,
    dimmed: bool,
    opacity: f32,
) {
    if !screen_rect.is_positive() || !screen_rect.is_finite() {
        return;
    }
    let chart = &resolved.chart;
    let style = &resolved.text;
    let font = |size: f32, bold: bool| {
        let weight = coursecraft_course::effective_weight(style.bold || bold, style.weight);
        crate::font::slide_font_styled(
            painter.ctx(),
            Some(&style.font),
            if bold { weight.max(700) } else { weight },
            style.italic,
            size.max(0.5),
        )
        .0
    };
    let ink = apply_dim(style.color, dimmed, opacity);
    let galley = |text: &str, size: f32, bold: bool| {
        crate::text_layout::layout_with_text_language(
            painter,
            text.to_owned(),
            font(size, bold),
            ink,
            f32::INFINITY,
        )
    };
    let measure = |text: &str, size: f32, bold: bool| galley(text, size, bold).size();
    let language = crate::text_layout::text_language(painter.ctx());
    let comma = coursecraft_course::language_uses_decimal_comma(language.as_deref());
    let layout = layout_chart(chart, screen_rect, scale, comma, &measure);

    let color = |index: usize| {
        let color = resolved.colors.get(index).copied().unwrap_or(style.color);
        apply_dim(color, dimmed, opacity)
    };
    let surface = apply_dim(resolved.surface, dimmed, opacity);
    let hairline = scale.max(1.0);

    // Grid lines first, then the data, then the line the bars stand on.
    let rule = |from: Pos2, to: Pos2, strength: f32| {
        painter.line_segment(
            [from, to],
            Stroke::new(hairline, ink.gamma_multiply(strength)),
        );
    };
    for line in layout.rules.iter().filter(|line| !line.baseline) {
        rule(line.from, line.to, 0.15);
    }
    for bar in &layout.bars {
        if bar.rect.is_positive() {
            let radius = (2.0 * scale).min(bar.rect.size().min_elem() * 0.25);
            painter.rect_filled(bar.rect, radius, color(bar.series));
        }
    }
    for line in layout.rules.iter().filter(|line| line.baseline) {
        rule(line.from, line.to, 0.6);
    }

    let marker = 4.0 * scale;
    for run in &layout.runs {
        if run.points.len() > 1 {
            painter.add(Shape::line(
                run.points.clone(),
                Stroke::new(2.5 * scale, color(run.series)),
            ));
        }
        // Points too close together would hide the line: mark every few.
        let apart = match run.points.as_slice() {
            [first, second, ..] => (second.x - first.x).abs(),
            _ => f32::INFINITY,
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let every = (marker * 4.0 / apart.max(0.01)).ceil().clamp(1.0, 100.0) as usize;
        for point in run.points.iter().step_by(every) {
            paint_marker(
                painter,
                run.series,
                *point,
                marker,
                color(run.series),
                surface,
            );
        }
    }

    if layout.radius > 0.0 {
        if let [only] = layout.slices.as_slice() {
            painter.circle_filled(layout.center, layout.radius, color(only.category));
        } else {
            for slice in &layout.slices {
                painter.add(Shape::convex_polygon(
                    slice_outline(slice, layout.center, layout.radius),
                    color(slice.category),
                    Stroke::NONE,
                ));
            }
            for slice in &layout.slices {
                painter.line_segment(
                    [
                        layout.center,
                        layout.center + turn_direction(slice.from) * layout.radius,
                    ],
                    Stroke::new((1.5 * scale).max(1.0), surface),
                );
            }
        }
    }

    for key in &layout.keys {
        if chart.chart == ChartType::Line {
            let middle = key.rect.center();
            painter.line_segment(
                [
                    pos2(key.rect.left(), middle.y),
                    pos2(key.rect.right(), middle.y),
                ],
                Stroke::new(2.5 * scale, color(key.entry)),
            );
            let size = marker.min(key.rect.height() * 0.4);
            paint_marker(painter, key.entry, middle, size, color(key.entry), surface);
        } else {
            painter.rect_filled(key.rect, 2.0 * scale, color(key.entry));
        }
    }
    for text in &layout.texts {
        painter.galley(
            text.rect.min,
            galley(&text.text, text.font_size, text.bold),
            ink,
        );
    }
}

/// The point of a line: a circle, square, diamond or triangle by turns, so that
/// lines differ by more than their colour.
fn paint_marker(
    painter: &Painter,
    series: usize,
    at: Pos2,
    radius: f32,
    fill: Color32,
    surface: Color32,
) {
    let edge = Stroke::new(radius * 0.3, surface);
    let points = match series % 4 {
        0 => {
            painter.circle(at, radius, fill, edge);
            return;
        }
        1 => {
            let side = radius * 0.9;
            vec![
                at + vec2(-side, -side),
                at + vec2(side, -side),
                at + vec2(side, side),
                at + vec2(-side, side),
            ]
        }
        2 => {
            let half = radius * 1.25;
            vec![
                at + vec2(0.0, -half),
                at + vec2(half, 0.0),
                at + vec2(0.0, half),
                at + vec2(-half, 0.0),
            ]
        }
        _ => {
            let half = radius * 1.2;
            vec![
                at + vec2(0.0, -half),
                at + vec2(half, half * 0.8),
                at + vec2(-half, half * 0.8),
            ]
        }
    };
    painter.add(Shape::convex_polygon(points, fill, edge));
}
