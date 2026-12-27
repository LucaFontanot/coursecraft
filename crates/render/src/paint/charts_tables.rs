//! Tables, charts, and placeholders/draw cards.

use coursecraft_course::DashStyle;
use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};

use crate::compose::{ResolvedOutline, ResolvedTextRun};

use super::apply_dim;
use super::shapes::paint_dashed_polyline;

pub(super) fn draw_image_placeholder(
    slide_painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    label: &str,
    dimmed: bool,
    opacity: f32,
) {
    let bg = apply_dim(Color32::from_rgb(0xE0, 0xE0, 0xE0), dimmed, opacity);
    slide_painter.rect_filled(screen_rect, CornerRadius::ZERO, bg);
    let stroke_w = (1.0 * scale).max(1.0);
    let border_color = apply_dim(Color32::from_rgb(0xB0, 0xB0, 0xB0), dimmed, opacity);
    slide_painter.rect_stroke(
        screen_rect,
        CornerRadius::ZERO,
        Stroke::new(stroke_w, border_color),
        StrokeKind::Inside,
    );
    let font_size = (16.0 * scale).max(1.0);
    let font_id = crate::font::slide_font(slide_painter.ctx(), false, false, font_size);
    let text_color = apply_dim(Color32::from_rgb(0x60, 0x60, 0x60), dimmed, opacity);
    let galley = crate::text_layout::layout_with_text_language(
        slide_painter,
        label.to_string(),
        font_id,
        text_color,
        screen_rect.width().max(0.0),
    );
    let text_pos = pos2(
        screen_rect.center().x - galley.size().x * 0.5,
        screen_rect.center().y - galley.size().y * 0.5,
    );
    slide_painter.galley(text_pos, galley, text_color);
}

/// A web object on a host that cannot show pages: a card with a globe, the
/// source label and a line saying where the page does run.
pub(super) fn draw_web_placeholder(
    slide_painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    label: &str,
    dimmed: bool,
    opacity: f32,
) {
    let palette = crate::design::palette(slide_painter.ctx());
    let bg = apply_dim(palette.panel, dimmed, opacity);
    let border = apply_dim(palette.border_strong, dimmed, opacity);
    let radius = CornerRadius::same((crate::design::RADIUS_MD * scale).clamp(0.0, 255.0) as u8);
    slide_painter.rect_filled(screen_rect, radius, bg);
    slide_painter.rect_stroke(
        screen_rect,
        radius,
        Stroke::new((1.0 * scale).max(1.0), border),
        StrokeKind::Inside,
    );

    let icon_color = apply_dim(palette.accent_text, dimmed, opacity);
    let icon_radius = (22.0 * scale).min(screen_rect.height() * 0.18).max(3.0);
    let icon_center = pos2(
        screen_rect.center().x,
        screen_rect.center().y - icon_radius - 12.0 * scale,
    );
    let stroke = Stroke::new((1.5 * scale).max(1.0), icon_color);
    slide_painter.circle_stroke(icon_center, icon_radius, stroke);
    slide_painter.line_segment(
        [
            pos2(icon_center.x - icon_radius, icon_center.y),
            pos2(icon_center.x + icon_radius, icon_center.y),
        ],
        stroke,
    );
    slide_painter.line_segment(
        [
            pos2(icon_center.x, icon_center.y - icon_radius),
            pos2(icon_center.x, icon_center.y + icon_radius),
        ],
        stroke,
    );
    let latitude = icon_radius * 0.45;
    slide_painter.line_segment(
        [
            pos2(icon_center.x - icon_radius * 0.95, icon_center.y - latitude),
            pos2(icon_center.x + icon_radius * 0.95, icon_center.y - latitude),
        ],
        stroke,
    );
    slide_painter.line_segment(
        [
            pos2(icon_center.x - icon_radius * 0.95, icon_center.y + latitude),
            pos2(icon_center.x + icon_radius * 0.95, icon_center.y + latitude),
        ],
        stroke,
    );

    let label_size = (15.0 * scale).max(1.0);
    let label_color = apply_dim(palette.text, dimmed, opacity);
    let label_font = crate::font::slide_font(slide_painter.ctx(), true, false, label_size);
    let label_galley = crate::text_layout::layout_with_text_language(
        slide_painter,
        label.to_owned(),
        label_font,
        label_color,
        screen_rect.width().max(0.0),
    );
    let label_pos = pos2(
        screen_rect.center().x - label_galley.size().x * 0.5,
        icon_center.y + icon_radius + 10.0 * scale,
    );
    slide_painter.galley(label_pos, label_galley.clone(), label_color);

    let note_size = (12.0 * scale).max(1.0);
    let note_color = apply_dim(palette.text_secondary, dimmed, opacity);
    let note_font = crate::font::slide_font(slide_painter.ctx(), false, false, note_size);
    let note_galley = crate::text_layout::layout_with_text_language(
        slide_painter,
        "Plays only in the published course".to_owned(),
        note_font,
        note_color,
        screen_rect.width().max(0.0),
    );
    let note_pos = pos2(
        screen_rect.center().x - note_galley.size().x * 0.5,
        label_pos.y + label_galley.size().y + 4.0 * scale,
    );
    slide_painter.galley(note_pos, note_galley, note_color);
}

/// A question-bank draw in the authoring view: a centred card naming how
/// many questions the slide draws from which bank.
pub(super) fn draw_draw_card(
    slide_painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    text: &str,
    dimmed: bool,
    opacity: f32,
) {
    let palette = crate::design::palette(slide_painter.ctx());
    let bg = apply_dim(palette.raised, dimmed, opacity);
    let border = apply_dim(palette.border_strong, dimmed, opacity);
    let radius = CornerRadius::same((crate::design::RADIUS_LG * scale).clamp(0.0, 255.0) as u8);
    slide_painter.rect_filled(screen_rect, radius, bg);
    slide_painter.rect_stroke(
        screen_rect,
        radius,
        Stroke::new((1.5 * scale).max(1.0), border),
        StrokeKind::Inside,
    );

    let text_size = (18.0 * scale).max(1.0);
    let text_color = apply_dim(palette.text, dimmed, opacity);
    let text_font = crate::font::slide_font(slide_painter.ctx(), true, false, text_size);
    let galley = crate::text_layout::layout_with_text_language(
        slide_painter,
        text.to_owned(),
        text_font,
        text_color,
        screen_rect.width().max(0.0),
    );
    let text_pos = pos2(
        screen_rect.center().x - galley.size().x * 0.5,
        screen_rect.center().y - galley.size().y * 0.5,
    );
    slide_painter.galley(text_pos, galley, text_color);
}

/// Which anchor cell owns each slot of a resolved table grid.
pub(crate) fn table_owner_grid(
    table: &crate::compose::ResolvedTable,
) -> Vec<Vec<Option<(usize, usize)>>> {
    let columns = table.columns.len();
    let mut owners = vec![vec![None; columns]; table.rows.len()];
    for row in 0..table.rows.len() {
        for column in 0..columns {
            if owners
                .get(row)
                .and_then(|line| line.get(column))
                .is_some_and(Option::is_some)
            {
                continue;
            }
            let (row_span, col_span) = table
                .rows
                .get(row)
                .and_then(|line| line.cells.get(column))
                .map_or((1, 1), |cell| {
                    (
                        usize::from(cell.row_span.max(1)),
                        usize::from(cell.col_span.max(1)),
                    )
                });
            for covered_row in row..table.rows.len().min(row.saturating_add(row_span)) {
                for covered_column in column..columns.min(column.saturating_add(col_span)) {
                    if let Some(slot) = owners
                        .get_mut(covered_row)
                        .and_then(|line| line.get_mut(covered_column))
                        && slot.is_none()
                    {
                        *slot = Some((row, column));
                    }
                }
            }
        }
    }
    owners
}

pub(crate) fn fraction_rect(
    frame: Rect,
    col_offsets: &[(f32, f32)],
    row_offsets: &[(f32, f32)],
    row: usize,
    column: usize,
    row_span: usize,
    col_span: usize,
) -> Option<Rect> {
    let (left, _) = *col_offsets.get(column)?;
    let (_, right) = *col_offsets.get(column.saturating_add(col_span).saturating_sub(1))?;
    let (top, _) = *row_offsets.get(row)?;
    let (_, bottom) = *row_offsets.get(row.saturating_add(row_span).saturating_sub(1))?;
    let rect = Rect::from_min_max(
        pos2(
            frame.left() + left * frame.width(),
            frame.top() + top * frame.height(),
        ),
        pos2(
            frame.left() + right * frame.width(),
            frame.top() + bottom * frame.height(),
        ),
    );
    rect.is_positive().then_some(rect)
}

/// Paint one table: fills, then clipped cell text, then grid lines.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_table(
    painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    table: &crate::compose::ResolvedTable,
    dimmed: bool,
    opacity: f32,
    theme_text_color: Color32,
    show_overflow: bool,
) {
    if !screen_rect.is_positive() || table.columns.is_empty() || table.rows.is_empty() {
        return;
    }
    let col_offsets = coursecraft_course::table_fraction_offsets(&table.columns);
    let heights: Vec<f32> = table.rows.iter().map(|row| row.height).collect();
    let row_offsets = coursecraft_course::table_fraction_offsets(&heights);
    let owners = table_owner_grid(table);
    // Cell edges draw last, over the table lines.
    let mut edges: Vec<(Rect, &[Option<ResolvedOutline>; 4])> = Vec::new();

    for (row_index, row) in table.rows.iter().enumerate() {
        for (column, cell) in row.cells.iter().enumerate() {
            let owner = owners
                .get(row_index)
                .and_then(|line| line.get(column))
                .copied()
                .flatten();
            if owner != Some((row_index, column)) {
                continue;
            }
            let Some(rect) = fraction_rect(
                screen_rect,
                &col_offsets,
                &row_offsets,
                row_index,
                column,
                usize::from(cell.row_span.max(1)),
                usize::from(cell.col_span.max(1)),
            ) else {
                continue;
            };
            if let Some(fill) = cell.fill {
                painter.rect_filled(rect, CornerRadius::ZERO, apply_dim(fill, dimmed, opacity));
            }
            if cell.edges.iter().any(Option::is_some) {
                edges.push((rect, &cell.edges));
            }
            let inner = cell_text_rect(rect, cell.margins, scale);
            if !inner.is_positive() {
                continue;
            }
            let dimmed_runs: Option<Vec<ResolvedTextRun>> = if dimmed || opacity < 1.0 {
                Some(
                    cell.text
                        .runs
                        .iter()
                        .map(|run| ResolvedTextRun {
                            color: apply_dim(run.color, dimmed, opacity),
                            highlight: run.highlight.map(|c| apply_dim(c, dimmed, opacity)),
                            underline_color: run
                                .underline_color
                                .map(|c| apply_dim(c, dimmed, opacity)),
                            ..run.clone()
                        })
                        .collect(),
                )
            } else {
                None
            };
            let effective_runs = dimmed_runs.as_deref().unwrap_or(&cell.text.runs);
            let laid = crate::text_layout::layout_text(
                painter.ctx(),
                inner,
                scale,
                effective_runs,
                &cell.text.paragraphs,
                cell.text.align,
                cell.text.valign,
                coursecraft_course::Autofit::None,
            );
            let cell_painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
            let fallback = apply_dim(theme_text_color, dimmed, opacity);
            for paragraph in &laid.paragraphs {
                crate::text_layout::paint_paragraph_backdrop(&cell_painter, paragraph);
                cell_painter.galley(paragraph.pos, paragraph.galley.clone(), fallback);
                crate::text_layout::paint_underlines(&cell_painter, paragraph, paragraph.pos);
                if let Some(marker) = &paragraph.marker {
                    crate::text_layout::paint_marker(&cell_painter, marker, fallback);
                }
            }
            if show_overflow
                && (laid.height > inner.height() + 0.5 || laid.width > inner.width() + 0.5)
            {
                let mark = (2.5 * scale).clamp(1.0, 8.0);
                let bottom = rect.right_bottom() - vec2(mark * 1.4, mark * 1.4);
                if bottom.x.is_finite() && bottom.y.is_finite() {
                    cell_painter.add(egui::Shape::convex_polygon(
                        vec![bottom, bottom + vec2(mark, 0.0), bottom + vec2(mark, -mark)],
                        fallback,
                        Stroke::NONE,
                    ));
                }
            }
        }
    }

    let line = |outline: &ResolvedOutline, color: Color32| {
        Stroke::new(
            (outline.width * scale).max(1.0),
            apply_dim(color, dimmed, opacity),
        )
    };
    // A border with a dash style or pattern draws as a dashed line, like a shape outline.
    let draw_line = |a: Pos2, b: Pos2, outline: &ResolvedOutline, stroke: Stroke| {
        if outline.dash == DashStyle::Solid && outline.dash_pattern.is_none() {
            painter.line_segment([a, b], stroke);
        } else {
            paint_dashed_polyline(painter, &[a, b], false, outline, stroke);
        }
    };
    if let Some(outer) = &table.outer {
        let stroke = line(outer, outer.color);
        if outer.dash == DashStyle::Solid && outer.dash_pattern.is_none() {
            painter.rect_stroke(screen_rect, CornerRadius::ZERO, stroke, StrokeKind::Inside);
        } else {
            let edge = screen_rect.shrink(stroke.width * 0.5);
            paint_dashed_polyline(
                painter,
                &[
                    edge.left_top(),
                    edge.right_top(),
                    edge.right_bottom(),
                    edge.left_bottom(),
                ],
                true,
                outer,
                stroke,
            );
        }
    }
    if let Some(inner) = &table.inner {
        let stroke = line(inner, inner.color);
        if !table.columns.is_empty() {
            for boundary in 1..table.columns.len() {
                let Some((_, x)) = col_offsets.get(boundary.saturating_sub(1)) else {
                    continue;
                };
                let x = screen_rect.left() + x * screen_rect.width();
                for (row_index, row) in table.rows.iter().enumerate() {
                    let left = owners
                        .get(row_index)
                        .and_then(|line| line.get(boundary.saturating_sub(1)))
                        .copied()
                        .flatten();
                    let right = owners
                        .get(row_index)
                        .and_then(|line| line.get(boundary))
                        .copied()
                        .flatten();
                    if left == right {
                        continue;
                    }
                    let Some((top, bottom)) = row_offsets.get(row_index) else {
                        continue;
                    };
                    let _ = row;
                    draw_line(
                        pos2(x, screen_rect.top() + top * screen_rect.height()),
                        pos2(x, screen_rect.top() + bottom * screen_rect.height()),
                        inner,
                        stroke,
                    );
                }
            }
        }
        for boundary in 1..table.rows.len() {
            let Some((_, y)) = row_offsets.get(boundary.saturating_sub(1)) else {
                continue;
            };
            let y = screen_rect.top() + y * screen_rect.height();
            for column in 0..table.columns.len() {
                let above = owners
                    .get(boundary.saturating_sub(1))
                    .and_then(|line| line.get(column))
                    .copied()
                    .flatten();
                let below = owners
                    .get(boundary)
                    .and_then(|line| line.get(column))
                    .copied()
                    .flatten();
                if above == below {
                    continue;
                }
                let Some((left, right)) = col_offsets.get(column) else {
                    continue;
                };
                draw_line(
                    pos2(screen_rect.left() + left * screen_rect.width(), y),
                    pos2(screen_rect.left() + right * screen_rect.width(), y),
                    inner,
                    stroke,
                );
            }
        }
    }
    paint_cell_edges(painter, &edges, scale, dimmed, opacity);
}

/// Draw each cell's own edges (top, right, bottom, left) over the table lines.
fn paint_cell_edges(
    painter: &Painter,
    edges: &[(Rect, &[Option<ResolvedOutline>; 4])],
    scale: f32,
    dimmed: bool,
    opacity: f32,
) {
    for (rect, sides) in edges {
        let corners = [
            (rect.left_top(), rect.right_top()),
            (rect.right_top(), rect.right_bottom()),
            (rect.right_bottom(), rect.left_bottom()),
            (rect.left_bottom(), rect.left_top()),
        ];
        for ((a, b), outline) in corners.into_iter().zip(sides.iter()) {
            let Some(outline) = outline else {
                continue;
            };
            let stroke = Stroke::new(
                (outline.width * scale).max(1.0),
                apply_dim(outline.color, dimmed, opacity),
            );
            if outline.dash == DashStyle::Solid && outline.dash_pattern.is_none() {
                painter.line_segment([a, b], stroke);
            } else {
                paint_dashed_polyline(painter, &[a, b], false, outline, stroke);
            }
        }
    }
}

/// The text area of a cell: its rectangle less the margins, which never
/// take more than half of either side.
pub(crate) fn cell_text_rect(rect: Rect, margins: [f32; 4], scale: f32) -> Rect {
    let [left, top, right, bottom] = margins.map(|m| m * scale);
    let half_w = rect.width() * 0.5;
    let half_h = rect.height() * 0.5;
    Rect::from_min_max(
        rect.min + vec2(left.min(half_w), top.min(half_h)),
        rect.max - vec2(right.min(half_w), bottom.min(half_h)),
    )
}

// ---------------------------------------------------------------------------
// Charts (M112 s6)
// ---------------------------------------------------------------------------

use coursecraft_course::{
    CHART_LEGEND_COLUMNS, CHART_LEGEND_SHARE, CHART_LEGEND_SIZES, CHART_MAX_CATEGORIES,
    CHART_MAX_SERIES, ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSliceLabels, Rgba,
    button_label_color, contrast_ratio, format_chart_share_in, format_chart_tick_in,
    format_chart_value_in, pie_slice_weights, relative_luminance,
};
use egui::epaint::{Mesh, Vertex};

use crate::compose::{ResolvedChart, ResolvedChartSeries};

const CHART_MAX_TICKS: usize = 12;
const CHART_MAX_PATTERN_STEPS: usize = 200;
const PIE_DOUGHNUT_INNER_RATIO: f32 = 0.55;
const PIE_MIN_LABEL_ANGLE_RAD: f32 = 18.0_f32.to_radians();
const TINY_CHART_WIDTH_PX: f32 = 180.0;
const TINY_CHART_HEIGHT_PX: f32 = 110.0;

fn sanitize_subnormal(v: f64) -> f64 {
    if v.is_subnormal() { 0.0 } else { v }
}

/// Value-axis bounds, step size, and tick positions computed entirely in `f64`.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisScale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub ticks: Vec<f64>,
}

impl AxisScale {
    /// Normalize `value` into `[0.0, 1.0]` over `[self.min, self.max]`, clamped to `[-0.05, 1.05]`.
    #[must_use]
    pub fn normalize(&self, value: f64) -> Option<f64> {
        if !value.is_finite() || !self.min.is_finite() || !self.max.is_finite() {
            return None;
        }
        let span = self.max - self.min;
        let t = if span.is_finite() && span > 0.0 {
            (value - self.min) / span
        } else {
            let half_span = self.max * 0.5 - self.min * 0.5;
            if !half_span.is_finite() || half_span <= 0.0 {
                return None;
            }
            (value * 0.5 - self.min * 0.5) / half_span
        };
        if !t.is_finite() {
            return None;
        }
        Some(t.clamp(-0.05, 1.05))
    }

    /// Normalize `value` unclamped for exact segment clipping before converting to screen coords.
    fn normalize_unclamped(&self, value: f64) -> Option<f64> {
        if !value.is_finite() || !self.min.is_finite() || !self.max.is_finite() {
            return None;
        }
        let span = self.max - self.min;
        let t = if span.is_finite() && span > 0.0 {
            (value - self.min) / span
        } else {
            let half_span = self.max * 0.5 - self.min * 0.5;
            if !half_span.is_finite() || half_span <= 0.0 {
                return None;
            }
            (value * 0.5 - self.min * 0.5) / half_span
        };
        t.is_finite().then_some(t)
    }

    /// Normalized position of the 0-baseline (clamped to `[0.0, 1.0]`).
    fn zero_t(&self) -> f64 {
        self.normalize(0.0).unwrap_or(0.0).clamp(0.0, 1.0)
    }

    /// True when the axis strictly crosses zero (`min < 0 < max`).
    fn crosses_zero(&self) -> bool {
        self.min < 0.0 && self.max > 0.0
    }
}

/// Choose a "nice" rounded positive step near `rough` (1, 2, 2.5, or 5 times a power of ten).
/// When `allow_25` is false (e.g. small integer axes), only 1, 2, and 5 are used.
fn nice_step(rough: f64, round: bool, allow_25: bool) -> f64 {
    if !rough.is_finite() || rough <= 0.0 {
        return 1.0;
    }
    let exp = rough.log10().floor();
    let pow10 = 10.0_f64.powf(exp);
    if !pow10.is_finite() || pow10 <= 0.0 {
        return rough;
    }
    let frac = rough / pow10;
    let nice_frac = if round {
        if allow_25 {
            if frac < 1.4 {
                1.0
            } else if frac < 2.25 {
                2.0
            } else if frac < 3.5 {
                2.5
            } else if frac < 7.0 {
                5.0
            } else {
                10.0
            }
        } else if frac < 1.5 {
            1.0
        } else if frac < 3.0 {
            2.0
        } else if frac < 7.0 {
            5.0
        } else {
            10.0
        }
    } else if frac <= 1.0 {
        1.0
    } else if frac <= 2.0 {
        2.0
    } else if allow_25 && frac <= 2.5 {
        2.5
    } else if frac <= 5.0 {
        5.0
    } else {
        10.0
    };
    let out = nice_frac * pow10;
    if out.is_finite() && out > 0.0 {
        out
    } else {
        rough
    }
}

fn clean_zero(v: f64, step: f64) -> f64 {
    if v == 0.0 || (step.is_finite() && step > 0.0 && v.abs() <= step * 1e-9) {
        0.0
    } else {
        v
    }
}

fn safe_span(lo: f64, hi: f64) -> f64 {
    let span = hi - lo;
    if span.is_finite() && span > 0.0 {
        span
    } else {
        let half = hi * 0.5 - lo * 0.5;
        if half.is_finite() && half > 0.0 {
            half
        } else {
            1.0
        }
    }
}

fn collect_axis_data_bounds(
    chart_kind: ChartKind,
    series: &[ResolvedChartSeries],
    category_count: usize,
) -> (f64, f64, bool) {
    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    let mut has_data = false;

    if matches!(chart_kind, ChartKind::ColumnStacked | ChartKind::BarStacked) {
        let len = series
            .iter()
            .take(CHART_MAX_SERIES)
            .map(|s| s.values.len().min(CHART_MAX_CATEGORIES))
            .max()
            .unwrap_or(0)
            .max(category_count.min(CHART_MAX_CATEGORIES));
        for cat in 0..len {
            let (neg_sum, pos_sum, any_finite) = stacked_category_sums(series, cat);
            if any_finite {
                has_data = true;
                data_min = data_min.min(sanitize_subnormal(neg_sum));
                data_max = data_max.max(sanitize_subnormal(pos_sum));
            }
        }
    } else {
        for v in series
            .iter()
            .take(CHART_MAX_SERIES)
            .flat_map(|s| s.values.iter().take(CHART_MAX_CATEGORIES).flatten())
        {
            if v.is_finite() {
                let v = sanitize_subnormal(*v);
                has_data = true;
                data_min = data_min.min(v);
                data_max = data_max.max(v);
            }
        }
    }
    (data_min, data_max, has_data)
}

fn stacked_category_sums(series: &[ResolvedChartSeries], cat: usize) -> (f64, f64, bool) {
    let mut pos_sum = 0.0_f64;
    let mut neg_sum = 0.0_f64;
    let mut any_finite = false;
    for s in series.iter().take(CHART_MAX_SERIES) {
        let Some(Some(v)) = s.values.get(cat) else {
            continue;
        };
        if !v.is_finite() {
            continue;
        }
        let v = sanitize_subnormal(*v);
        any_finite = true;
        let target = if v >= 0.0 { &mut pos_sum } else { &mut neg_sum };
        let next = *target + v;
        if next.is_finite() {
            *target = next;
        }
    }
    (neg_sum, pos_sum, any_finite)
}

fn raw_axis_bounds(
    chart_kind: ChartKind,
    number_format: ChartNumberFormat,
    data_min: f64,
    data_max: f64,
    has_data: bool,
) -> (f64, f64) {
    if !has_data || (data_min == 0.0 && data_max == 0.0) {
        let top = if number_format == ChartNumberFormat::Integer {
            10.0
        } else {
            1.0
        };
        return (0.0, top);
    }
    if data_min == data_max {
        return if data_max > 0.0 {
            let hi = data_max * 1.2;
            (0.0, if hi.is_finite() { hi } else { data_max })
        } else {
            let lo = data_min * 1.2;
            (if lo.is_finite() { lo } else { data_min }, 0.0)
        };
    }
    if chart_kind == ChartKind::Line {
        return line_raw_bounds(data_min, data_max);
    }
    if data_min > 0.0 {
        (0.0, data_max)
    } else if data_max < 0.0 {
        (data_min, 0.0)
    } else {
        (data_min, data_max)
    }
}

fn line_raw_bounds(data_min: f64, data_max: f64) -> (f64, f64) {
    if data_min >= 0.0 && data_min < data_max * 0.5 {
        return (0.0, data_max);
    }
    if data_max <= 0.0 && data_max > data_min * 0.5 {
        return (data_min, 0.0);
    }
    let pad = safe_span(data_min, data_max) * 0.05;
    let lo = if data_min >= 0.0 {
        (data_min - pad).max(0.0)
    } else {
        data_min - pad
    };
    let hi = if data_max <= 0.0 {
        (data_max + pad).min(0.0)
    } else {
        data_max + pad
    };
    (
        if lo.is_finite() { lo } else { data_min },
        if hi.is_finite() { hi } else { data_max },
    )
}

fn ensure_ordered_bounds(
    mut axis_min: f64,
    mut axis_max: f64,
    umin: Option<f64>,
    umax: Option<f64>,
) -> (f64, f64) {
    if axis_min < axis_max {
        return (axis_min, axis_max);
    }
    if let (None, Some(hi)) = (umin, umax) {
        let delta = (hi.abs() * 0.2).max(1.0);
        let next = hi - delta;
        if next.is_finite() && next < hi {
            axis_min = next;
            axis_max = hi;
        } else {
            let down = hi.next_down();
            if down.is_finite() && down < hi {
                axis_min = down;
                axis_max = hi;
            } else {
                // `hi` is at `-f64::MAX`: push `axis_max` up instead of collapsing.
                axis_min = hi;
                let up = hi + delta;
                axis_max = if up.is_finite() && up > hi {
                    up
                } else {
                    hi.next_up()
                };
            }
        }
    } else {
        let lo = axis_min;
        let delta = (lo.abs() * 0.2).max(1.0);
        let next = lo + delta;
        if next.is_finite() && next > lo {
            axis_min = lo;
            axis_max = next;
        } else {
            // `axis_min` is near `f64::MAX`: pull `axis_min` down so the span stays usable.
            axis_max = lo;
            let down = lo - delta;
            if down.is_finite() && down < lo {
                axis_min = down;
            } else {
                axis_min = lo.next_down();
            }
        }
    }
    (axis_min, axis_max)
}

fn build_axis_ticks(
    axis_min: f64,
    axis_max: f64,
    step: &mut f64,
    number_format: ChartNumberFormat,
    has_user_bounds: bool,
) -> Vec<f64> {
    let final_span = axis_max - axis_min;
    if !final_span.is_finite() || final_span <= 0.0 {
        return vec![axis_min, axis_max];
    }
    if number_format == ChartNumberFormat::Integer {
        return build_integer_ticks(axis_min, axis_max, final_span, step);
    }
    if !step.is_finite() || *step <= 0.0 {
        return vec![axis_min, axis_max];
    }
    if has_user_bounds {
        return build_user_bound_ticks(axis_min, axis_max, final_span, *step);
    }
    let mut out = Vec::with_capacity(7);
    let count_f = (final_span / *step).round();
    let count = if count_f.is_finite() && count_f >= 1.0 {
        (count_f as usize).min(CHART_MAX_TICKS - 1)
    } else {
        4
    };
    let actual_step = final_span / count as f64;
    *step = actual_step;
    for i in 0..=count {
        let v = if i == count {
            axis_max
        } else {
            axis_min + actual_step * i as f64
        };
        let cleaned = clean_zero(v, actual_step);
        if out
            .last()
            .is_none_or(|prev: &f64| (cleaned - *prev).abs() > actual_step.abs() * 1e-7)
        {
            out.push(cleaned);
        }
    }
    if out.len() < 2 {
        vec![axis_min, axis_max]
    } else {
        out
    }
}

fn build_integer_ticks(axis_min: f64, axis_max: f64, final_span: f64, step: &mut f64) -> Vec<f64> {
    if final_span < 1.0 {
        *step = 1.0;
        let lo = axis_min.ceil();
        let hi = axis_max.floor();
        if !lo.is_finite() || !hi.is_finite() || lo > hi {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut v = lo;
        while v <= hi && out.len() < CHART_MAX_TICKS {
            out.push(clean_zero(v, 1.0));
            v += 1.0;
        }
        return out;
    }
    let mut int_step = if step.is_finite() && *step >= 1.0 {
        step.ceil()
    } else {
        nice_step((final_span / 5.0).max(1.0), true, false)
            .ceil()
            .max(1.0)
    };
    for _ in 0..16 {
        let first_idx = (axis_min / int_step).ceil();
        let mut snapped = Vec::new();
        if first_idx.is_finite() {
            for k in 0..CHART_MAX_TICKS {
                let v = (first_idx + k as f64) * int_step;
                if !v.is_finite() || v > axis_max + 1e-9 {
                    break;
                }
                if v >= axis_min - 1e-9 {
                    let cleaned = clean_zero(v.round(), int_step);
                    if snapped
                        .last()
                        .is_none_or(|prev: &f64| (cleaned - *prev).abs() >= 0.5)
                    {
                        snapped.push(cleaned);
                    }
                }
            }
        }
        if snapped.len() <= 8 {
            *step = int_step;
            return snapped;
        }
        let next = nice_step(int_step * 1.1, false, false)
            .ceil()
            .max(int_step + 1.0);
        if !next.is_finite() || next <= int_step {
            *step = int_step;
            return snapped;
        }
        int_step = next;
    }
    *step = int_step;
    let lo = axis_min.ceil();
    let hi = axis_max.floor();
    if lo.is_finite() && hi.is_finite() && lo <= hi {
        if lo == hi {
            vec![clean_zero(lo, 1.0)]
        } else {
            vec![clean_zero(lo, 1.0), clean_zero(hi, 1.0)]
        }
    } else {
        Vec::new()
    }
}

fn build_user_bound_ticks(axis_min: f64, axis_max: f64, final_span: f64, step: f64) -> Vec<f64> {
    let first_idx = (axis_min / step).ceil();
    let mut snapped = Vec::new();
    if first_idx.is_finite() {
        for k in 0..CHART_MAX_TICKS {
            let v = (first_idx + k as f64) * step;
            if !v.is_finite() || v > axis_max + step * 1e-9 {
                break;
            }
            if v >= axis_min - step * 1e-9 {
                let cleaned = clean_zero(v.clamp(axis_min, axis_max), step);
                if snapped
                    .last()
                    .is_none_or(|prev: &f64| (cleaned - *prev).abs() > step * 1e-6)
                {
                    snapped.push(cleaned);
                }
            }
        }
    }
    if (2..=7).contains(&snapped.len()) {
        return snapped;
    }
    let count = 4usize;
    (0..=count)
        .map(|i| {
            let t = i as f64 / count as f64;
            clean_zero(axis_min + final_span * t, final_span / count as f64)
        })
        .collect()
}

/// Compute a clean value-axis scale and tick list in `f64` for cartesian charts.
///
/// Handles all-missing, all-zero, all-equal, negative, mixed, huge (`1e100`),
/// tiny (`1e-100`), stacked sums, and explicit `user_min` / `user_max` overrides
/// without `NaN`, `Inf`, or division by zero.
#[must_use]
pub fn compute_axis_scale(
    chart_kind: ChartKind,
    series: &[ResolvedChartSeries],
    category_count: usize,
    number_format: ChartNumberFormat,
    user_min: Option<f64>,
    user_max: Option<f64>,
) -> AxisScale {
    let (data_min, data_max, has_data) =
        collect_axis_data_bounds(chart_kind, series, category_count);
    let (raw_min, raw_max) =
        raw_axis_bounds(chart_kind, number_format, data_min, data_max, has_data);

    let umin = user_min.filter(|v| v.is_finite()).map(sanitize_subnormal);
    let umax = user_max.filter(|v| v.is_finite()).map(sanitize_subnormal);
    let has_user_bounds = umin.is_some() || umax.is_some();

    let span = safe_span(raw_min, raw_max);
    let rough = span / 5.0;
    let allow_25 = number_format != ChartNumberFormat::Integer || rough >= 10.0;
    let mut step = nice_step(rough, true, allow_25);
    if number_format == ChartNumberFormat::Integer && step < 1.0 && !has_user_bounds {
        step = 1.0;
    }

    let raw_axis_min = umin.unwrap_or_else(|| {
        let floored = (raw_min / step).floor() * step;
        if floored.is_finite() {
            clean_zero(floored, step)
        } else {
            raw_min
        }
    });
    let raw_axis_max = umax.unwrap_or_else(|| {
        let ceiled = (raw_max / step).ceil() * step;
        if ceiled.is_finite() {
            clean_zero(ceiled, step)
        } else {
            raw_max
        }
    });
    let (axis_min, axis_max) = ensure_ordered_bounds(raw_axis_min, raw_axis_max, umin, umax);

    if has_user_bounds {
        let user_span = safe_span(axis_min, axis_max);
        let user_rough = user_span / 5.0;
        let user_allow_25 = number_format != ChartNumberFormat::Integer || user_rough >= 10.0;
        step = nice_step(user_rough, true, user_allow_25);
        if number_format == ChartNumberFormat::Integer && user_span >= 1.0 && step < 1.0 {
            step = 1.0;
        }
    }

    let ticks = build_axis_ticks(
        axis_min,
        axis_max,
        &mut step,
        number_format,
        has_user_bounds,
    );
    AxisScale {
        min: axis_min,
        max: axis_max,
        step,
        ticks,
    }
}

fn color32_to_rgba(c: Color32) -> Rgba {
    Rgba {
        r: c.r(),
        g: c.g(),
        b: c.b(),
        a: c.a(),
    }
}

fn rgba_to_color32(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

fn best_contrast_ink(fill: Color32, backdrop: Color32) -> Color32 {
    rgba_to_color32(button_label_color(
        color32_to_rgba(fill),
        Some(color32_to_rgba(backdrop)),
    ))
}

fn with_alpha(c: Color32, alpha: f32) -> Color32 {
    let a = (f32::from(c.a()) * alpha.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

fn effective_backdrop(chart: &ResolvedChart, slide_bg: Option<Color32>) -> (Color32, bool) {
    if let Some(bg) = chart.background.filter(|c| c.a() >= 180) {
        let dark = relative_luminance(color32_to_rgba(bg)) < 0.35;
        return (bg, dark);
    }
    if let Some(bg) = slide_bg.filter(|c| c.a() >= 180) {
        let dark = relative_luminance(color32_to_rgba(bg)) < 0.35;
        return (bg, dark);
    }
    let dark = relative_luminance(color32_to_rgba(chart.text_color)) > 0.5;
    let fallback = if dark {
        Color32::from_rgb(0x18, 0x1A, 0x20)
    } else {
        Color32::WHITE
    };
    (fallback, dark)
}

fn pie_slice_color(chart: &ResolvedChart, index: usize) -> Color32 {
    if let Some(first) = chart.series.first()
        && let Some(c) = first.point_colors.get(index)
    {
        return *c;
    }
    if index == 0
        && let Some(first) = chart.series.first()
        && first.point_colors.is_empty()
    {
        return first.color;
    }
    chart
        .slice_palette
        .get(index % chart.slice_palette.len().max(1))
        .copied()
        .unwrap_or(Color32::from_rgb(0x2F, 0x6F, 0xEB))
}

fn fmt_val(chart: &ResolvedChart, v: f64) -> String {
    format_chart_value_in(
        v,
        chart.number_format,
        chart.prefix.as_deref(),
        chart.suffix.as_deref(),
        chart.number_marks,
    )
}

fn fmt_tick(chart: &ResolvedChart, axis: &AxisScale, v: f64) -> String {
    let max_abs = axis
        .ticks
        .iter()
        .copied()
        .filter(|t| t.is_finite())
        .map(f64::abs)
        .fold(0.0_f64, f64::max)
        .max(axis.min.abs())
        .max(axis.max.abs());
    format_chart_tick_in(
        v,
        axis.step,
        max_abs,
        chart.number_format,
        chart.prefix.as_deref(),
        chart.suffix.as_deref(),
        chart.number_marks,
    )
}

fn blend_rgba_over(fg: Rgba, bg: Rgba) -> Rgba {
    let a = f64::from(fg.a) / 255.0;
    let inv = 1.0 - a;
    Rgba {
        r: (f64::from(fg.r) * a + f64::from(bg.r) * inv)
            .round()
            .clamp(0.0, 255.0) as u8,
        g: (f64::from(fg.g) * a + f64::from(bg.g) * inv)
            .round()
            .clamp(0.0, 255.0) as u8,
        b: (f64::from(fg.b) * a + f64::from(bg.b) * inv)
            .round()
            .clamp(0.0, 255.0) as u8,
        a: 255,
    }
}

/// Use 78% opacity for secondary chart text unless doing so drops contrast below
/// 4.5:1 when the author's full-opacity colour meets 4.5:1.
fn muted_chart_text(raw_fg: Color32, raw_bg: Color32) -> Color32 {
    let fg = color32_to_rgba(raw_fg);
    let bg = color32_to_rgba(raw_bg);
    let muted = with_alpha(raw_fg, 0.78);
    let fg_eff = blend_rgba_over(fg, bg);
    let muted_eff = blend_rgba_over(color32_to_rgba(muted), bg);
    if contrast_ratio(fg_eff, bg) >= 4.5 && contrast_ratio(muted_eff, bg) < 4.5 {
        raw_fg
    } else {
        muted
    }
}

/// Clip a normalized line segment `((x0, y0), (x1, y1))` against `y in [0.0, 1.0]`
/// in `f64` before converting to screen coordinates, preventing `f32` overflow/NaN.
fn clip_segment_y_f64(a: (f64, f64), b: (f64, f64)) -> Option<((f64, f64), (f64, f64))> {
    let (mut x0, mut y0) = a;
    let (mut x1, mut y1) = b;
    if !x0.is_finite() || !y0.is_finite() || !x1.is_finite() || !y1.is_finite() {
        return None;
    }
    if (y0 < 0.0 && y1 < 0.0) || (y0 > 1.0 && y1 > 1.0) {
        return None;
    }
    let dy = y1 - y0;
    if dy.abs() > 0.0 {
        if y0 < 0.0 {
            let t = (0.0 - y0) / dy;
            x0 += (x1 - x0) * t;
            y0 = 0.0;
        } else if y0 > 1.0 {
            let t = (1.0 - y0) / dy;
            x0 += (x1 - x0) * t;
            y0 = 1.0;
        }
        if y1 < 0.0 {
            let t = (0.0 - y0) / (y1 - y0);
            x1 = x0 + (x1 - x0) * t;
            y1 = 0.0;
        } else if y1 > 1.0 {
            let t = (1.0 - y0) / (y1 - y0);
            x1 = x0 + (x1 - x0) * t;
            y1 = 1.0;
        }
    }
    if !(x0.is_finite() && y0.is_finite() && x1.is_finite() && y1.is_finite()) {
        return None;
    }
    Some(((x0, y0), (x1, y1)))
}

fn chart_font_id(painter: &Painter, chart: &ResolvedChart, bold: bool, size: f32) -> egui::FontId {
    crate::font::slide_font_named(
        painter.ctx(),
        chart.font.as_deref(),
        bold || chart.bold,
        chart.italic,
        size.max(1.0),
    )
}

fn is_rtl_char(c: char) -> bool {
    matches!(
        c,
        '\u{0590}'..='\u{08FF}'
            | '\u{200F}'
            | '\u{FB1D}'..='\u{FDFF}'
            | '\u{FE70}'..='\u{FEFF}'
    )
}

fn has_rtl_text(s: &str) -> bool {
    s.chars().any(is_rtl_char)
}

/// Prepare a formatted chart number for shaping inside an RTL chart.
///
/// - When the text contains no RTL characters (`"-7"`, `"-$7"`, `"-7%"`,
///   `"-123.46M"`), keep it verbatim and shape LTR so the minus sign stays in
///   front without adding invisible isolate characters.
/// - When `prefix` or `suffix` contains RTL text, wrap the sign and numeric
///   core (plus any non-RTL affix attached to it) in LRI..PDI (`\u{2066}...\u{2069}`)
///   and shape RTL so the surrounding text stays right-to-left.
fn prepare_chart_number_text(
    text: &str,
    prefix: Option<&str>,
    suffix: Option<&str>,
    chart_rtl: bool,
) -> (String, bool) {
    if !chart_rtl || !has_rtl_text(text) {
        return (text.to_owned(), false);
    }
    let pfx = prefix.filter(|s| !s.is_empty()).unwrap_or("");
    let sfx = suffix.filter(|s| !s.is_empty()).unwrap_or("");
    let (neg, rest) = match text.strip_prefix('-') {
        Some(r) => ("-", r),
        None => ("", text),
    };
    let (prefix_out, core_after_pfx) = if !pfx.is_empty() && has_rtl_text(pfx) {
        if let Some(after) = rest.strip_prefix(pfx) {
            (pfx, after)
        } else {
            ("", rest)
        }
    } else {
        ("", rest)
    };
    let (core, suffix_out) = if !sfx.is_empty() && has_rtl_text(sfx) {
        if let Some(before) = core_after_pfx.strip_suffix(sfx) {
            (before, sfx)
        } else {
            (core_after_pfx, "")
        }
    } else {
        (core_after_pfx, "")
    };
    (
        format!("{prefix_out}\u{2066}{neg}{core}\u{2069}{suffix_out}"),
        true,
    )
}

fn shape_number_text(
    painter: &Painter,
    text: &str,
    prefix: Option<&str>,
    suffix: Option<&str>,
    font_id: egui::FontId,
    color: Color32,
    chart_rtl: bool,
) -> std::sync::Arc<egui::Galley> {
    let (prepared, use_rtl) = prepare_chart_number_text(text, prefix, suffix, chart_rtl);
    if use_rtl {
        shape_text(painter, &prepared, font_id, color, f32::INFINITY, true)
    } else if chart_rtl {
        crate::text_layout::layout_with_text_language_ltr(
            painter,
            prepared,
            font_id,
            color,
            f32::INFINITY,
        )
    } else {
        shape_text(painter, &prepared, font_id, color, f32::INFINITY, false)
    }
}

fn fit_single_number_line(
    painter: &Painter,
    text: &str,
    chart: &ResolvedChart,
    font_id: &egui::FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let prefix = chart.prefix.as_deref();
    let suffix = chart.suffix.as_deref();
    let chart_rtl = chart.rtl;
    let full = shape_number_text(
        painter,
        text,
        prefix,
        suffix,
        font_id.clone(),
        color,
        chart_rtl,
    );
    if full.size().x <= max_width || max_width <= 4.0 {
        return full;
    }
    let (prepared, use_rtl) = prepare_chart_number_text(text, prefix, suffix, chart_rtl);
    if use_rtl {
        let chars: Vec<char> = prepared.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        let mut best = shape_text(
            painter,
            "\u{2026}",
            font_id.clone(),
            color,
            f32::INFINITY,
            true,
        );
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let mut candidate: String = chars.iter().take(mid).collect();
            let open_iso = candidate
                .chars()
                .filter(|&c| c == '\u{2066}')
                .count()
                .saturating_sub(candidate.chars().filter(|&c| c == '\u{2069}').count());
            for _ in 0..open_iso {
                candidate.push('\u{2069}');
            }
            candidate.push('\u{2026}');
            let cg = shape_text(
                painter,
                &candidate,
                font_id.clone(),
                color,
                f32::INFINITY,
                true,
            );
            if cg.size().x <= max_width {
                best = cg;
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        best
    } else if chart_rtl {
        let chars: Vec<char> = prepared.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        let mut best = crate::text_layout::layout_with_text_language_ltr(
            painter,
            "\u{2026}".to_owned(),
            font_id.clone(),
            color,
            f32::INFINITY,
        );
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let mut candidate: String = chars.iter().take(mid).collect();
            candidate.push('\u{2026}');
            let cg = crate::text_layout::layout_with_text_language_ltr(
                painter,
                candidate,
                font_id.clone(),
                color,
                f32::INFINITY,
            );
            if cg.size().x <= max_width {
                best = cg;
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        best
    } else {
        fit_single_line(painter, text, font_id, color, max_width, false)
    }
}

fn shape_text(
    painter: &Painter,
    text: &str,
    font_id: egui::FontId,
    color: Color32,
    wrap_width: f32,
    rtl: bool,
) -> std::sync::Arc<egui::Galley> {
    if rtl {
        crate::text_layout::layout_with_text_language_rtl(
            painter,
            text.to_owned(),
            font_id,
            color,
            wrap_width.max(0.0),
            true,
        )
    } else {
        crate::text_layout::layout_with_text_language(
            painter,
            text.to_owned(),
            font_id,
            color,
            wrap_width.max(0.0),
        )
    }
}

/// Truncate `text` with `"…"` so it fits cleanly inside `max_width` on a single line.
fn fit_single_line(
    painter: &Painter,
    text: &str,
    font_id: &egui::FontId,
    color: Color32,
    max_width: f32,
    rtl: bool,
) -> std::sync::Arc<egui::Galley> {
    let g = shape_text(painter, text, font_id.clone(), color, f32::INFINITY, rtl);
    if g.size().x <= max_width || max_width <= 4.0 {
        return g;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = shape_text(
        painter,
        "\u{2026}",
        font_id.clone(),
        color,
        f32::INFINITY,
        rtl,
    );
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut candidate: String = chars.iter().take(mid).collect();
        candidate.push('\u{2026}');
        let cg = shape_text(
            painter,
            &candidate,
            font_id.clone(),
            color,
            f32::INFINITY,
            rtl,
        );
        if cg.size().x <= max_width {
            best = cg;
            lo = mid;
        } else {
            hi = mid.saturating_sub(1);
        }
    }
    best
}

/// Wrap `text` to `max_width`, capping at `max_lines` and ellipsizing the last line if needed.
fn fit_wrapped_lines(
    painter: &Painter,
    text: &str,
    font_id: &egui::FontId,
    color: Color32,
    max_width: f32,
    max_lines: usize,
    rtl: bool,
) -> std::sync::Arc<egui::Galley> {
    let g = shape_text(
        painter,
        text,
        font_id.clone(),
        color,
        max_width.max(1.0),
        rtl,
    );
    if g.rows.len() <= max_lines {
        return g;
    }
    // Truncate until it fits in `max_lines` with an ellipsis.
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = shape_text(
        painter,
        "\u{2026}",
        font_id.clone(),
        color,
        max_width.max(1.0),
        rtl,
    );
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let mut candidate: String = chars.iter().take(mid).collect();
        let trimmed = candidate.trim_end();
        candidate = format!("{trimmed}\u{2026}");
        let cg = shape_text(
            painter,
            &candidate,
            font_id.clone(),
            color,
            max_width.max(1.0),
            rtl,
        );
        if cg.rows.len() <= max_lines {
            best = cg;
            lo = mid;
        } else {
            hi = mid.saturating_sub(1);
        }
    }
    best
}

/// Compute a clean label stride so drawn labels never collide.
fn label_stride(count: usize, slot_size: f32, min_label_step: f32) -> usize {
    if count <= 1 || !slot_size.is_finite() || slot_size <= 0.0 || !min_label_step.is_finite() {
        return 1;
    }
    if slot_size >= min_label_step {
        return 1;
    }
    ((min_label_step / slot_size).ceil() as usize).max(1)
}

/// Track placed value-label rectangles so labels never overlap each other.
struct LabelGuard {
    placed: Vec<Rect>,
    pad: f32,
}

impl LabelGuard {
    fn new(pad: f32) -> Self {
        Self {
            placed: Vec::new(),
            pad,
        }
    }

    fn try_place(&mut self, rect: Rect) -> bool {
        let padded = rect.expand(self.pad);
        if self.placed.iter().any(|r| r.intersects(padded)) {
            return false;
        }
        self.placed.push(padded);
        true
    }
}

/// Paint a subtle vector pattern overlay inside `rect` for series `index` (when `patterns` is on).
/// Series 0 stays solid for the cleanest look; series 1..6 cycle diagonal `/`, dots,
/// horizontal `-`, crosshatch `X`, vertical `|`, and reverse diagonal `\`.
#[allow(clippy::too_many_arguments)]
fn paint_series_pattern(
    painter: &Painter,
    rect: Rect,
    series_index: usize,
    raw_fill: Color32,
    raw_bg: Color32,
    scale: f32,
    dimmed: bool,
    opacity: f32,
) {
    let kind = series_index % 6;
    if kind == 0 || !rect.is_positive() || rect.width() < 3.0 || rect.height() < 3.0 {
        return;
    }
    let ink = apply_dim(
        with_alpha(best_contrast_ink(raw_fill, raw_bg), 0.30),
        dimmed,
        opacity,
    );
    let sw = (1.1 * scale).clamp(0.75 * scale.min(1.0), 2.0 * scale.max(1.0));
    let stroke = Stroke::new(sw, ink);
    let spacing = if rect.width() <= 16.0 || rect.height() <= 16.0 {
        (5.5 * scale).clamp(4.2 * scale.min(1.0), 8.0 * scale.max(1.0))
    } else {
        (6.0 * scale).clamp(4.0 * scale.min(1.0), 12.0 * scale.max(1.0))
    };

    let clip_diag = |x0: f32, y0: f32, x1: f32, y1: f32| {
        if let Some((a, b)) = clip_segment(pos2(x0, y0), pos2(x1, y1), rect) {
            painter.line_segment([a, b], stroke);
        }
    };

    match kind {
        1 => {
            // Diagonal /
            let h = rect.height();
            let mut x = rect.left() - h;
            let mut steps = 0usize;
            while x < rect.right() + h && steps < CHART_MAX_PATTERN_STEPS {
                clip_diag(x, rect.bottom(), x + h, rect.top());
                x += spacing;
                steps += 1;
            }
        }
        2 => {
            // Dots
            let r = (1.15 * scale).clamp(0.8 * scale.min(1.0), 2.2 * scale.max(1.0));
            let step = spacing * 1.1;
            let mut row = 0usize;
            let mut y = rect.top() + step * 0.5;
            let mut steps = 0usize;
            while y < rect.bottom() - r * 0.25 && steps < CHART_MAX_PATTERN_STEPS {
                let offset = if row.is_multiple_of(2) {
                    step * 0.5
                } else {
                    0.0
                };
                let mut x = rect.left() + offset + r;
                while x < rect.right() - r * 0.25 && steps < CHART_MAX_PATTERN_STEPS {
                    painter.circle_filled(pos2(x, y), r, ink);
                    x += step;
                    steps += 1;
                }
                y += step * 0.85;
                row += 1;
            }
        }
        3 => {
            // Horizontal lines
            let mut y = rect.top() + spacing * 0.5;
            let mut steps = 0usize;
            while y < rect.bottom() && steps < CHART_MAX_PATTERN_STEPS {
                painter.line_segment([pos2(rect.left(), y), pos2(rect.right(), y)], stroke);
                y += spacing;
                steps += 1;
            }
        }
        4 => {
            // Crosshatch X
            let h = rect.height();
            let step = spacing * 1.3;
            let mut x = rect.left() - h;
            let mut steps = 0usize;
            while x < rect.right() + h && steps < CHART_MAX_PATTERN_STEPS {
                clip_diag(x, rect.bottom(), x + h, rect.top());
                clip_diag(x, rect.top(), x + h, rect.bottom());
                x += step;
                steps += 1;
            }
        }
        _ => {
            // Vertical lines
            let mut x = rect.left() + spacing * 0.5;
            let mut steps = 0usize;
            while x < rect.right() && steps < CHART_MAX_PATTERN_STEPS {
                painter.line_segment([pos2(x, rect.top()), pos2(x, rect.bottom())], stroke);
                x += spacing;
                steps += 1;
            }
        }
    }
}

/// Paint a distinct geometric line marker at `center` (cycling every 6 series).
fn paint_line_marker(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    series_index: usize,
    fill: Color32,
    outline: Color32,
    scale: f32,
) {
    let r = radius.max(1.5);
    let ow = (1.3 * scale).clamp(0.8, 2.5);
    let border = Stroke::new(ow, outline);
    match series_index % 6 {
        0 => {
            painter.circle_filled(center, r, fill);
            painter.circle_stroke(center, r, border);
        }
        1 => {
            let sq = Rect::from_center_size(center, vec2(r * 1.75, r * 1.75));
            painter.rect_filled(sq, CornerRadius::same(1), fill);
            painter.rect_stroke(sq, CornerRadius::same(1), border, StrokeKind::Outside);
        }
        2 => {
            let d = r * 1.22;
            let pts = vec![
                pos2(center.x, center.y - d),
                pos2(center.x + d, center.y),
                pos2(center.x, center.y + d),
                pos2(center.x - d, center.y),
            ];
            painter.add(egui::Shape::convex_polygon(pts, fill, border));
        }
        3 => {
            let pts = vec![
                pos2(center.x, center.y - r * 1.2),
                pos2(center.x + r * 1.15, center.y + r * 0.9),
                pos2(center.x - r * 1.15, center.y + r * 0.9),
            ];
            painter.add(egui::Shape::convex_polygon(pts, fill, border));
        }
        4 => {
            let pts = vec![
                pos2(center.x - r * 1.15, center.y - r * 0.9),
                pos2(center.x + r * 1.15, center.y - r * 0.9),
                pos2(center.x, center.y + r * 1.2),
            ];
            painter.add(egui::Shape::convex_polygon(pts, fill, border));
        }
        _ => {
            let ring_stroke = Stroke::new((r * 0.55).clamp(1.2, 3.0), fill);
            painter.circle_filled(center, r, outline);
            painter.circle_stroke(center, (r * 0.85).max(1.0), ring_stroke);
        }
    }
}

/// Cohen-Sutherland segment clip against `rect` so rotated charts clip cleanly without axis-aligned artifacts.
fn clip_segment(mut a: Pos2, mut b: Pos2, rect: Rect) -> Option<(Pos2, Pos2)> {
    const INSIDE: u8 = 0;
    const LEFT: u8 = 1;
    const RIGHT: u8 = 2;
    const BOTTOM: u8 = 4;
    const TOP: u8 = 8;

    let outcode = |p: Pos2| -> u8 {
        let mut c = INSIDE;
        if p.x < rect.left() {
            c |= LEFT;
        } else if p.x > rect.right() {
            c |= RIGHT;
        }
        if p.y < rect.top() {
            c |= TOP;
        } else if p.y > rect.bottom() {
            c |= BOTTOM;
        }
        c
    };

    let mut code_a = outcode(a);
    let mut code_b = outcode(b);
    for _ in 0..8 {
        if (code_a | code_b) == 0 {
            return Some((a, b));
        }
        if (code_a & code_b) != 0 {
            return None;
        }
        let code_out = if code_a != 0 { code_a } else { code_b };
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let p = if (code_out & TOP) != 0 && dy.abs() > 1e-6 {
            pos2(a.x + dx * (rect.top() - a.y) / dy, rect.top())
        } else if (code_out & BOTTOM) != 0 && dy.abs() > 1e-6 {
            pos2(a.x + dx * (rect.bottom() - a.y) / dy, rect.bottom())
        } else if (code_out & RIGHT) != 0 && dx.abs() > 1e-6 {
            pos2(rect.right(), a.y + dy * (rect.right() - a.x) / dx)
        } else if (code_out & LEFT) != 0 && dx.abs() > 1e-6 {
            pos2(rect.left(), a.y + dy * (rect.left() - a.x) / dx)
        } else {
            return None;
        };
        if code_out == code_a {
            a = p;
            code_a = outcode(a);
        } else {
            b = p;
            code_b = outcode(b);
        }
    }
    None
}

/// Draw a bar with subtle rounding only on the outer value-tip end.
#[allow(clippy::too_many_arguments)]
fn draw_bar_rect(
    painter: &Painter,
    rect: Rect,
    horizontal: bool,
    positive: bool,
    rtl: bool,
    round_tip: bool,
    raw_color: Color32,
    raw_border_color: Color32,
    series_index: usize,
    patterns: bool,
    scale: f32,
    dimmed: bool,
    opacity: f32,
) {
    if !rect.is_positive() || rect.width() < 0.25 || rect.height() < 0.25 {
        return;
    }
    let fill = apply_dim(raw_color, dimmed, opacity);
    let border_color = apply_dim(raw_border_color, dimmed, opacity);
    let radius = if round_tip && rect.width() >= 5.0 * scale && rect.height() >= 5.0 * scale {
        let r = (2.5 * scale)
            .min(rect.width() * 0.28)
            .min(rect.height() * 0.28)
            .clamp(0.0, 6.0 * scale.max(1.0)) as u8;
        if horizontal {
            let right_tip = positive != rtl;
            if right_tip {
                CornerRadius {
                    nw: 0,
                    ne: r,
                    sw: 0,
                    se: r,
                }
            } else {
                CornerRadius {
                    nw: r,
                    ne: 0,
                    sw: r,
                    se: 0,
                }
            }
        } else if positive {
            CornerRadius {
                nw: r,
                ne: r,
                sw: 0,
                se: 0,
            }
        } else {
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: r,
                se: r,
            }
        }
    } else {
        CornerRadius::ZERO
    };
    painter.rect_filled(rect, radius, fill);
    if patterns {
        paint_series_pattern(
            painter,
            rect,
            series_index,
            raw_color,
            raw_border_color,
            scale,
            dimmed,
            opacity,
        );
    }
    let thickness = rect.width().min(rect.height());
    if thickness >= 3.5 * scale {
        let sw = (1.0 * scale).clamp(0.6 * scale.min(1.0), 1.5 * scale.max(1.0));
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(sw, border_color),
            StrokeKind::Outside,
        );
    }
}

struct LegendEntry {
    label: String,
    color: Color32,
    series_index: usize,
    is_overflow: bool,
}

fn build_legend_entries(chart: &ResolvedChart) -> Vec<LegendEntry> {
    if chart.chart_kind.is_pie_like() {
        chart
            .categories
            .iter()
            .take(CHART_MAX_CATEGORIES)
            .enumerate()
            .map(|(i, cat)| LegendEntry {
                label: cat.clone(),
                color: pie_slice_color(chart, i),
                series_index: i,
                is_overflow: false,
            })
            .collect()
    } else {
        chart
            .series
            .iter()
            .take(CHART_MAX_SERIES)
            .enumerate()
            .map(|(i, s)| LegendEntry {
                label: s.name.clone(),
                color: s.color,
                series_index: i,
                is_overflow: false,
            })
            .collect()
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_legend_swatch(
    painter: &Painter,
    rect: Rect,
    entry: &LegendEntry,
    chart: &ResolvedChart,
    raw_backdrop: Color32,
    scale: f32,
    dimmed: bool,
    opacity: f32,
) {
    if entry.is_overflow {
        return;
    }
    let color = apply_dim(entry.color, dimmed, opacity);
    let backdrop = apply_dim(raw_backdrop, dimmed, opacity);
    if chart.chart_kind == ChartKind::Line {
        let cy = rect.center().y;
        painter.line_segment(
            [pos2(rect.left(), cy), pos2(rect.right(), cy)],
            Stroke::new(
                (2.2 * scale).clamp(1.2 * scale.min(1.0), 3.5 * scale.max(1.0)),
                color,
            ),
        );
        paint_line_marker(
            painter,
            rect.center(),
            (rect.height() * 0.34).clamp(2.2 * scale.min(1.0), 5.5 * scale.max(1.0)),
            entry.series_index,
            color,
            backdrop,
            scale,
        );
    } else {
        let r = (2.0 * scale).clamp(1.0 * scale.min(1.0), 4.0 * scale.max(1.0)) as u8;
        let corner = CornerRadius::same(r);
        painter.rect_filled(rect, corner, color);
        if chart.patterns && !chart.chart_kind.is_pie_like() {
            paint_series_pattern(
                painter,
                rect,
                entry.series_index,
                entry.color,
                raw_backdrop,
                scale,
                dimmed,
                opacity,
            );
        }
        painter.rect_stroke(
            rect,
            corner,
            Stroke::new(
                (0.75 * scale).clamp(0.5 * scale.min(1.0), 1.0 * scale.max(1.0)),
                with_alpha(backdrop, 0.7),
            ),
            StrokeKind::Inside,
        );
    }
}

type VerticalLegendItem = (LegendEntry, std::sync::Arc<egui::Galley>);

/// A legend at the side of a chart.
struct VerticalLegend {
    items: Vec<VerticalLegendItem>,
    /// How many entries stand in every column but the last, which has the rest.
    per_column: usize,
    column_w: f32,
    column_gap: f32,
}

struct LegendMetrics {
    font_size: f32,
    swatch_w: f32,
    swatch_h: f32,
    swatch_gap: f32,
    item_gap: f32,
    row_gap: f32,
    pad: f32,
    base_size: f32,
    scale: f32,
    dimmed: bool,
    opacity: f32,
}

enum DeferredLegend {
    None,
    Horizontal(Vec<HorizontalLegendRow>, Rect, LegendMetrics),
    Vertical(VerticalLegend, Rect, LegendMetrics),
}

struct HorizontalLegendRow {
    items: Vec<(LegendEntry, std::sync::Arc<egui::Galley>, f32)>,
    row_width: f32,
    row_height: f32,
}

fn layout_horizontal_legend(
    painter: &Painter,
    chart: &ResolvedChart,
    entries: Vec<LegendEntry>,
    max_width: f32,
    max_height: f32,
    text_color: Color32,
    m: &LegendMetrics,
) -> (Vec<HorizontalLegendRow>, f32, bool) {
    let font_id = chart_font_id(painter, chart, false, m.font_size);
    let max_item_text_w = (max_width * 0.45).max(40.0 * m.scale.min(1.0));
    let total_entries = entries.len();
    let mut rows: Vec<HorizontalLegendRow> = Vec::new();
    let mut cur_items: Vec<(LegendEntry, std::sync::Arc<egui::Galley>, f32)> = Vec::new();
    let mut cur_w = 0.0_f32;
    let mut cur_h = 0.0_f32;
    let mut total_h = 0.0_f32;
    let mut shown = 0usize;
    let mut overflowed = false;

    for entry in entries {
        let galley = fit_single_line(
            painter,
            &entry.label,
            &font_id,
            text_color,
            max_item_text_w,
            chart.rtl,
        );
        let item_w = m.swatch_w + m.swatch_gap + galley.size().x;
        let item_h = galley.size().y.max(m.font_size);
        let next_w = if cur_items.is_empty() {
            item_w
        } else {
            cur_w + m.item_gap + item_w
        };
        if !cur_items.is_empty() && next_w > max_width {
            let next_total_h = if rows.is_empty() {
                cur_h
            } else {
                total_h + m.row_gap + cur_h
            };
            if next_total_h > max_height && !rows.is_empty() {
                overflowed = true;
                break;
            }
            total_h = next_total_h;
            rows.push(HorizontalLegendRow {
                items: std::mem::take(&mut cur_items),
                row_width: cur_w,
                row_height: cur_h,
            });
            if total_h + m.row_gap + item_h > max_height {
                overflowed = true;
                break;
            }
            cur_w = item_w;
            cur_h = item_h;
        } else {
            cur_w = next_w;
            cur_h = cur_h.max(item_h);
        }
        cur_items.push((entry, galley, item_w));
        shown += 1;
    }

    if !overflowed && !cur_items.is_empty() {
        let next_total_h = if rows.is_empty() {
            cur_h
        } else {
            total_h + m.row_gap + cur_h
        };
        if next_total_h <= max_height || rows.is_empty() {
            total_h = next_total_h;
            rows.push(HorizontalLegendRow {
                items: cur_items,
                row_width: cur_w,
                row_height: cur_h,
            });
        } else {
            shown = shown.saturating_sub(cur_items.len());
            overflowed = true;
        }
    }

    if overflowed
        && shown < total_entries
        && let Some(last_row) = rows.last_mut()
    {
        let mut dropped = total_entries.saturating_sub(shown);
        loop {
            let label = format!("+{dropped}");
            let more_g = shape_text(
                painter,
                &label,
                font_id.clone(),
                text_color,
                f32::INFINITY,
                chart.rtl,
            );
            let more_w = more_g.size().x;
            let needed = if last_row.items.is_empty() {
                more_w
            } else {
                last_row.row_width + m.item_gap + more_w
            };
            if needed <= max_width || last_row.items.is_empty() {
                let more_h = more_g.size().y.max(m.font_size);
                last_row.row_width = needed;
                last_row.row_height = last_row.row_height.max(more_h);
                last_row.items.push((
                    LegendEntry {
                        label,
                        color: Color32::TRANSPARENT,
                        series_index: 0,
                        is_overflow: true,
                    },
                    more_g,
                    more_w,
                ));
                break;
            }
            if let Some((_, _, popped_w)) = last_row.items.pop() {
                last_row.row_width = if last_row.items.is_empty() {
                    0.0
                } else {
                    (last_row.row_width - popped_w - m.item_gap).max(0.0)
                };
                dropped = dropped.saturating_add(1);
            }
        }
    }

    (rows, total_h, overflowed)
}

/// Find room for the legend beside the plot. Names that do not all fit get smaller text
/// first, then, at the side, up to [`CHART_LEGEND_COLUMNS`] columns; what still has no room
/// is counted in a final `+3`. `metrics` measures the legend at a part of its usual size.
fn reserve_legend(
    painter: &Painter,
    inner: &mut Rect,
    chart: &ResolvedChart,
    text_color: Color32,
    metrics: &dyn Fn(f32) -> LegendMetrics,
) -> DeferredLegend {
    if build_legend_entries(chart).is_empty() {
        return DeferredLegend::None;
    }
    let effective_pos = match (chart.legend, chart.rtl) {
        (ChartLegendPosition::Left, true) => ChartLegendPosition::Right,
        (ChartLegendPosition::Right, true) => ChartLegendPosition::Left,
        (pos, _) => pos,
    };
    let smallest = CHART_LEGEND_SIZES.len().saturating_sub(1);
    match effective_pos {
        ChartLegendPosition::Bottom | ChartLegendPosition::Top => {
            for (step, part) in CHART_LEGEND_SIZES.iter().enumerate() {
                let m = metrics(*part);
                let max_h = (inner.height() * 0.28).max(m.font_size + 4.0 * m.scale.min(1.0));
                let (rows, h, overflowed) = layout_horizontal_legend(
                    painter,
                    chart,
                    build_legend_entries(chart),
                    inner.width(),
                    max_h,
                    text_color,
                    &m,
                );
                if overflowed && step < smallest {
                    continue;
                }
                if rows.is_empty() || h >= inner.height() * 0.45 {
                    return DeferredLegend::None;
                }
                let area = if effective_pos == ChartLegendPosition::Bottom {
                    let a = Rect::from_min_max(pos2(inner.left(), inner.bottom() - h), inner.max);
                    inner.max.y = (inner.max.y - h - m.pad).max(inner.min.y);
                    a
                } else {
                    let a = Rect::from_min_max(inner.min, pos2(inner.right(), inner.top() + h));
                    inner.min.y = (inner.min.y + h + m.pad).min(inner.max.y);
                    a
                };
                return DeferredLegend::Horizontal(rows, area, m);
            }
            DeferredLegend::None
        }
        ChartLegendPosition::Left | ChartLegendPosition::Right => {
            let mut best: Option<(VerticalLegend, LegendMetrics, LegendFit, usize)> = None;
            'sizes: for columns in 1..=CHART_LEGEND_COLUMNS {
                for part in CHART_LEGEND_SIZES {
                    let m = metrics(part);
                    let Some((legend, fit)) =
                        layout_vertical_legend(painter, chart, *inner, text_color, columns, &m)
                    else {
                        // So many columns have no room for names of this size.
                        continue;
                    };
                    // One column cuts long names short, as it always did. Several do so
                    // only when no size shows the names whole.
                    let done = fit == LegendFit::Whole || (columns == 1 && fit == LegendFit::Cut);
                    // Smaller text cuts less off, and another column more; but only
                    // another column makes room for names left out.
                    let better = best.as_ref().is_none_or(|(_, _, before, with)| {
                        fit > *before
                            || (fit == *before && (fit == LegendFit::LeavesOut || columns == *with))
                    });
                    if better {
                        best = Some((legend, m, fit, columns));
                    }
                    if done {
                        break 'sizes;
                    }
                }
            }
            best.map_or(DeferredLegend::None, |(legend, m, ..)| {
                place_vertical_legend(legend, inner, effective_pos, chart, m)
            })
        }
        ChartLegendPosition::None => DeferredLegend::None,
    }
}

/// How high a column of the legend may be.
fn legend_column_room(height: f32, m: &LegendMetrics) -> f32 {
    height + 2.0 * m.scale.min(1.0)
}

/// How well a legend fits, from worst to best.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LegendFit {
    /// Some names have no room at all.
    LeavesOut,
    /// All have room, some of them cut short.
    Cut,
    Whole,
}

/// The legend in `columns` columns, and how well it fits. `None` when so
/// many columns have no room for a key and about six letters each.
fn layout_vertical_legend(
    painter: &Painter,
    chart: &ResolvedChart,
    inner: Rect,
    text_color: Color32,
    columns: usize,
    m: &LegendMetrics,
) -> Option<(VerticalLegend, LegendFit)> {
    let key = m.swatch_w + m.swatch_gap;
    let column_gap = m.item_gap;
    let max_col_w = if columns <= 1 {
        (inner.width() * 0.26).max(56.0 * m.scale.min(1.0))
    } else {
        #[allow(clippy::cast_precision_loss)]
        let count = columns as f32;
        let each = (inner.width() * CHART_LEGEND_SHARE - column_gap * (count - 1.0)) / count;
        if each < key + m.font_size * 3.0 {
            return None;
        }
        each
    };
    let text_max_w = (max_col_w - key).max(24.0 * m.scale.min(1.0));
    let font_id = chart_font_id(painter, chart, false, m.font_size);
    let entries = build_legend_entries(chart);
    let count = entries.len();
    let mut items = Vec::with_capacity(count);
    let mut widest = 0.0_f32;
    let mut row_h = m.swatch_h;
    let mut total_h = 0.0_f32;
    let mut whole = true;
    for entry in entries {
        let galley = fit_single_line(
            painter,
            &entry.label,
            &font_id,
            text_color,
            text_max_w,
            chart.rtl,
        );
        widest = widest.max(key + galley.size().x);
        row_h = row_h.max(galley.size().y);
        total_h += galley.size().y.max(m.swatch_h);
        whole &= entry.label.contains('\u{2026}') || !galley.text().contains('\u{2026}');
        items.push((entry, galley));
    }
    let room = legend_column_room(inner.height(), m);
    let (per_column, fits) = if columns <= 1 {
        #[allow(clippy::cast_precision_loss)]
        let gaps = m.row_gap * count.saturating_sub(1) as f32;
        (count, total_h + gaps <= room)
    } else {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let most = ((room + m.row_gap) / (row_h + m.row_gap))
            .floor()
            .clamp(1.0, 1000.0) as usize;
        let even = count.div_ceil(columns);
        (even.min(most), even <= most)
    };
    Some((
        VerticalLegend {
            items,
            per_column: per_column.max(1),
            column_w: widest.min(max_col_w),
            column_gap,
        },
        match (fits, whole) {
            (false, _) => LegendFit::LeavesOut,
            (true, false) => LegendFit::Cut,
            (true, true) => LegendFit::Whole,
        },
    ))
}

fn place_vertical_legend(
    legend: VerticalLegend,
    inner: &mut Rect,
    effective_pos: ChartLegendPosition,
    chart: &ResolvedChart,
    m: LegendMetrics,
) -> DeferredLegend {
    let used = legend
        .items
        .len()
        .div_ceil(legend.per_column)
        .clamp(1, CHART_LEGEND_COLUMNS);
    #[allow(clippy::cast_precision_loss)]
    let more = used.saturating_sub(1) as f32;
    let width = legend.column_w + more * (legend.column_w + legend.column_gap);
    if width >= inner.width() * 0.45 {
        return DeferredLegend::None;
    }
    let area = allocate_side_legend_rect(inner, effective_pos, width, chart, &m);
    DeferredLegend::Vertical(legend, area, m)
}

fn allocate_side_legend_rect(
    inner: &mut Rect,
    effective_pos: ChartLegendPosition,
    col_w: f32,
    chart: &ResolvedChart,
    m: &LegendMetrics,
) -> Rect {
    if chart.chart_kind.is_pie_like() {
        let pie_gap = (m.base_size * 2.2).clamp(16.0 * m.scale.min(1.0), 38.0 * m.scale.max(1.0));
        let max_pie_d = (inner.width() - col_w - pie_gap)
            .min(inner.height() * 0.92)
            .max(40.0 * m.scale.min(1.0));
        let total_w = max_pie_d + pie_gap + col_w;
        let pair_left = (inner.center().x - total_w * 0.5).max(inner.left());
        let pair_right = (pair_left + total_w).min(inner.right());
        if effective_pos == ChartLegendPosition::Left {
            let leg = Rect::from_min_max(
                pos2(pair_left, inner.top()),
                pos2(pair_left + col_w, inner.bottom()),
            );
            inner.min.x = (leg.right() + pie_gap).min(inner.max.x);
            inner.max.x = pair_right;
            leg
        } else {
            let leg = Rect::from_min_max(
                pos2(pair_right - col_w, inner.top()),
                pos2(pair_right, inner.bottom()),
            );
            inner.min.x = pair_left;
            inner.max.x = (leg.left() - pie_gap).max(inner.min.x);
            leg
        }
    } else if effective_pos == ChartLegendPosition::Left {
        let a = Rect::from_min_max(inner.min, pos2(inner.left() + col_w, inner.bottom()));
        inner.min.x = (inner.min.x + col_w + m.pad).min(inner.max.x);
        a
    } else {
        let a = Rect::from_min_max(pos2(inner.right() - col_w, inner.top()), inner.max);
        inner.max.x = (inner.max.x - col_w - m.pad).max(inner.min.x);
        a
    }
}

fn paint_horizontal_legend(
    painter: &Painter,
    rows: &[HorizontalLegendRow],
    area: Rect,
    chart: &ResolvedChart,
    text_color: Color32,
    raw_backdrop: Color32,
    m: &LegendMetrics,
) {
    let mut y = area.top();
    for row in rows {
        if chart.rtl {
            let mut x = area.center().x + row.row_width * 0.5;
            for (entry, galley, item_w) in &row.items {
                let left = x - *item_w;
                if entry.is_overflow {
                    let text_pos = pos2(
                        x - galley.size().x,
                        y + (row.row_height - galley.size().y) * 0.5,
                    );
                    painter.galley(text_pos, galley.clone(), text_color);
                } else {
                    let swatch_rect = Rect::from_min_size(
                        pos2(x - m.swatch_w, y + (row.row_height - m.swatch_h) * 0.5),
                        vec2(m.swatch_w, m.swatch_h),
                    );
                    draw_legend_swatch(
                        painter,
                        swatch_rect,
                        entry,
                        chart,
                        raw_backdrop,
                        m.scale,
                        m.dimmed,
                        m.opacity,
                    );
                    let text_pos = pos2(
                        x - m.swatch_w - m.swatch_gap - galley.size().x,
                        y + (row.row_height - galley.size().y) * 0.5,
                    );
                    painter.galley(text_pos, galley.clone(), text_color);
                }
                x = left - m.item_gap;
            }
        } else {
            let mut x = area.center().x - row.row_width * 0.5;
            for (entry, galley, item_w) in &row.items {
                if entry.is_overflow {
                    let text_pos = pos2(x, y + (row.row_height - galley.size().y) * 0.5);
                    painter.galley(text_pos, galley.clone(), text_color);
                } else {
                    let swatch_rect = Rect::from_min_size(
                        pos2(x, y + (row.row_height - m.swatch_h) * 0.5),
                        vec2(m.swatch_w, m.swatch_h),
                    );
                    draw_legend_swatch(
                        painter,
                        swatch_rect,
                        entry,
                        chart,
                        raw_backdrop,
                        m.scale,
                        m.dimmed,
                        m.opacity,
                    );
                    let text_pos = pos2(
                        x + m.swatch_w + m.swatch_gap,
                        y + (row.row_height - galley.size().y) * 0.5,
                    );
                    painter.galley(text_pos, galley.clone(), text_color);
                }
                x += *item_w + m.item_gap;
            }
        }
        y += row.row_height + m.row_gap;
    }
}

fn paint_vertical_legend(
    painter: &Painter,
    legend: &VerticalLegend,
    area: Rect,
    chart: &ResolvedChart,
    text_color: Color32,
    raw_backdrop: Color32,
    m: &LegendMetrics,
) {
    let mut rest = legend.items.as_slice();
    let mut left = if chart.rtl {
        area.right() - legend.column_w
    } else {
        area.left()
    };
    let mut top = None;
    for column in 0..CHART_LEGEND_COLUMNS {
        // The last column has all the names left, and counts those without room.
        let count = if column + 1 == CHART_LEGEND_COLUMNS {
            rest.len()
        } else {
            rest.len().min(legend.per_column)
        };
        let (items, others) = rest.split_at(count);
        if items.is_empty() {
            return;
        }
        let at = Rect::from_min_max(
            pos2(left, area.top()),
            pos2(left + legend.column_w, area.bottom()),
        );
        let y = paint_legend_column(painter, items, at, top, chart, text_color, raw_backdrop, m);
        top = top.or(Some(y));
        let step = legend.column_w + legend.column_gap;
        left += if chart.rtl { -step } else { step };
        rest = others;
    }
}

/// Paint one column of the legend from `top` down, or in the middle of `area`. Returns
/// where it starts.
#[allow(clippy::too_many_arguments)]
fn paint_legend_column(
    painter: &Painter,
    items: &[VerticalLegendItem],
    area: Rect,
    top: Option<f32>,
    chart: &ResolvedChart,
    text_color: Color32,
    raw_backdrop: Color32,
    m: &LegendMetrics,
) -> f32 {
    let row_heights: Vec<f32> = items
        .iter()
        .map(|(_, g)| g.size().y.max(m.swatch_h))
        .collect();
    let total_h: f32 = row_heights
        .iter()
        .enumerate()
        .map(|(i, h)| h + if i > 0 { m.row_gap } else { 0.0 })
        .sum();
    let avail_h = legend_column_room(area.height(), m);
    let (visible_count, dropped) = if total_h <= avail_h || items.is_empty() {
        (items.len(), 0usize)
    } else {
        let more_h = m.font_size.max(m.swatch_h);
        let budget = (avail_h - more_h - m.row_gap).max(0.0);
        let mut used = 0.0_f32;
        let mut fit = 0usize;
        for (i, &h) in row_heights.iter().enumerate() {
            let add = h + if i > 0 { m.row_gap } else { 0.0 };
            if used + add <= budget {
                used += add;
                fit += 1;
            } else {
                break;
            }
        }
        (fit, items.len().saturating_sub(fit))
    };

    let drawn_h: f32 = if dropped == 0 {
        total_h
    } else {
        let mut h = 0.0_f32;
        for (i, rh) in row_heights.iter().take(visible_count).enumerate() {
            h += rh + if i > 0 { m.row_gap } else { 0.0 };
        }
        let more_h = m.font_size.max(m.swatch_h);
        if visible_count > 0 {
            h += m.row_gap + more_h;
        } else {
            h = more_h;
        }
        h
    };
    let start = top.unwrap_or_else(|| (area.center().y - drawn_h * 0.5).max(area.top()));
    let mut y = start;
    for (entry, galley) in items.iter().take(visible_count) {
        let row_h = galley.size().y.max(m.swatch_h);
        if chart.rtl {
            let swatch_rect = Rect::from_min_size(
                pos2(area.right() - m.swatch_w, y + (row_h - m.swatch_h) * 0.5),
                vec2(m.swatch_w, m.swatch_h),
            );
            draw_legend_swatch(
                painter,
                swatch_rect,
                entry,
                chart,
                raw_backdrop,
                m.scale,
                m.dimmed,
                m.opacity,
            );
            let text_pos = pos2(
                area.right() - m.swatch_w - m.swatch_gap - galley.size().x,
                y + (row_h - galley.size().y) * 0.5,
            );
            painter.galley(text_pos, galley.clone(), text_color);
        } else {
            let swatch_rect = Rect::from_min_size(
                pos2(area.left(), y + (row_h - m.swatch_h) * 0.5),
                vec2(m.swatch_w, m.swatch_h),
            );
            draw_legend_swatch(
                painter,
                swatch_rect,
                entry,
                chart,
                raw_backdrop,
                m.scale,
                m.dimmed,
                m.opacity,
            );
            let text_pos = pos2(
                area.left() + m.swatch_w + m.swatch_gap,
                y + (row_h - galley.size().y) * 0.5,
            );
            painter.galley(text_pos, galley.clone(), text_color);
        }
        y += row_h + m.row_gap;
    }
    if dropped > 0 {
        let font_id = chart_font_id(painter, chart, false, m.font_size);
        let more_g = shape_text(
            painter,
            &format!("+{dropped}"),
            font_id,
            text_color,
            f32::INFINITY,
            chart.rtl,
        );
        let row_h = more_g.size().y.max(m.swatch_h);
        let text_pos = if chart.rtl {
            pos2(
                area.right() - more_g.size().x,
                y + (row_h - more_g.size().y) * 0.5,
            )
        } else {
            pos2(area.left(), y + (row_h - more_g.size().y) * 0.5)
        };
        painter.galley(text_pos, more_g, text_color);
    }
    start
}

/// Paint a vertical rotated axis title centred at `center` without scanning all slide shapes.
fn paint_rotated_text(
    painter: &Painter,
    galley: std::sync::Arc<egui::Galley>,
    center: Pos2,
    angle: f32,
    color: Color32,
) {
    let rad = angle.to_radians();
    let (s, c) = rad.sin_cos();
    let half = galley.size() * 0.5;
    let pos = pos2(
        center.x - (half.x * c - half.y * s),
        center.y - (half.x * s + half.y * c),
    );
    painter.add(egui::Shape::Text(
        egui::epaint::TextShape::new(pos, galley, color).with_angle(rad),
    ));
}

/// Paint one resolved chart into `screen_rect`.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_chart(
    painter: &Painter,
    screen_rect: Rect,
    scale: f32,
    chart: &ResolvedChart,
    slide_bg: Option<Color32>,
    dimmed: bool,
    opacity: f32,
) {
    if !screen_rect.is_positive() || !scale.is_finite() || scale <= 0.0 {
        return;
    }
    let op = opacity.clamp(0.0, 1.0);
    if op <= 0.0 {
        return;
    }
    let clip = screen_rect.intersect(painter.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let clipped_painter = painter.with_clip_rect(clip);
    let painter = &clipped_painter;

    if let Some(bg) = chart.background {
        painter.rect_filled(screen_rect, CornerRadius::ZERO, apply_dim(bg, dimmed, op));
    }

    let (raw_backdrop, is_dark_bg) = effective_backdrop(chart, slide_bg);
    let backdrop = apply_dim(raw_backdrop, dimmed, op);
    let text_color = apply_dim(chart.text_color, dimmed, op);
    let muted_text = apply_dim(muted_chart_text(chart.text_color, raw_backdrop), dimmed, op);
    let grid_color = with_alpha(text_color, if is_dark_bg { 0.18 } else { 0.13 });
    let axis_color = with_alpha(text_color, if is_dark_bg { 0.44 } else { 0.36 });
    let zero_axis_color = with_alpha(text_color, if is_dark_bg { 0.62 } else { 0.55 });

    // Thresholds are measured in slide pixels so phones and high-DPI exports show the same parts.
    let slide_w = screen_rect.width() / scale;
    let slide_h = screen_rect.height() / scale;
    let is_tiny = slide_w < TINY_CHART_WIDTH_PX || slide_h < TINY_CHART_HEIGHT_PX;
    let max_s = scale.max(1.0);
    let min_s = scale.min(1.0);
    let ref_dim = screen_rect.height().min(screen_rect.width() * 0.65);
    let base_size = match chart.text_size {
        Some(sz) if sz.is_finite() && sz > 0.0 => (sz * scale).clamp(1.0, 72.0 * max_s),
        _ => (ref_dim * 0.047).clamp((8.5 * min_s).max(1.0), 19.0 * max_s),
    };
    let title_size = (base_size * 1.30).clamp((9.0 * min_s).max(1.0), 42.0 * max_s);
    let label_size = (base_size * 0.90).clamp((7.0 * min_s).max(1.0), 32.0 * max_s);
    let value_size = (base_size * 0.88).clamp((6.5 * min_s).max(1.0), 28.0 * max_s);
    let legend_size = (base_size * 0.90).clamp((7.0 * min_s).max(1.0), 30.0 * max_s);
    let axis_title_size = (base_size * 0.96).clamp((7.5 * min_s).max(1.0), 32.0 * max_s);

    let pad = if is_tiny {
        (4.0 * scale.max(0.25))
            .min(screen_rect.width() * 0.06)
            .min(screen_rect.height() * 0.06)
    } else {
        (base_size * 1.2).clamp(8.0 * min_s, 22.0 * max_s)
    };
    let mut inner = screen_rect.shrink(pad);
    if !inner.is_positive() {
        return;
    }

    // Title
    let show_title = chart.title.as_deref().is_some_and(|t| !t.trim().is_empty())
        && slide_w >= 120.0
        && slide_h >= 95.0;
    if show_title && let Some(title) = chart.title.as_deref() {
        let title_font = chart_font_id(painter, chart, true, title_size);
        let galley = fit_wrapped_lines(
            painter,
            title.trim(),
            &title_font,
            text_color,
            inner.width(),
            2,
            chart.rtl,
        );
        let pos = pos2(inner.center().x - galley.size().x * 0.5, inner.top());
        let h = galley.size().y;
        painter.galley(pos, galley, text_color);
        let gap = (base_size * 0.7).clamp(4.0 * min_s, 14.0 * max_s);
        inner.min.y = (inner.min.y + h + gap).min(inner.max.y);
    }

    if !inner.is_positive() {
        return;
    }

    let usual_legend_size = legend_size;
    let legend_metrics = |part: f32| {
        // Never smaller than the smallest text of a legend.
        let legend_size =
            (usual_legend_size * part).max(usual_legend_size.min((7.0 * min_s).max(1.0)));
        LegendMetrics {
            font_size: legend_size,
            swatch_w: if chart.chart_kind == ChartKind::Line {
                (legend_size * 1.7).clamp(14.0 * min_s, 28.0 * max_s)
            } else {
                (legend_size * 1.0).clamp(10.0 * min_s, 18.0 * max_s)
            },
            swatch_h: (legend_size * 0.92).clamp(9.0 * min_s, 16.0 * max_s),
            swatch_gap: (legend_size * 0.45).clamp(3.0 * min_s, 8.0 * max_s),
            item_gap: (legend_size * 1.25).clamp(8.0 * min_s, 22.0 * max_s),
            row_gap: (legend_size * 0.42).clamp(3.0 * min_s, 8.0 * max_s),
            pad: (base_size * 1.15).clamp(8.0 * min_s, 20.0 * max_s),
            base_size,
            scale,
            dimmed,
            opacity: op,
        }
    };

    let deferred = if chart.legend != ChartLegendPosition::None && !is_tiny && slide_h >= 130.0 {
        reserve_legend(painter, &mut inner, chart, muted_text, &legend_metrics)
    } else {
        DeferredLegend::None
    };

    if !inner.is_positive() {
        return;
    }

    match deferred {
        DeferredLegend::Horizontal(rows, area, metrics) => {
            paint_horizontal_legend(
                painter,
                &rows,
                area,
                chart,
                muted_text,
                raw_backdrop,
                &metrics,
            );
        }
        DeferredLegend::Vertical(legend, area, metrics) => {
            paint_vertical_legend(
                painter,
                &legend,
                area,
                chart,
                muted_text,
                raw_backdrop,
                &metrics,
            );
        }
        DeferredLegend::None => {}
    }

    let show_tick_labels = slide_w >= 140.0 && slide_h >= 90.0;
    let show_axis_titles = !is_tiny && slide_h >= 160.0;
    let show_value_labels = chart.show_values && !is_tiny;

    let style = ChartStyle {
        scale,
        dimmed,
        opacity: op,
        text_color,
        muted_text,
        grid_color,
        axis_color,
        zero_axis_color,
        raw_backdrop,
        backdrop,
        label_size,
        value_size,
        axis_title_size,
        is_tiny,
        show_tick_labels,
        show_axis_titles,
        show_value_labels,
    };

    match chart.chart_kind {
        ChartKind::Pie | ChartKind::Doughnut => {
            paint_pie_or_doughnut(painter, inner, chart, &style);
        }
        ChartKind::Column | ChartKind::ColumnStacked | ChartKind::Line => {
            paint_vertical_cartesian(painter, inner, chart, &style);
        }
        ChartKind::Bar | ChartKind::BarStacked => {
            paint_horizontal_bars(painter, inner, chart, &style);
        }
    }
}

struct ChartStyle {
    scale: f32,
    dimmed: bool,
    opacity: f32,
    text_color: Color32,
    muted_text: Color32,
    grid_color: Color32,
    axis_color: Color32,
    zero_axis_color: Color32,
    raw_backdrop: Color32,
    backdrop: Color32,
    label_size: f32,
    value_size: f32,
    axis_title_size: f32,
    is_tiny: bool,
    show_tick_labels: bool,
    show_axis_titles: bool,
    show_value_labels: bool,
}

#[allow(clippy::too_many_arguments, clippy::cognitive_complexity)]
fn paint_vertical_cartesian(
    painter: &Painter,
    mut area: Rect,
    chart: &ResolvedChart,
    st: &ChartStyle,
) {
    let min_s = st.scale.min(1.0);
    let max_s = st.scale.max(1.0);
    let n_cats = chart.categories.len().min(CHART_MAX_CATEGORIES);
    let n_series = chart.series.len().min(CHART_MAX_SERIES);
    let axis = compute_axis_scale(
        chart.chart_kind,
        &chart.series,
        n_cats,
        chart.number_format,
        chart.min,
        chart.max,
    );
    let label_font = chart_font_id(painter, chart, false, st.label_size);
    let val_font = chart_font_id(painter, chart, true, st.value_size);
    let axis_title_font = chart_font_id(painter, chart, true, st.axis_title_size);

    // Reserve value axis title gutter (left in LTR, right in RTL).
    let val_title_galley = if st.show_axis_titles {
        chart
            .value_axis_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                fit_single_line(
                    painter,
                    s.trim(),
                    &axis_title_font,
                    st.muted_text,
                    area.height() * 0.85,
                    chart.rtl,
                )
            })
    } else {
        None
    };
    let val_title_gap = (st.axis_title_size * 0.72).clamp(6.0 * min_s, 14.0 * max_s);
    let val_title_strip = val_title_galley
        .as_ref()
        .map_or(0.0, |g| g.size().y + val_title_gap);

    // Reserve category axis title at bottom.
    let cat_title_galley = if st.show_axis_titles {
        chart
            .category_axis_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                fit_single_line(
                    painter,
                    s.trim(),
                    &axis_title_font,
                    st.muted_text,
                    area.width() * 0.9,
                    chart.rtl,
                )
            })
    } else {
        None
    };
    if let Some(ref g) = cat_title_galley {
        let strip = g.size().y + val_title_gap;
        area.max.y = (area.max.y - strip).max(area.min.y);
    }

    // Reserve value tick labels gutter.
    let tick_gap = (st.label_size * 0.55).clamp(4.0 * min_s, 10.0 * max_s);
    let tick_galleys: Vec<(f64, std::sync::Arc<egui::Galley>)> = if st.show_tick_labels {
        axis.ticks
            .iter()
            .map(|&v| {
                let s = fmt_tick(chart, &axis, v);
                let g = fit_single_number_line(
                    painter,
                    &s,
                    chart,
                    &label_font,
                    st.muted_text,
                    (area.width() * 0.22).max(28.0 * min_s),
                );
                (v, g)
            })
            .collect()
    } else {
        Vec::new()
    };
    let y_gutter = if st.show_tick_labels {
        let max_tick_w = tick_galleys
            .iter()
            .map(|(_, g)| g.size().x)
            .fold(0.0_f32, f32::max);
        (max_tick_w + tick_gap).min(area.width() * 0.26)
    } else {
        0.0
    };

    // Reserve top breathing room for outside value labels / top tick label.
    let top_pad = if st.show_value_labels && !matches!(chart.chart_kind, ChartKind::ColumnStacked) {
        (st.value_size * 1.45).clamp(10.0 * min_s, 22.0 * max_s)
    } else if st.show_tick_labels {
        (st.label_size * 0.65).clamp(4.0 * min_s, 10.0 * max_s)
    } else {
        2.0 * min_s
    };
    let right_edge_pad = if st.show_tick_labels {
        (st.label_size * 0.5).clamp(4.0 * min_s, 10.0 * max_s)
    } else {
        2.0 * min_s
    };

    let (plot_left, plot_right) = if chart.rtl {
        (
            area.left() + right_edge_pad,
            (area.right() - y_gutter - val_title_strip)
                .max(area.left() + right_edge_pad + 4.0 * min_s),
        )
    } else {
        (
            area.left() + y_gutter + val_title_strip,
            (area.right() - right_edge_pad)
                .max(area.left() + y_gutter + val_title_strip + 4.0 * min_s),
        )
    };

    // Measure category axis strip height (may wrap to 2 lines when <= 12 categories).
    let slot_w = if n_cats > 0 {
        (plot_right - plot_left) / n_cats as f32
    } else {
        plot_right - plot_left
    };
    let can_wrap = n_cats <= 12 && slot_w >= 44.0 * st.scale.max(0.25);
    let mut cat_height = 0.0_f32;
    let cat_stride = if !st.show_tick_labels || n_cats == 0 {
        1
    } else {
        // Shape only up to the 4 longest labels by character count instead of every category.
        let mut by_len: Vec<(usize, usize)> = chart
            .categories
            .iter()
            .take(n_cats)
            .enumerate()
            .map(|(i, c)| (i, c.chars().count()))
            .collect();
        by_len.sort_by_key(|&(_, len)| std::cmp::Reverse(len));
        let single_max = by_len
            .into_iter()
            .take(4)
            .filter_map(|(i, _)| chart.categories.get(i))
            .map(|c| {
                shape_text(
                    painter,
                    c,
                    label_font.clone(),
                    st.muted_text,
                    f32::INFINITY,
                    chart.rtl,
                )
                .size()
                .x
            })
            .fold(0.0_f32, f32::max);
        let min_step = if can_wrap {
            slot_w
        } else {
            let gap = (st.label_size * 0.65).clamp(5.0 * min_s, 12.0 * max_s);
            single_max
                .min(110.0 * st.scale.max(0.25))
                .max(st.label_size * 2.2)
                + gap
        };
        label_stride(n_cats, slot_w, min_step)
    };
    let cat_label_max_w = if can_wrap && cat_stride == 1 {
        (slot_w * 0.90).max(20.0 * min_s)
    } else {
        (slot_w * cat_stride as f32 - (st.label_size * 0.45).clamp(3.0 * min_s, 8.0 * max_s))
            .max(16.0 * min_s)
    };
    let mut cat_galleys: Vec<(usize, std::sync::Arc<egui::Galley>)> = Vec::new();
    if st.show_tick_labels && n_cats > 0 {
        for i in (0..n_cats).step_by(cat_stride) {
            let Some(raw) = chart.categories.get(i) else {
                continue;
            };
            let g = if can_wrap && cat_stride == 1 {
                fit_wrapped_lines(
                    painter,
                    raw,
                    &label_font,
                    st.muted_text,
                    cat_label_max_w,
                    2,
                    chart.rtl,
                )
            } else {
                fit_single_line(
                    painter,
                    raw,
                    &label_font,
                    st.muted_text,
                    cat_label_max_w,
                    chart.rtl,
                )
            };
            cat_height = cat_height.max(g.size().y);
            cat_galleys.push((i, g));
        }
    }
    let cat_gap = if st.show_tick_labels && n_cats > 0 {
        (st.label_size * 0.55).clamp(3.0 * min_s, 8.0 * max_s)
    } else {
        0.0
    };
    let bottom_value_pad = if st.show_value_labels
        && !matches!(chart.chart_kind, ChartKind::ColumnStacked)
        && axis.min < 0.0
    {
        (st.value_size * 1.25).clamp(8.0 * min_s, 18.0 * max_s)
    } else {
        0.0
    };

    let plot_rect = Rect::from_min_max(
        pos2(
            plot_left,
            (area.top() + top_pad).min(area.bottom() - 8.0 * min_s),
        ),
        pos2(
            plot_right,
            (area.bottom() - cat_height - cat_gap - bottom_value_pad)
                .max(area.top() + top_pad + 8.0 * min_s),
        ),
    );
    if !plot_rect.is_positive() {
        return;
    }

    let y_of_t = |t: f64| -> f32 { plot_rect.bottom() - t as f32 * plot_rect.height() };
    let zero_y = y_of_t(axis.zero_t());

    // Paint value-axis title rotated beside tick labels.
    if let Some(g) = val_title_galley {
        let cx = if chart.rtl {
            area.right() - g.size().y * 0.5
        } else {
            area.left() + g.size().y * 0.5
        };
        let angle = if chart.rtl { 90.0 } else { -90.0 };
        paint_rotated_text(
            painter,
            g,
            pos2(cx, plot_rect.center().y),
            angle,
            st.muted_text,
        );
    }

    // Paint category-axis title centred below category labels.
    if let Some(g) = cat_title_galley {
        let pos = pos2(
            plot_rect.center().x - g.size().x * 0.5,
            area.bottom() + val_title_gap,
        );
        painter.galley(pos, g, st.muted_text);
    }

    // Gridlines and Y-axis tick labels.
    let mut last_tick_rect: Option<Rect> = None;
    for (idx, &tick_val) in axis.ticks.iter().enumerate() {
        let Some(t) = axis.normalize(tick_val) else {
            continue;
        };
        let y = y_of_t(t);
        if !y.is_finite() {
            continue;
        }
        let is_zero = tick_val == 0.0;
        let line_stroke = if is_zero {
            Stroke::new(
                if axis.crosses_zero() {
                    (1.5 * st.scale).clamp(1.0 * min_s, 2.5 * max_s)
                } else {
                    (1.2 * st.scale).clamp(0.8 * min_s, 2.0 * max_s)
                },
                if axis.crosses_zero() {
                    st.zero_axis_color
                } else {
                    st.axis_color
                },
            )
        } else {
            Stroke::new(
                (1.0 * st.scale).clamp(0.6 * min_s, 1.4 * max_s),
                st.grid_color,
            )
        };
        painter.line_segment(
            [pos2(plot_rect.left(), y), pos2(plot_rect.right(), y)],
            line_stroke,
        );

        if let Some((_, g)) = tick_galleys.get(idx) {
            let x = if chart.rtl {
                plot_rect.right() + tick_gap
            } else {
                plot_rect.left() - tick_gap - g.size().x
            };
            let pos = pos2(x, y - g.size().y * 0.5);
            let r = Rect::from_min_size(pos, g.size()).expand(1.5 * min_s);
            if last_tick_rect.is_none_or(|prev| !prev.intersects(r)) {
                painter.galley(pos, g.clone(), st.muted_text);
                last_tick_rect = Some(r);
            }
        }
    }

    // Draw stronger zero baseline even if 0.0 wasn't in the tick list (e.g., odd user bounds crossing 0).
    if axis.crosses_zero() && !axis.ticks.contains(&0.0) {
        painter.line_segment(
            [
                pos2(plot_rect.left(), zero_y),
                pos2(plot_rect.right(), zero_y),
            ],
            Stroke::new(
                (1.5 * st.scale).clamp(1.0 * min_s, 2.5 * max_s),
                st.zero_axis_color,
            ),
        );
    }

    // Draw bottom category baseline if zero isn't at the bottom.
    if axis.min > 0.0 || axis.max < 0.0 {
        painter.line_segment(
            [plot_rect.left_bottom(), plot_rect.right_bottom()],
            Stroke::new(
                (1.0 * st.scale).clamp(0.7 * min_s, 1.5 * max_s),
                st.axis_color,
            ),
        );
    }

    let cat_center_x = |cat: usize| -> f32 {
        let local = (cat as f32 + 0.5) * slot_w;
        if chart.rtl {
            plot_rect.right() - local
        } else {
            plot_rect.left() + local
        }
    };

    // Category labels sit below the space reserved for negative value labels.
    for (cat, g) in cat_galleys {
        let cx = cat_center_x(cat);
        let pos = pos2(
            cx - g.size().x * 0.5,
            plot_rect.bottom() + bottom_value_pad + cat_gap,
        );
        painter.galley(pos, g, st.muted_text);
    }

    if n_cats == 0 || n_series == 0 {
        return;
    }

    let mut guard = LabelGuard::new((2.0 * st.scale).clamp(1.0 * min_s, 4.0 * max_s));
    match chart.chart_kind {
        ChartKind::Column => {
            let group_ratio = if n_series == 1 { 0.56 } else { 0.78 };
            let group_w = (slot_w * group_ratio)
                .min(if n_series == 1 {
                    92.0 * st.scale.max(0.25)
                } else {
                    200.0 * st.scale.max(0.25)
                })
                .min(slot_w * 0.92);
            let inner_gap = if n_series > 1 && group_w / n_series as f32 >= 3.0 * st.scale {
                (group_w / n_series as f32 * 0.14).clamp(0.5 * min_s, 3.5 * max_s)
            } else {
                0.0
            };
            let total_gaps = inner_gap * n_series.saturating_sub(1) as f32;
            let bar_w = ((group_w - total_gaps) / n_series as f32).max(0.0);
            let used_group_w = bar_w * n_series as f32 + total_gaps;
            let can_label_bars = st.show_value_labels && bar_w >= st.value_size * 0.65;

            for cat in 0..n_cats {
                let cx = cat_center_x(cat);
                let g_left = cx - used_group_w * 0.5;
                for s_idx in 0..n_series {
                    let Some(s) = chart.series.get(s_idx) else {
                        continue;
                    };
                    let Some(Some(val)) = s.values.get(cat) else {
                        continue;
                    };
                    if !val.is_finite() {
                        continue;
                    }
                    let Some(t_val) = axis.normalize(*val) else {
                        continue;
                    };
                    let y_val = y_of_t(t_val);
                    let visual_s = if chart.rtl {
                        n_series.saturating_sub(1).saturating_sub(s_idx)
                    } else {
                        s_idx
                    };
                    let bx = g_left + visual_s as f32 * (bar_w + inner_gap);
                    let (top, bottom) = if y_val <= zero_y {
                        (y_val, zero_y)
                    } else {
                        (zero_y, y_val)
                    };
                    let raw_bar = Rect::from_min_max(pos2(bx, top), pos2(bx + bar_w, bottom));
                    let bar = raw_bar.intersect(plot_rect);
                    let draw_w = bar.width().max(0.0);
                    if bar.is_positive() {
                        draw_bar_rect(
                            painter,
                            bar,
                            false,
                            *val >= 0.0,
                            chart.rtl,
                            raw_bar == bar,
                            s.color,
                            st.raw_backdrop,
                            s_idx,
                            chart.patterns,
                            st.scale,
                            st.dimmed,
                            st.opacity,
                        );
                    }
                    let is_zero_val = *val == 0.0;
                    if can_label_bars && (bar.is_positive() || is_zero_val) {
                        let anchor_cx = bx + bar_w * 0.5;
                        let anchor_top = if is_zero_val { zero_y } else { bar.top() };
                        let anchor_bottom = if is_zero_val { zero_y } else { bar.bottom() };
                        let approx_h = st.value_size;
                        let approx_y = if *val >= 0.0 {
                            anchor_top - approx_h - 3.0 * st.scale
                        } else {
                            anchor_bottom + 3.0 * st.scale
                        };
                        let approx_rect = Rect::from_min_size(
                            pos2(anchor_cx - st.value_size * 0.4, approx_y),
                            vec2(st.value_size * 0.8, approx_h),
                        );
                        let can_try_inside = !is_zero_val
                            && bar.height() >= st.value_size + 6.0 * min_s
                            && draw_w >= st.value_size + 6.0 * min_s
                            && (approx_rect.top() < plot_rect.top() - st.value_size * 1.4
                                || approx_rect.bottom() > plot_rect.bottom() + st.value_size * 1.4);
                        if !can_try_inside
                            && guard
                                .placed
                                .iter()
                                .any(|r| r.intersects(approx_rect.expand(guard.pad)))
                        {
                            continue;
                        }
                        let txt = fmt_val(chart, *val);
                        let g = shape_number_text(
                            painter,
                            &txt,
                            chart.prefix.as_deref(),
                            chart.suffix.as_deref(),
                            val_font.clone(),
                            Color32::PLACEHOLDER,
                            chart.rtl,
                        );
                        let outside_y = if *val >= 0.0 {
                            anchor_top - g.size().y - 3.0 * st.scale
                        } else {
                            anchor_bottom + 3.0 * st.scale
                        };
                        let outside_rect = Rect::from_min_size(
                            pos2(anchor_cx - g.size().x * 0.5, outside_y),
                            g.size(),
                        );
                        if !is_zero_val
                            && bar.height() >= g.size().y + 6.0 * min_s
                            && bar.width() >= g.size().x + 6.0 * min_s
                            && (outside_rect.top() < plot_rect.top() - st.value_size * 1.4
                                || outside_rect.bottom() > plot_rect.bottom() + st.value_size * 1.4)
                        {
                            let ink = apply_dim(
                                best_contrast_ink(s.color, st.raw_backdrop),
                                st.dimmed,
                                st.opacity,
                            );
                            let inside_pos = pos2(
                                bar.center().x - g.size().x * 0.5,
                                bar.center().y - g.size().y * 0.5,
                            );
                            if guard.try_place(Rect::from_min_size(inside_pos, g.size())) {
                                painter.galley(inside_pos, g, ink);
                            }
                        } else if guard.try_place(outside_rect) {
                            painter.galley(outside_rect.min, g, st.text_color);
                        }
                    }
                }
            }
        }
        ChartKind::ColumnStacked => {
            let bar_w = (slot_w * 0.62)
                .min(96.0 * st.scale.max(0.25))
                .min(slot_w * 0.92)
                .max(0.0);
            let can_label_bars = st.show_value_labels && bar_w >= st.value_size * 1.1;
            for cat in 0..n_cats {
                let cx = cat_center_x(cat);
                let bx = cx - bar_w * 0.5;
                let mut pos_acc = 0.0_f64;
                let mut neg_acc = 0.0_f64;
                for (s_idx, s) in chart.series.iter().take(n_series).enumerate() {
                    let Some(Some(val)) = s.values.get(cat) else {
                        continue;
                    };
                    if !val.is_finite() || *val == 0.0 {
                        continue;
                    }
                    let (v0, v1) = if *val > 0.0 {
                        let start = pos_acc;
                        let end = start + *val;
                        if !end.is_finite() {
                            continue;
                        }
                        pos_acc = end;
                        (start, end)
                    } else {
                        let start = neg_acc;
                        let end = start + *val;
                        if !end.is_finite() {
                            continue;
                        }
                        neg_acc = end;
                        (end, start)
                    };
                    let (Some(t0), Some(t1)) = (axis.normalize(v0), axis.normalize(v1)) else {
                        continue;
                    };
                    let top = y_of_t(t1);
                    let bottom = y_of_t(t0);
                    let seg = Rect::from_min_max(pos2(bx, top), pos2(bx + bar_w, bottom))
                        .intersect(plot_rect);
                    draw_bar_rect(
                        painter,
                        seg,
                        false,
                        *val > 0.0,
                        chart.rtl,
                        false,
                        s.color,
                        st.raw_backdrop,
                        s_idx,
                        chart.patterns,
                        st.scale,
                        st.dimmed,
                        st.opacity,
                    );
                    if can_label_bars && seg.height() >= st.value_size + 3.0 * min_s {
                        let txt = fmt_val(chart, *val);
                        let ink = apply_dim(
                            best_contrast_ink(s.color, st.raw_backdrop),
                            st.dimmed,
                            st.opacity,
                        );
                        let g = shape_number_text(
                            painter,
                            &txt,
                            chart.prefix.as_deref(),
                            chart.suffix.as_deref(),
                            val_font.clone(),
                            ink,
                            chart.rtl,
                        );
                        if seg.height() >= g.size().y + 3.0 * min_s
                            && seg.width() >= g.size().x + 5.0 * min_s
                        {
                            let pos = pos2(
                                seg.center().x - g.size().x * 0.5,
                                seg.center().y - g.size().y * 0.5,
                            );
                            if guard.try_place(Rect::from_min_size(pos, g.size())) {
                                painter.galley(pos, g, ink);
                            }
                        }
                    }
                }
            }
        }
        ChartKind::Line => {
            let line_w = (2.5 * st.scale).clamp(1.25 * min_s, 4.0 * max_s);
            let base_marker_r = (4.2 * st.scale).clamp(2.5 * min_s, 6.5 * max_s);
            let marker_r = if n_cats > 28 {
                (slot_w * 0.28).min(base_marker_r)
            } else {
                base_marker_r
            };
            let show_all_markers = marker_r >= 2.0 * min_s || n_cats <= 24;
            let plot_left_f = f64::from(plot_rect.left());
            let plot_right_f = f64::from(plot_rect.right());
            let plot_bottom_f = f64::from(plot_rect.bottom());
            let plot_height_f = f64::from(plot_rect.height());
            let slot_w_f = f64::from(slot_w);
            let cat_x_f = |cat: usize| -> f64 {
                let local = (cat as f64 + 0.5) * slot_w_f;
                if chart.rtl {
                    plot_right_f - local
                } else {
                    plot_left_f + local
                }
            };
            let y_of_t_f = |t: f64| -> f64 { plot_bottom_f - t * plot_height_f };
            let can_label_lines = st.show_value_labels && slot_w >= st.value_size * 0.9;

            for (s_idx, s) in chart.series.iter().take(n_series).enumerate() {
                let stroke_color = apply_dim(s.color, st.dimmed, st.opacity);
                let line_stroke = Stroke::new(line_w, stroke_color);
                let mut prev: Option<(f64, f64)> = None;
                let mut valid_flags = vec![false; n_cats];
                for (cat, flag) in valid_flags.iter_mut().enumerate() {
                    *flag = matches!(s.values.get(cat), Some(Some(v)) if v.is_finite());
                }

                // Draw segments clipped in f64 before converting to screen Pos2, breaking across None gaps.
                for cat in 0..n_cats {
                    let Some(Some(val)) = s.values.get(cat) else {
                        prev = None;
                        continue;
                    };
                    if !val.is_finite() {
                        prev = None;
                        continue;
                    }
                    let Some(t_val) = axis.normalize_unclamped(sanitize_subnormal(*val)) else {
                        prev = None;
                        continue;
                    };
                    let cur = (cat_x_f(cat), t_val);
                    if let Some(p0) = prev
                        && let Some(((cx0, cy0), (cx1, cy1))) = clip_segment_y_f64(p0, cur)
                    {
                        let a = pos2(cx0 as f32, y_of_t_f(cy0) as f32);
                        let b = pos2(cx1 as f32, y_of_t_f(cy1) as f32);
                        if a.x.is_finite() && a.y.is_finite() && b.x.is_finite() && b.y.is_finite()
                        {
                            painter.line_segment([a, b], line_stroke);
                        }
                    }
                    prev = Some(cur);
                }

                // Draw distinct markers and optional value labels over lines.
                for cat in 0..n_cats {
                    let Some(Some(val)) = s.values.get(cat) else {
                        continue;
                    };
                    if !val.is_finite() {
                        continue;
                    }
                    let Some(t_val) = axis.normalize_unclamped(sanitize_subnormal(*val)) else {
                        continue;
                    };
                    if !(-0.01..=1.01).contains(&t_val) {
                        continue;
                    }
                    let pt = pos2(cat_x_f(cat) as f32, y_of_t_f(t_val) as f32);
                    if !pt.x.is_finite()
                        || !pt.y.is_finite()
                        || !plot_rect.expand(1.0 * max_s).contains(pt)
                    {
                        continue;
                    }
                    let isolated = (cat == 0
                        || !valid_flags.get(cat - 1).copied().unwrap_or(false))
                        && !valid_flags.get(cat + 1).copied().unwrap_or(false);
                    if show_all_markers || isolated {
                        let r = if isolated { base_marker_r } else { marker_r };
                        paint_line_marker(
                            painter,
                            pt,
                            r,
                            s_idx,
                            stroke_color,
                            st.backdrop,
                            st.scale,
                        );
                    }
                    if can_label_lines {
                        let approx_y = pt.y - marker_r - st.value_size - 3.0 * st.scale;
                        let approx_ly = if approx_y < plot_rect.top() - st.value_size {
                            pt.y + marker_r + 3.0 * st.scale
                        } else {
                            approx_y
                        };
                        let approx_r = Rect::from_min_size(
                            pos2(pt.x - st.value_size * 0.4, approx_ly),
                            vec2(st.value_size * 0.8, st.value_size),
                        );
                        if guard
                            .placed
                            .iter()
                            .any(|p| p.intersects(approx_r.expand(guard.pad)))
                        {
                            continue;
                        }
                        let txt = fmt_val(chart, *val);
                        let g = shape_number_text(
                            painter,
                            &txt,
                            chart.prefix.as_deref(),
                            chart.suffix.as_deref(),
                            val_font.clone(),
                            st.text_color,
                            chart.rtl,
                        );
                        let y_above = pt.y - marker_r - g.size().y - 3.0 * st.scale;
                        let ly = if y_above < plot_rect.top() - st.value_size {
                            pt.y + marker_r + 3.0 * st.scale
                        } else {
                            y_above
                        };
                        let r = Rect::from_min_size(pos2(pt.x - g.size().x * 0.5, ly), g.size());
                        if guard.try_place(r) {
                            painter.galley(r.min, g, st.text_color);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

#[allow(clippy::too_many_arguments, clippy::cognitive_complexity)]
fn paint_horizontal_bars(
    painter: &Painter,
    mut area: Rect,
    chart: &ResolvedChart,
    st: &ChartStyle,
) {
    let min_s = st.scale.min(1.0);
    let max_s = st.scale.max(1.0);
    let n_cats = chart.categories.len().min(CHART_MAX_CATEGORIES);
    let n_series = chart.series.len().min(CHART_MAX_SERIES);
    let axis = compute_axis_scale(
        chart.chart_kind,
        &chart.series,
        n_cats,
        chart.number_format,
        chart.min,
        chart.max,
    );
    let label_font = chart_font_id(painter, chart, false, st.label_size);
    let val_font = chart_font_id(painter, chart, true, st.value_size);
    let axis_title_font = chart_font_id(painter, chart, true, st.axis_title_size);

    let title_gap = (st.axis_title_size * 0.45).clamp(3.0 * min_s, 8.0 * max_s);
    // Category axis title (left in LTR, right in RTL).
    let cat_title_galley = if st.show_axis_titles {
        chart
            .category_axis_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                fit_single_line(
                    painter,
                    s.trim(),
                    &axis_title_font,
                    st.muted_text,
                    area.height() * 0.85,
                    chart.rtl,
                )
            })
    } else {
        None
    };
    let cat_title_strip = cat_title_galley
        .as_ref()
        .map_or(0.0, |g| g.size().y + title_gap);

    // Value axis title at bottom.
    let val_title_galley = if st.show_axis_titles {
        chart
            .value_axis_title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|s| {
                fit_single_line(
                    painter,
                    s.trim(),
                    &axis_title_font,
                    st.muted_text,
                    area.width() * 0.9,
                    chart.rtl,
                )
            })
    } else {
        None
    };
    if let Some(ref g) = val_title_galley {
        area.max.y = (area.max.y - g.size().y - title_gap).max(area.min.y);
    }

    // Reserve bottom tick labels height before computing vertical slot height and category stride.
    let tick_gap = (st.label_size * 0.5).clamp(3.0 * min_s, 8.0 * max_s);
    let tick_h = if st.show_tick_labels {
        st.label_size * 1.25 + tick_gap
    } else {
        0.0
    };
    let plot_top = area.top() + 2.0 * min_s;
    let plot_bottom = (area.bottom() - tick_h).max(plot_top + 8.0 * min_s);
    let slot_h = if n_cats > 0 {
        (plot_bottom - plot_top) / n_cats as f32
    } else {
        plot_bottom - plot_top
    };
    let cat_stride = label_stride(n_cats, slot_h, st.label_size * 1.35);

    // Reserve category label gutter, shaping only the categories that will actually be drawn.
    let cat_gap = (st.label_size * 0.6).clamp(4.0 * min_s, 10.0 * max_s);
    let max_cat_w = (area.width() * 0.28).max(36.0 * min_s);
    let mut cat_galleys: Vec<(usize, std::sync::Arc<egui::Galley>)> = Vec::new();
    let mut widest_cat = 0.0_f32;
    if st.show_tick_labels && n_cats > 0 {
        for cat in (0..n_cats).step_by(cat_stride) {
            let Some(c) = chart.categories.get(cat) else {
                continue;
            };
            let g = fit_single_line(painter, c, &label_font, st.muted_text, max_cat_w, chart.rtl);
            widest_cat = widest_cat.max(g.size().x);
            cat_galleys.push((cat, g));
        }
    }
    let cat_gutter = if st.show_tick_labels && n_cats > 0 {
        (widest_cat + cat_gap).min(max_cat_w + cat_gap)
    } else {
        0.0
    };

    // Measure actual widest positive/negative value labels for outside tip padding.
    let mut widest_pos_lbl = 0.0_f32;
    let mut widest_neg_lbl = 0.0_f32;
    if st.show_value_labels && chart.chart_kind == ChartKind::Bar {
        let mut longest_pos: Option<(usize, String)> = None;
        let mut longest_neg: Option<(usize, String)> = None;
        for s in chart.series.iter().take(n_series) {
            for v in s.values.iter().take(n_cats).flatten() {
                if !v.is_finite() {
                    continue;
                }
                let txt = fmt_val(chart, *v);
                let len = txt.chars().count();
                if *v >= 0.0 {
                    if longest_pos.as_ref().is_none_or(|(best, _)| len > *best) {
                        longest_pos = Some((len, txt));
                    }
                } else if longest_neg.as_ref().is_none_or(|(best, _)| len > *best) {
                    longest_neg = Some((len, txt));
                }
            }
        }
        if let Some((_, txt)) = longest_pos {
            widest_pos_lbl = shape_number_text(
                painter,
                &txt,
                chart.prefix.as_deref(),
                chart.suffix.as_deref(),
                val_font.clone(),
                st.text_color,
                chart.rtl,
            )
            .size()
            .x + 6.0 * st.scale;
        }
        if let Some((_, txt)) = longest_neg {
            widest_neg_lbl = shape_number_text(
                painter,
                &txt,
                chart.prefix.as_deref(),
                chart.suffix.as_deref(),
                val_font.clone(),
                st.text_color,
                chart.rtl,
            )
            .size()
            .x + 6.0 * st.scale;
        }
    }

    let tip_pad = if st.show_value_labels && chart.chart_kind == ChartKind::Bar {
        widest_pos_lbl.min(area.width() * 0.26)
    } else if st.show_tick_labels {
        (st.label_size * 1.2).clamp(6.0 * min_s, 18.0 * max_s)
    } else {
        2.0 * min_s
    };
    let neg_pad = if st.show_value_labels && chart.chart_kind == ChartKind::Bar && axis.min < 0.0 {
        widest_neg_lbl.min(area.width() * 0.22)
    } else {
        0.0
    };

    let (plot_left, plot_right) = if chart.rtl {
        (
            area.left() + tip_pad,
            (area.right() - cat_gutter - cat_title_strip - neg_pad)
                .max(area.left() + tip_pad + 8.0 * min_s),
        )
    } else {
        (
            area.left() + cat_gutter + cat_title_strip + neg_pad,
            (area.right() - tip_pad)
                .max(area.left() + cat_gutter + cat_title_strip + neg_pad + 8.0 * min_s),
        )
    };
    let plot_rect = Rect::from_min_max(pos2(plot_left, plot_top), pos2(plot_right, plot_bottom));
    if !plot_rect.is_positive() {
        return;
    }

    let x_of_t = |t: f64| -> f32 {
        if chart.rtl {
            plot_rect.right() - t as f32 * plot_rect.width()
        } else {
            plot_rect.left() + t as f32 * plot_rect.width()
        }
    };
    let zero_x = x_of_t(axis.zero_t());

    if let Some(g) = cat_title_galley {
        let cx = if chart.rtl {
            area.right() - g.size().y * 0.5
        } else {
            area.left() + g.size().y * 0.5
        };
        let angle = if chart.rtl { 90.0 } else { -90.0 };
        paint_rotated_text(
            painter,
            g,
            pos2(cx, plot_rect.center().y),
            angle,
            st.muted_text,
        );
    }
    if let Some(g) = val_title_galley {
        let pos = pos2(
            plot_rect.center().x - g.size().x * 0.5,
            area.bottom() + title_gap,
        );
        painter.galley(pos, g, st.muted_text);
    }

    // Vertical gridlines and X-axis tick labels.
    let mut last_tick_rect: Option<Rect> = None;
    for &tick_val in &axis.ticks {
        let Some(t) = axis.normalize(tick_val) else {
            continue;
        };
        let x = x_of_t(t);
        if !x.is_finite() {
            continue;
        }
        let is_zero = tick_val == 0.0;
        let line_stroke = if is_zero {
            Stroke::new(
                if axis.crosses_zero() {
                    (1.5 * st.scale).clamp(1.0 * min_s, 2.5 * max_s)
                } else {
                    (1.2 * st.scale).clamp(0.8 * min_s, 2.0 * max_s)
                },
                if axis.crosses_zero() {
                    st.zero_axis_color
                } else {
                    st.axis_color
                },
            )
        } else {
            Stroke::new(
                (1.0 * st.scale).clamp(0.6 * min_s, 1.4 * max_s),
                st.grid_color,
            )
        };
        painter.line_segment(
            [pos2(x, plot_rect.top()), pos2(x, plot_rect.bottom())],
            line_stroke,
        );

        if st.show_tick_labels {
            let g = shape_number_text(
                painter,
                &fmt_tick(chart, &axis, tick_val),
                chart.prefix.as_deref(),
                chart.suffix.as_deref(),
                label_font.clone(),
                st.muted_text,
                chart.rtl,
            );
            let pos = pos2(x - g.size().x * 0.5, plot_rect.bottom() + tick_gap);
            let r = Rect::from_min_size(pos, g.size()).expand2(vec2(4.0 * min_s, 0.0));
            if last_tick_rect.is_none_or(|prev| !prev.intersects(r)) {
                painter.galley(pos, g, st.muted_text);
                last_tick_rect = Some(r);
            }
        }
    }

    if axis.crosses_zero() && !axis.ticks.contains(&0.0) {
        painter.line_segment(
            [
                pos2(zero_x, plot_rect.top()),
                pos2(zero_x, plot_rect.bottom()),
            ],
            Stroke::new(
                (1.5 * st.scale).clamp(1.0 * min_s, 2.5 * max_s),
                st.zero_axis_color,
            ),
        );
    }

    if n_cats == 0 {
        return;
    }

    if st.show_tick_labels {
        for (cat, g) in cat_galleys {
            let cy = plot_rect.top() + (cat as f32 + 0.5) * slot_h;
            let x = if chart.rtl {
                plot_rect.right() + neg_pad + cat_gap
            } else {
                plot_rect.left() - neg_pad - cat_gap - g.size().x
            };
            painter.galley(pos2(x, cy - g.size().y * 0.5), g, st.muted_text);
        }
    }

    if n_series == 0 {
        return;
    }

    let mut guard = LabelGuard::new((1.5 * st.scale).clamp(1.0 * min_s, 3.0 * max_s));
    let label_left_bound = if chart.rtl {
        area.left()
    } else {
        plot_rect.left() - neg_pad
    };
    let label_right_bound = if chart.rtl {
        plot_rect.right() + neg_pad
    } else {
        area.right()
    };

    match chart.chart_kind {
        ChartKind::Bar => {
            let group_ratio = if n_series == 1 { 0.58 } else { 0.78 };
            let group_h = (slot_h * group_ratio)
                .min(if n_series == 1 {
                    72.0 * st.scale.max(0.25)
                } else {
                    160.0 * st.scale.max(0.25)
                })
                .min(slot_h * 0.92);
            let inner_gap = if n_series > 1 && group_h / n_series as f32 >= 3.0 * st.scale {
                (group_h / n_series as f32 * 0.14).clamp(0.5 * min_s, 3.0 * max_s)
            } else {
                0.0
            };
            let total_gaps = inner_gap * n_series.saturating_sub(1) as f32;
            let bar_h = ((group_h - total_gaps) / n_series as f32).max(0.0);
            let used_group_h = bar_h * n_series as f32 + total_gaps;
            let can_label_bars = st.show_value_labels && bar_h >= st.value_size * 0.65;

            for cat in 0..n_cats {
                let cy = plot_rect.top() + (cat as f32 + 0.5) * slot_h;
                let g_top = cy - used_group_h * 0.5;
                for (s_idx, s) in chart.series.iter().take(n_series).enumerate() {
                    let Some(Some(val)) = s.values.get(cat) else {
                        continue;
                    };
                    if !val.is_finite() {
                        continue;
                    }
                    let Some(t_val) = axis.normalize(*val) else {
                        continue;
                    };
                    let x_val = x_of_t(t_val);
                    let by = g_top + s_idx as f32 * (bar_h + inner_gap);
                    let (left, right) = if x_val >= zero_x {
                        (zero_x, x_val)
                    } else {
                        (x_val, zero_x)
                    };
                    let raw_bar = Rect::from_min_max(pos2(left, by), pos2(right, by + bar_h));
                    let bar = raw_bar.intersect(plot_rect);
                    if bar.is_positive() {
                        draw_bar_rect(
                            painter,
                            bar,
                            true,
                            *val >= 0.0,
                            chart.rtl,
                            raw_bar == bar,
                            s.color,
                            st.raw_backdrop,
                            s_idx,
                            chart.patterns,
                            st.scale,
                            st.dimmed,
                            st.opacity,
                        );
                    }
                    let is_zero_val = *val == 0.0;
                    if can_label_bars && (bar.is_positive() || is_zero_val) {
                        let goes_right = (*val >= 0.0) != chart.rtl;
                        let anchor_cy = by + bar_h * 0.5;
                        let anchor_left = if is_zero_val { zero_x } else { bar.left() };
                        let anchor_right = if is_zero_val { zero_x } else { bar.right() };
                        let approx_x = if goes_right {
                            anchor_right + 4.0 * st.scale
                        } else {
                            anchor_left - st.value_size * 0.8 - 4.0 * st.scale
                        };
                        let approx_r = Rect::from_min_size(
                            pos2(approx_x, anchor_cy - st.value_size * 0.5),
                            vec2(st.value_size * 0.8, st.value_size),
                        );
                        let can_try_inside = !is_zero_val && bar.width() >= st.value_size * 1.4;
                        if !can_try_inside
                            && guard
                                .placed
                                .iter()
                                .any(|p| p.intersects(approx_r.expand(guard.pad)))
                        {
                            continue;
                        }
                        let txt = fmt_val(chart, *val);
                        let g = shape_number_text(
                            painter,
                            &txt,
                            chart.prefix.as_deref(),
                            chart.suffix.as_deref(),
                            val_font.clone(),
                            Color32::PLACEHOLDER,
                            chart.rtl,
                        );
                        let lx = if goes_right {
                            anchor_right + 4.0 * st.scale
                        } else {
                            anchor_left - g.size().x - 4.0 * st.scale
                        };
                        let r =
                            Rect::from_min_size(pos2(lx, anchor_cy - g.size().y * 0.5), g.size());
                        let outside_fits = r.left() >= label_left_bound - 1.0
                            && r.right() <= label_right_bound + 1.0;
                        if !outside_fits
                            && !is_zero_val
                            && bar.width() >= g.size().x + 6.0 * min_s
                            && bar.height() >= g.size().y + 2.0 * min_s
                        {
                            let ink = apply_dim(
                                best_contrast_ink(s.color, st.raw_backdrop),
                                st.dimmed,
                                st.opacity,
                            );
                            let inside_pos = pos2(
                                bar.center().x - g.size().x * 0.5,
                                bar.center().y - g.size().y * 0.5,
                            );
                            if guard.try_place(Rect::from_min_size(inside_pos, g.size())) {
                                painter.galley(inside_pos, g, ink);
                            }
                        } else if outside_fits && guard.try_place(r) {
                            painter.galley(r.min, g, st.text_color);
                        }
                    }
                }
            }
        }
        ChartKind::BarStacked => {
            let bar_h = (slot_h * 0.62)
                .min(76.0 * st.scale.max(0.25))
                .min(slot_h * 0.92)
                .max(0.0);
            let can_label_bars = st.show_value_labels && bar_h >= st.value_size * 0.9;
            for cat in 0..n_cats {
                let cy = plot_rect.top() + (cat as f32 + 0.5) * slot_h;
                let by = cy - bar_h * 0.5;
                let mut pos_acc = 0.0_f64;
                let mut neg_acc = 0.0_f64;
                for (s_idx, s) in chart.series.iter().take(n_series).enumerate() {
                    let Some(Some(val)) = s.values.get(cat) else {
                        continue;
                    };
                    if !val.is_finite() || *val == 0.0 {
                        continue;
                    }
                    let (v0, v1) = if *val > 0.0 {
                        let start = pos_acc;
                        let end = start + *val;
                        if !end.is_finite() {
                            continue;
                        }
                        pos_acc = end;
                        (start, end)
                    } else {
                        let start = neg_acc;
                        let end = start + *val;
                        if !end.is_finite() {
                            continue;
                        }
                        neg_acc = end;
                        (end, start)
                    };
                    let (Some(t0), Some(t1)) = (axis.normalize(v0), axis.normalize(v1)) else {
                        continue;
                    };
                    let xa = x_of_t(t0);
                    let xb = x_of_t(t1);
                    let seg =
                        Rect::from_min_max(pos2(xa.min(xb), by), pos2(xa.max(xb), by + bar_h))
                            .intersect(plot_rect);
                    draw_bar_rect(
                        painter,
                        seg,
                        true,
                        *val > 0.0,
                        chart.rtl,
                        false,
                        s.color,
                        st.raw_backdrop,
                        s_idx,
                        chart.patterns,
                        st.scale,
                        st.dimmed,
                        st.opacity,
                    );
                    if can_label_bars && seg.width() >= st.value_size * 1.2 {
                        let txt = fmt_val(chart, *val);
                        let ink = apply_dim(
                            best_contrast_ink(s.color, st.raw_backdrop),
                            st.dimmed,
                            st.opacity,
                        );
                        let g = shape_number_text(
                            painter,
                            &txt,
                            chart.prefix.as_deref(),
                            chart.suffix.as_deref(),
                            val_font.clone(),
                            ink,
                            chart.rtl,
                        );
                        if seg.width() >= g.size().x + 6.0 * min_s
                            && seg.height() >= g.size().y + 2.0 * min_s
                        {
                            let pos = pos2(
                                seg.center().x - g.size().x * 0.5,
                                seg.center().y - g.size().y * 0.5,
                            );
                            if guard.try_place(Rect::from_min_size(pos, g.size())) {
                                painter.galley(pos, g, ink);
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn pie_slice_mesh(
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_angle: f32,
    end_angle: f32,
    color: Color32,
) -> Mesh {
    let mut mesh = Mesh::default();
    let sweep = (end_angle - start_angle).abs();
    let steps = ((sweep / 0.045).ceil() as usize).clamp(3, 180);
    if inner_r <= 0.5 {
        mesh.vertices.push(Vertex {
            pos: center,
            uv: Pos2::ZERO,
            color,
        });
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = start_angle + (end_angle - start_angle) * t;
            mesh.vertices.push(Vertex {
                pos: pos2(center.x + outer_r * a.cos(), center.y + outer_r * a.sin()),
                uv: Pos2::ZERO,
                color,
            });
        }
        for i in 1..=steps {
            mesh.indices.push(0);
            mesh.indices.push(i as u32);
            mesh.indices.push((i + 1) as u32);
        }
    } else {
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let a = start_angle + (end_angle - start_angle) * t;
            let (sin_a, cos_a) = a.sin_cos();
            mesh.vertices.push(Vertex {
                pos: pos2(center.x + outer_r * cos_a, center.y + outer_r * sin_a),
                uv: Pos2::ZERO,
                color,
            });
            mesh.vertices.push(Vertex {
                pos: pos2(center.x + inner_r * cos_a, center.y + inner_r * sin_a),
                uv: Pos2::ZERO,
                color,
            });
        }
        for i in 0..steps {
            let o0 = (i * 2) as u32;
            let i0 = o0 + 1;
            let o1 = o0 + 2;
            let i1 = o0 + 3;
            mesh.indices.extend_from_slice(&[o0, o1, i0, o1, i1, i0]);
        }
    }
    mesh
}

fn draw_dashed_circle(painter: &Painter, center: Pos2, radius: f32, stroke: Stroke) {
    let segments = 64usize;
    let pts: Vec<Pos2> = (0..segments)
        .map(|i| {
            let a = std::f32::consts::TAU * i as f32 / segments as f32;
            pos2(center.x + radius * a.cos(), center.y + radius * a.sin())
        })
        .collect();
    let outline = crate::compose::ResolvedOutline {
        color: stroke.color,
        width: stroke.width,
        dash: DashStyle::Dash,
        dash_pattern: None,
        join: coursecraft_course::LineJoin::Round,
        miter_limit: Some(4.0),
        cap: coursecraft_course::LineCap::default(),
        gradient: None,
    };
    paint_dashed_polyline(painter, &pts, true, &outline, stroke);
}

#[allow(clippy::cognitive_complexity)]
fn paint_pie_or_doughnut(painter: &Painter, area: Rect, chart: &ResolvedChart, st: &ChartStyle) {
    let min_s = st.scale.min(1.0);
    let max_s = st.scale.max(1.0);
    let is_doughnut = chart.chart_kind == ChartKind::Doughnut;
    let radius = (area.width().min(area.height()) * 0.46).max(0.0);
    if radius < 3.0 * min_s {
        return;
    }
    let center = area.center();
    let inner_r = if is_doughnut {
        radius * PIE_DOUGHNUT_INNER_RATIO
    } else {
        0.0
    };

    let (positive_slices, total_weight) = chart.series.first().map_or_else(
        || (Vec::new(), 0.0),
        |first| {
            let count = chart
                .categories
                .len()
                .max(first.values.len())
                .min(CHART_MAX_CATEGORIES);
            pie_slice_weights(&first.values, count)
        },
    );

    if positive_slices.is_empty() || !total_weight.is_finite() || total_weight <= 0.0 {
        let dash_stroke = Stroke::new(
            (1.5 * st.scale).clamp(1.0 * min_s, 2.5 * max_s),
            st.axis_color,
        );
        draw_dashed_circle(painter, center, radius, dash_stroke);
        if is_doughnut {
            draw_dashed_circle(painter, center, inner_r, dash_stroke);
        }
        if !st.is_tiny && !chart.no_positive_label.trim().is_empty() {
            let font = chart_font_id(painter, chart, false, st.label_size);
            let wrap = (radius * 1.65).max(32.0 * min_s);
            let g = fit_wrapped_lines(
                painter,
                &chart.no_positive_label,
                &font,
                st.muted_text,
                wrap,
                3,
                chart.rtl,
            );
            let pos = pos2(center.x - g.size().x * 0.5, center.y - g.size().y * 0.5);
            painter.galley(pos, g, st.muted_text);
        }
        return;
    }

    let dir = if chart.rtl { -1.0_f32 } else { 1.0_f32 };
    let mut angle = -std::f32::consts::FRAC_PI_2;
    let mut boundaries: Vec<f32> = Vec::with_capacity(positive_slices.len());
    let mut label_specs: Vec<(f32, f32, Color32, f64, f64)> = Vec::new();

    for &(cat_idx, val, weight) in &positive_slices {
        let frac = (weight / total_weight).clamp(0.0, 1.0);
        let sweep = std::f32::consts::TAU * frac as f32 * dir;
        let end_angle = angle + sweep;
        let raw_slice_color = pie_slice_color(chart, cat_idx);
        let slice_color = apply_dim(raw_slice_color, st.dimmed, st.opacity);
        painter.add(egui::Shape::mesh(pie_slice_mesh(
            center,
            inner_r,
            radius,
            angle,
            end_angle,
            slice_color,
        )));
        boundaries.push(angle);
        let mid = angle + sweep * 0.5;
        label_specs.push((mid, sweep.abs(), raw_slice_color, val, weight));
        angle = end_angle;
    }

    // Crisp separator strokes between slices in background colour.
    if positive_slices.len() > 1 {
        let sep_stroke = Stroke::new(
            (1.5 * st.scale).clamp(0.9 * min_s, 2.8 * max_s),
            st.backdrop,
        );
        for b in boundaries {
            let (sin_a, cos_a) = b.sin_cos();
            let p0 = pos2(center.x + inner_r * cos_a, center.y + inner_r * sin_a);
            let p1 = pos2(center.x + radius * cos_a, center.y + radius * sin_a);
            painter.line_segment([p0, p1], sep_stroke);
        }
    }

    // Direct labels carry meaning without colour alone; draw only where they fit without overlapping.
    let labels = chart.slice_labels;
    let show_direct_labels =
        labels != ChartSliceLabels::None && !st.is_tiny && radius >= 34.0 * st.scale;
    if show_direct_labels {
        let ring_thickness = if is_doughnut {
            radius - inner_r
        } else {
            radius
        };
        let single_full_pie = positive_slices.len() == 1 && !is_doughnut;
        let label_r = if single_full_pie {
            0.0
        } else if is_doughnut {
            (inner_r + radius) * 0.5
        } else {
            radius * 0.62
        };
        let dl_size = if is_doughnut {
            st.value_size.min(ring_thickness * 0.34).max(1.0)
        } else {
            st.value_size
        };
        let val_font = chart_font_id(painter, chart, true, dl_size);
        let mut guard = LabelGuard::new((1.5 * st.scale).clamp(1.0 * min_s, 3.0 * max_s));
        let line_gap = (dl_size * 0.12).max(1.0 * min_s);

        for (mid, abs_sweep, raw_slice_color, val, weight) in label_specs {
            if abs_sweep < PIE_MIN_LABEL_ANGLE_RAD {
                continue;
            }
            let max_w = if single_full_pie {
                radius * 1.6
            } else {
                let chord =
                    2.0 * label_r * (abs_sweep * 0.5).min(std::f32::consts::FRAC_PI_2).sin();
                let ring_cap = if is_doughnut {
                    ring_thickness * 1.35
                } else {
                    radius * 1.15
                };
                (chord * 0.92).min(ring_cap)
            };
            let max_h = if is_doughnut {
                ring_thickness * 0.92
            } else if single_full_pie {
                radius * 1.4
            } else {
                radius * 0.85
            };
            if max_w < dl_size * 1.4 || max_h < dl_size * 0.9 {
                continue;
            }

            let ink = apply_dim(
                best_contrast_ink(raw_slice_color, st.raw_backdrop),
                st.dimmed,
                st.opacity,
            );
            let p_str = format_chart_share_in(weight, total_weight, chart.number_marks);
            let candidate_sets: Vec<Vec<(String, bool)>> = if labels.has_value() {
                let v_str = fmt_val(chart, val);
                if !labels.has_percent() {
                    vec![vec![(v_str, true)]]
                } else if v_str == p_str {
                    vec![vec![(p_str, false)]]
                } else {
                    vec![
                        vec![(v_str, true), (p_str.clone(), false)],
                        vec![(p_str, false)],
                    ]
                }
            } else {
                vec![vec![(p_str, false)]]
            };

            let (sin_m, cos_m) = mid.sin_cos();
            let lc = pos2(center.x + label_r * cos_m, center.y + label_r * sin_m);
            for lines in candidate_sets {
                let galleys: Vec<_> = lines
                    .iter()
                    .map(|(line, use_affixes)| {
                        let (pfx, sfx) = if *use_affixes {
                            (chart.prefix.as_deref(), chart.suffix.as_deref())
                        } else {
                            (None, None)
                        };
                        shape_number_text(painter, line, pfx, sfx, val_font.clone(), ink, chart.rtl)
                    })
                    .collect();
                let total_w = galleys.iter().map(|g| g.size().x).fold(0.0_f32, f32::max);
                let total_h: f32 = galleys.iter().map(|g| g.size().y).sum::<f32>()
                    + line_gap * galleys.len().saturating_sub(1) as f32;
                if total_w > max_w || total_h > max_h {
                    continue;
                }
                let block = Rect::from_center_size(lc, vec2(total_w, total_h));
                let corners_in_ring = [
                    block.left_top(),
                    block.right_top(),
                    block.left_bottom(),
                    block.right_bottom(),
                ]
                .into_iter()
                .all(|p| {
                    let d = (p - center).length();
                    d <= radius * 0.99 && (!is_doughnut || d >= inner_r * 0.98)
                });
                if !corners_in_ring || !guard.try_place(block) {
                    continue;
                }
                let mut y = lc.y - total_h * 0.5;
                for g in galleys {
                    let h = g.size().y;
                    let pos = pos2(lc.x - g.size().x * 0.5, y);
                    painter.galley(pos, g, ink);
                    y += h + line_gap;
                }
                break;
            }
        }
    }
}
