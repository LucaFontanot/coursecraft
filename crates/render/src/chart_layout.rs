//! Where everything in a chart goes: axis steps, bars, lines, slices, legend and
//! labels, as pure geometry. `paint::chart` draws the result.
//!
//! All sizes are screen points. Text is measured by the caller, so the geometry
//! can be tested without fonts.

use coursecraft_course::{
    CHART_LEGEND_COLUMNS, CHART_LEGEND_SHARE, CHART_LEGEND_SIZES, CHART_MAX_CATEGORIES,
    CHART_MAX_SERIES, Chart, ChartLabels, ChartLegend, ChartType, format_chart_number,
    format_chart_share, format_with_decimals,
};
use egui::{Pos2, Rect, Vec2, pos2, vec2};

/// Measures one line of text at a font size, regular or bold.
pub type Measure<'a> = &'a dyn Fn(&str, f32, bool) -> Vec2;

/// How much larger than the rest the title is.
const TITLE_SCALE: f32 = 1.25;
/// The share of its slot a group of bars fills.
const GROUP_FILL: f32 = 0.72;

/// A value axis with round steps.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ValueScale {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    /// Decimals the step needs.
    pub decimals: usize,
}

impl ValueScale {
    /// The values the axis names, from `min` to `max`.
    #[must_use]
    pub fn ticks(&self) -> Vec<f64> {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let count = ((self.max - self.min) / self.step).round().clamp(0.0, 24.0) as u32;
        (0..=count)
            .map(|i| {
                let value = self.min + f64::from(i) * self.step;
                // Rounding must not leave 1e-17 where zero belongs.
                if value.abs() < self.step * 1e-6 {
                    0.0
                } else {
                    value
                }
            })
            .collect()
    }

    /// How far along the axis `value` lies, `0..=1`.
    #[must_use]
    pub fn fraction(&self, value: f64) -> f32 {
        let span = self.max - self.min;
        if span <= 0.0 || !span.is_finite() || !value.is_finite() {
            return 0.0;
        }
        #[allow(clippy::cast_possible_truncation)]
        {
            ((value - self.min) / span).clamp(0.0, 1.0) as f32
        }
    }
}

/// An axis over `low..=high` in at most about `most_steps` steps of 1, 2, 2.5 or 5
/// times a power of ten. `with_zero` stretches it to zero.
#[must_use]
pub fn value_scale(low: f64, high: f64, with_zero: bool, most_steps: usize) -> ValueScale {
    let clean = |v: f64| if v.is_finite() { v } else { 0.0 };
    let (mut low, mut high) = (clean(low).min(clean(high)), clean(low).max(clean(high)));
    if with_zero {
        low = low.min(0.0);
        high = high.max(0.0);
    }
    if high - low <= low.abs().max(high.abs()) * 1e-9 || high - low < 1e-100 {
        // One value, or none: from zero to it, or zero to one.
        low = low.min(0.0);
        high = high.max(0.0);
        if high - low < 1e-100 {
            high = 1.0;
        }
    }
    let steps = u32::try_from(most_steps.clamp(1, 12)).unwrap_or(5);
    let raw = (high - low) / f64::from(steps);
    let power = 10f64.powf(raw.log10().floor());
    let nice = [1.0, 2.0, 2.5, 5.0]
        .into_iter()
        .find(|n| n * power >= raw * (1.0 - 1e-9))
        .unwrap_or(10.0);
    let step = nice * power;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let decimals = (-step.log10().floor()).clamp(0.0, 16.0) as usize;
    ValueScale {
        min: (low / step + 1e-9).floor() * step,
        max: (high / step - 1e-9).ceil() * step,
        step,
        decimals: if nice == 2.5 && step < 10.0 {
            decimals.saturating_add(1)
        } else {
            decimals
        },
    }
}

/// The axis of `chart`: bars start at zero, and so do lines unless all their
/// values lie close together.
#[must_use]
pub fn chart_scale(chart: &Chart, most_steps: usize) -> ValueScale {
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    for series in 0..chart.series.len().min(CHART_MAX_SERIES) {
        for category in 0..chart.categories.len().min(CHART_MAX_CATEGORIES) {
            if let Some(value) = chart.value(series, category) {
                low = low.min(value);
                high = high.max(value);
            }
        }
    }
    if low > high {
        return value_scale(0.0, 1.0, true, most_steps);
    }
    let close = high - low < low.abs().max(high.abs()) / 6.0;
    value_scale(
        low,
        high,
        chart.chart != ChartType::Line || !close,
        most_steps,
    )
}

/// One line of text, placed by its top left corner.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartText {
    pub text: String,
    pub rect: Rect,
    pub font_size: f32,
    pub bold: bool,
}

/// A straight axis or grid line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartRule {
    pub from: Pos2,
    pub to: Pos2,
    /// The line the bars stand on, rather than a grid line.
    pub baseline: bool,
}

/// One bar. `rect` has no height (or width) for a zero.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartBar {
    pub series: usize,
    pub category: usize,
    pub rect: Rect,
}

/// Points of one series with no gap between them.
#[derive(Debug, Clone, PartialEq)]
pub struct ChartRun {
    pub series: usize,
    pub points: Vec<Pos2>,
}

/// One pie slice, as turns clockwise from the top, `0..=1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartSlice {
    pub category: usize,
    pub from: f32,
    pub to: f32,
}

/// The colour key of one legend entry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartKey {
    /// The series, or the category of a pie.
    pub entry: usize,
    pub rect: Rect,
}

/// A chart placed in its frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartLayout {
    pub texts: Vec<ChartText>,
    pub rules: Vec<ChartRule>,
    pub bars: Vec<ChartBar>,
    pub runs: Vec<ChartRun>,
    pub slices: Vec<ChartSlice>,
    pub keys: Vec<ChartKey>,
    /// The pie's centre and radius; the radius is 0 for the other types.
    pub center: Pos2,
    pub radius: f32,
}

impl ChartLayout {
    fn text(&mut self, text: String, min: Pos2, size: Vec2, font_size: f32, bold: bool) {
        if !text.is_empty() {
            self.texts.push(ChartText {
                text,
                rect: Rect::from_min_size(min, size),
                font_size,
                bold,
            });
        }
    }
}

/// `text` cut with `…` so that it is at most `width` wide. Empty when not even
/// one letter fits.
#[must_use]
pub fn fit_text(
    text: &str,
    width: f32,
    font_size: f32,
    bold: bool,
    measure: Measure<'_>,
) -> String {
    let text = text.trim();
    if text.is_empty() || measure(text, font_size, bold).x <= width {
        return text.to_owned();
    }
    let cuts = crate::text_layout::grapheme_boundaries(text);
    let cut_at = |index: usize| {
        let end = cuts.get(index).copied().unwrap_or(0);
        format!("{}…", text.get(..end).unwrap_or("").trim_end())
    };
    // The longest cut that fits; cut 0 is "…" alone.
    let (mut fits, mut too_long) = (0usize, cuts.len());
    while fits.saturating_add(1) < too_long {
        let middle = fits.midpoint(too_long);
        if measure(&cut_at(middle), font_size, bold).x <= width {
            fits = middle;
        } else {
            too_long = middle;
        }
    }
    if fits == 0 {
        String::new()
    } else {
        cut_at(fits)
    }
}

/// `text` in at most `most_lines` lines no wider than `width`; what is left over
/// ends in `…`.
#[must_use]
pub fn wrap_text(
    text: &str,
    width: f32,
    most_lines: usize,
    font_size: f32,
    measure: Measure<'_>,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut words = text.split_whitespace().peekable();
    while words.peek().is_some() && lines.len() < most_lines {
        let last = lines.len().saturating_add(1) == most_lines;
        let mut line = String::new();
        while let Some(word) = words.peek() {
            let longer = if line.is_empty() {
                (*word).to_owned()
            } else {
                format!("{line} {word}")
            };
            if !line.is_empty() && !last && measure(&longer, font_size, false).x > width {
                break;
            }
            line = longer;
            words.next();
        }
        lines.push(fit_text(&line, width, font_size, false, measure));
    }
    lines.retain(|line| !line.is_empty());
    lines
}

/// Break entries of these widths into rows no wider than `width`. Every row has
/// at least one entry.
#[must_use]
pub fn flow_rows(widths: &[f32], gap: f32, width: f32) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = 0.0;
    for (index, entry) in widths.iter().enumerate() {
        match rows.last_mut() {
            Some(row) if used + gap + entry <= width => {
                row.push(index);
                used += gap + entry;
            }
            _ => {
                rows.push(vec![index]);
                used = *entry;
            }
        }
    }
    rows
}

struct Placer<'a> {
    chart: &'a Chart,
    frame: Rect,
    measure: Measure<'a>,
    decimal_comma: bool,
    /// Font size of everything but the title.
    size: f32,
    line: f32,
    gap: f32,
    out: ChartLayout,
}

/// One entry of the legend: its key and name, or how many entries had no room.
struct LegendCell {
    /// The series or slice; none for `+3`.
    entry: Option<usize>,
    text: String,
    /// The key and the text together.
    width: f32,
}

/// A legend measured at one text size.
struct LegendPlan {
    size: f32,
    key: f32,
    key_gap: f32,
    row_height: f32,
    rows: Vec<Vec<LegendCell>>,
    /// From one column to the next; none when rows flow across the chart.
    stride: Option<f32>,
}

/// Place `chart` in `frame`. `scale` turns slide pixels into screen points.
#[must_use]
pub fn layout_chart(
    chart: &Chart,
    frame: Rect,
    scale: f32,
    decimal_comma: bool,
    measure: Measure<'_>,
) -> ChartLayout {
    if !frame.is_positive() || !frame.is_finite() || !scale.is_finite() || scale <= 0.0 {
        return ChartLayout::default();
    }
    let wanted = if chart.style.size.is_finite() && chart.style.size > 0.0 {
        chart.style.size
    } else {
        coursecraft_course::CHART_DEFAULT_TEXT_SIZE
    };
    // Words never crowd out the data in a small chart.
    let size = (wanted * scale)
        .min(frame.height() * 0.12)
        .min(frame.width() * 0.12);
    let line = measure("0", size, false).y;
    let mut placer = Placer {
        chart,
        frame,
        measure,
        decimal_comma,
        size,
        line,
        gap: size * 0.4,
        out: ChartLayout::default(),
    };
    let area = frame.shrink((8.0 * scale).min(frame.width().min(frame.height()) * 0.05));
    let area = placer.title(area);
    let area = placer.legend(area);
    if area.is_positive() {
        match chart.chart {
            ChartType::Pie => placer.pie(area),
            ChartType::Bar => placer.bars_across(area),
            ChartType::Column | ChartType::Line => placer.upright(area),
        }
    }
    placer.out
}

impl Placer<'_> {
    fn width(&self, text: &str) -> f32 {
        (self.measure)(text, self.size, false).x
    }

    fn title(&mut self, mut area: Rect) -> Rect {
        let size = self.size * TITLE_SCALE;
        let text = fit_text(&self.chart.title, area.width(), size, true, self.measure);
        if text.is_empty() {
            return area;
        }
        let measured = (self.measure)(&text, size, true);
        let min = pos2(area.center().x - measured.x * 0.5, area.top());
        self.out.text(text, min, measured, size, true);
        area.min.y = (area.top() + measured.y + self.gap * 1.5).min(area.bottom());
        area
    }

    /// The legend's entries: every series, or every slice that is drawn.
    fn entries(&self) -> Vec<(usize, &str)> {
        if self.chart.chart == ChartType::Pie {
            self.chart
                .categories
                .iter()
                .enumerate()
                .take(CHART_MAX_CATEGORIES)
                .filter(|(index, _)| self.chart.slice(*index).is_some())
                .map(|(index, name)| (index, name.as_str()))
                .collect()
        } else {
            self.chart
                .series
                .iter()
                .enumerate()
                .take(CHART_MAX_SERIES)
                .map(|(index, series)| (index, series.name.as_str()))
                .collect()
        }
    }

    fn legend(&mut self, mut area: Rect) -> Rect {
        let entries = self.entries();
        let needed = self.chart.chart == ChartType::Pie || entries.len() > 1;
        if self.chart.legend == ChartLegend::None || !needed || entries.is_empty() {
            return area;
        }
        // Smaller text before another column, which cuts names short, and both before
        // leaving anything out.
        let most_columns = if self.chart.legend == ChartLegend::Right {
            CHART_LEGEND_COLUMNS
        } else {
            1
        };
        let Some(plan) = (1..=most_columns)
            .flat_map(|columns| CHART_LEGEND_SIZES.iter().map(move |part| (columns, part)))
            .find_map(|(columns, part)| {
                self.legend_plan(&entries, area, self.size * part, columns, false)
            })
            .or_else(|| {
                let part = CHART_LEGEND_SIZES.last()?;
                self.legend_plan(&entries, area, self.size * part, most_columns, true)
            })
        else {
            return area;
        };
        let size = plan.size;
        let height = f32_of(plan.rows.len()) * plan.row_height;
        let row_width = |row: &[LegendCell]| match plan.stride {
            Some(stride) => stride * f32_of(row.len()) - size,
            None => row.iter().map(|cell| cell.width + size).sum::<f32>() - size,
        };
        let widest = plan
            .rows
            .iter()
            .map(|row| row_width(row))
            .fold(0.0, f32::max);
        let mut y = match self.chart.legend {
            ChartLegend::Bottom => area.bottom() - height,
            ChartLegend::Right => area.center().y - height * 0.5,
            ChartLegend::Top | ChartLegend::None => area.top(),
        };
        for row in &plan.rows {
            let mut x = if plan.stride.is_some() {
                area.right() - widest
            } else {
                area.center().x - row_width(row) * 0.5
            };
            let middle = y + plan.row_height * 0.5;
            for cell in row {
                let mut text_x = x;
                if let Some(entry) = cell.entry {
                    self.out.keys.push(ChartKey {
                        entry,
                        rect: Rect::from_min_size(
                            pos2(x, middle - plan.key * 0.5),
                            vec2(plan.key, plan.key),
                        ),
                    });
                    text_x += plan.key + plan.key_gap;
                }
                let measured = (self.measure)(&cell.text, size, false);
                self.out.text(
                    cell.text.clone(),
                    pos2(text_x, middle - measured.y * 0.5),
                    measured,
                    size,
                    false,
                );
                x += plan.stride.unwrap_or(cell.width + size);
            }
            y += plan.row_height;
        }
        match self.chart.legend {
            ChartLegend::Bottom => area.max.y -= height + self.gap,
            ChartLegend::Right => area.max.x -= widest + self.gap * 2.0,
            ChartLegend::Top | ChartLegend::None => area.min.y += height + self.gap,
        }
        area
    }

    /// The legend at one text size: rows across the chart, or up to `most_columns`
    /// beside it. `None` when it has no room for every entry, unless this is the `last`
    /// try: then what is left over is counted in a final `+3`.
    fn legend_plan(
        &self,
        entries: &[(usize, &str)],
        area: Rect,
        size: f32,
        most_columns: usize,
        last: bool,
    ) -> Option<LegendPlan> {
        let width = |text: &str| (self.measure)(text, size, false).x;
        let key = size * 0.8;
        let key_gap = size * 0.4;
        let row_height = (self.measure)("0", size, false).y.max(key) + size * 0.2;
        let beside = self.chart.legend == ChartLegend::Right;
        let room = if beside {
            area.height()
        } else {
            area.height() * CHART_LEGEND_SHARE
        };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = |count: f32| count.floor().clamp(1.0, 100.0) as usize;
        let most_rows = whole(room / row_height);
        let cell = |(entry, name): &(usize, &str), widest: f32| {
            let room = (widest - key - key_gap).max(0.0);
            let text = fit_text(name, room, size, false, self.measure);
            LegendCell {
                entry: Some(*entry),
                width: key + key_gap + width(&text),
                text,
            }
        };
        let more = |hidden: usize| {
            let text = format!("+{hidden}");
            LegendCell {
                entry: None,
                width: width(&text),
                text,
            }
        };
        let plan = |rows: Vec<Vec<LegendCell>>, stride: Option<f32>| LegendPlan {
            size,
            key,
            key_gap,
            row_height,
            rows,
            stride,
        };

        if beside {
            let widest = area.width() * CHART_LEGEND_SHARE;
            // A column keeps room for its key and about six letters.
            let least = key + key_gap + size * 3.0;
            let allowed = whole((widest + size) / (least + size)).min(most_columns);
            let columns = entries.len().div_ceil(most_rows);
            if columns > allowed && !last {
                return None;
            }
            let columns = columns.min(allowed).max(1);
            let each = (widest - size * f32_of(columns.saturating_sub(1))) / f32_of(columns);
            let capacity = columns.saturating_mul(most_rows);
            let shown = if entries.len() > capacity {
                capacity.saturating_sub(1)
            } else {
                entries.len()
            };
            let mut cells: Vec<LegendCell> =
                entries.iter().take(shown).map(|e| cell(e, each)).collect();
            if shown < entries.len() {
                cells.push(more(entries.len().saturating_sub(shown)));
            }
            let stride = cells.iter().map(|c| c.width).fold(0.0, f32::max) + size;
            let per_column = cells.len().div_ceil(columns).max(1);
            let mut rows: Vec<Vec<LegendCell>> = Vec::new();
            rows.resize_with(per_column.min(cells.len()), Vec::new);
            for (index, cell) in cells.into_iter().enumerate() {
                if let Some(row) = index
                    .checked_rem(per_column)
                    .and_then(|row| rows.get_mut(row))
                {
                    row.push(cell);
                }
            }
            return Some(plan(rows, Some(stride)));
        }

        let cells: Vec<LegendCell> = entries.iter().map(|e| cell(e, area.width())).collect();
        let widths: Vec<f32> = cells.iter().map(|cell| cell.width).collect();
        let counts: Vec<usize> = flow_rows(&widths, size, area.width())
            .iter()
            .map(Vec::len)
            .collect();
        if counts.len() > most_rows && !last {
            return None;
        }
        let mut cells = cells.into_iter();
        let mut rows: Vec<Vec<LegendCell>> = counts
            .iter()
            .take(most_rows)
            .map(|count| cells.by_ref().take(*count).collect())
            .collect();
        let mut hidden = cells.count();
        if hidden > 0
            && let Some(row) = rows.last_mut()
        {
            loop {
                let used: f32 = row.iter().map(|cell| cell.width + size).sum();
                let rest = more(hidden);
                if row.is_empty() || used + rest.width <= area.width() {
                    row.push(rest);
                    break;
                }
                row.pop();
                hidden = hidden.saturating_add(1);
            }
        }
        Some(plan(rows, None))
    }

    fn label(&self, value: f64) -> String {
        if self.chart.labels == ChartLabels::None {
            String::new()
        } else {
            format_chart_number(value, self.decimal_comma)
        }
    }

    /// Room for the value labels, `(widest, whether any value is below zero)`.
    fn label_room(&self) -> Option<(f32, bool)> {
        if self.chart.labels == ChartLabels::None {
            return None;
        }
        let mut widest = 0.0f32;
        let mut below = false;
        for series in 0..self.chart.series.len().min(CHART_MAX_SERIES) {
            for category in 0..self.categories() {
                if let Some(value) = self.chart.value(series, category) {
                    widest = widest.max(self.width(&self.label(value)));
                    below |= value < 0.0;
                }
            }
        }
        Some((widest, below))
    }

    fn categories(&self) -> usize {
        self.chart.categories.len().min(CHART_MAX_CATEGORIES)
    }

    /// Whether words at `rect` stay in the frame and clear of every word so far.
    fn is_clear(&self, rect: Rect) -> bool {
        let core = rect.shrink(0.5);
        self.frame.expand(0.5).contains_rect(rect)
            && !self
                .out
                .texts
                .iter()
                .any(|other| other.rect.shrink(0.5).intersects(core))
    }

    /// Write `text`, unless it would leave the frame or cover another word.
    fn put(&mut self, text: String, rect: Rect) {
        if !text.is_empty() && self.is_clear(rect) {
            self.out.text(text, rect.min, rect.size(), self.size, false);
        }
    }

    /// Columns and lines: categories along the bottom, values up the side.
    fn upright(&mut self, area: Rect) {
        let count = self.categories();
        if count == 0 {
            return;
        }
        let labels = self.label_room();
        let mut plot = area;
        // Half of the top number stands above the axis.
        plot.min.y += self.line * 0.5;
        if let Some((_, below)) = labels {
            plot.min.y += self.line * 0.5 + self.gap * 0.5;
            if below {
                plot.max.y -= self.line + self.gap * 0.5;
            }
        }
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let steps = (plot.height() / (self.size * 3.0)).clamp(2.0, 6.0) as usize;
        let scale = chart_scale(self.chart, steps);
        let ticks: Vec<(f64, String, f32)> = self.tick_labels(&scale);
        let side = ticks.iter().map(|(_, _, w)| *w).fold(0.0, f32::max);
        plot.min.x += side + self.gap;

        // Category names, thinned out until each has room for a few letters.
        #[allow(clippy::cast_precision_loss)]
        let slot = plot.width() / count as f32;
        if slot <= 0.0 {
            return;
        }
        let widest = self
            .chart
            .categories
            .iter()
            .take(count)
            .map(|name| self.width(name.trim()))
            .fold(0.0, f32::max);
        let every = every_nth(widest.min(self.size * 3.5) + self.gap, slot);
        #[allow(clippy::cast_precision_loss)]
        let room = slot * every as f32 - self.gap;
        let names: Vec<(usize, Vec<String>)> = self
            .chart
            .categories
            .iter()
            .enumerate()
            .take(count)
            .step_by(every)
            .map(|(index, name)| (index, wrap_text(name, room, 2, self.size, self.measure)))
            .collect();
        #[allow(clippy::cast_precision_loss)]
        let lines = names.iter().map(|(_, l)| l.len()).max().unwrap_or(0) as f32;
        plot.max.y -= lines * self.line + self.gap;
        if !plot.is_positive() {
            return;
        }
        #[allow(clippy::cast_precision_loss)]
        let middle = |index: usize| plot.left() + slot * (index as f32 + 0.5);
        for (index, lines) in names {
            // Names start right under the plot, or under the labels below it.
            let mut y = plot.bottom() + self.gap;
            if labels.is_some_and(|(_, below)| below) {
                y += self.line + self.gap * 0.5;
            }
            let widest = lines.iter().map(|l| self.width(l)).fold(0.0, f32::max);
            let center = middle(index)
                .min(area.right() - widest * 0.5)
                .max(plot.left() - self.gap + widest * 0.5);
            let block = Rect::from_min_size(
                pos2(center - widest * 0.5, y),
                vec2(widest, self.line * f32_of(lines.len())),
            );
            if !self.is_clear(block) {
                continue;
            }
            for text in lines {
                let measured = (self.measure)(&text, self.size, false);
                self.out.text(
                    text,
                    pos2(center - measured.x * 0.5, y),
                    measured,
                    self.size,
                    false,
                );
                y += self.line;
            }
        }

        let y_of = |value: f64| plot.bottom() - scale.fraction(value) * plot.height();
        let zero = 0.0f64.clamp(scale.min, scale.max);
        for (value, text, width) in ticks {
            let y = y_of(value);
            self.out.rules.push(ChartRule {
                from: pos2(plot.left(), y),
                to: pos2(plot.right(), y),
                baseline: (value - zero).abs() < scale.step * 1e-6,
            });
            self.put(
                text,
                Rect::from_min_size(
                    pos2(plot.left() - self.gap - width, y - self.line * 0.5),
                    vec2(width, self.line),
                ),
            );
        }

        let series = self.chart.series.len().min(CHART_MAX_SERIES);
        let mut words: Vec<(String, Rect)> = Vec::new();
        let marker = self.marker_radius();
        for s in 0..series {
            let mut run: Vec<Pos2> = Vec::new();
            for c in 0..count {
                let Some(value) = self.chart.value(s, c) else {
                    self.end_run(s, &mut run);
                    continue;
                };
                let y = y_of(value);
                let text = self.label(value);
                let measured = vec2(self.width(&text), self.line);
                let (x, from_value) = if self.chart.chart == ChartType::Line {
                    run.push(pos2(middle(c), y));
                    (middle(c), marker + self.gap * 0.25)
                } else {
                    let (left, right) = bar_span(s, series, slot);
                    let start = plot.left() + slot * f32_of(c);
                    let rect = Rect::from_x_y_ranges(
                        (start + left)..=(start + right),
                        y.min(y_of(zero))..=y.max(y_of(zero)),
                    );
                    self.out.bars.push(ChartBar {
                        series: s,
                        category: c,
                        rect,
                    });
                    (rect.center().x, self.gap * 0.25)
                };
                let top = if value < 0.0 {
                    y + from_value
                } else {
                    y - from_value - measured.y
                };
                words.push((
                    text,
                    Rect::from_min_size(pos2(x - measured.x * 0.5, top), measured),
                ));
            }
            self.end_run(s, &mut run);
        }
        for (text, rect) in words {
            self.put(text, rect);
        }
    }

    fn end_run(&mut self, series: usize, run: &mut Vec<Pos2>) {
        if self.chart.chart == ChartType::Line && !run.is_empty() {
            self.out.runs.push(ChartRun {
                series,
                points: std::mem::take(run),
            });
        }
    }

    /// The radius of a line's point.
    fn marker_radius(&self) -> f32 {
        self.size * 0.25
    }

    fn tick_labels(&self, scale: &ValueScale) -> Vec<(f64, String, f32)> {
        scale
            .ticks()
            .into_iter()
            .map(|value| {
                // Steps too small for plain decimals: never a row of zeros.
                let text = if scale.step < 1e-9 {
                    format_chart_number(value, self.decimal_comma)
                } else {
                    format_with_decimals(value, scale.decimals, self.decimal_comma)
                };
                let width = self.width(&text);
                (value, text, width)
            })
            .collect()
    }

    /// Bars from left to right: categories down the side, the first one on top.
    fn bars_across(&mut self, area: Rect) {
        let count = self.categories();
        if count == 0 {
            return;
        }
        let mut plot = area;
        plot.max.y -= self.line + self.gap;
        let slot = plot.height() / f32_of(count);
        if slot <= 0.0 {
            return;
        }
        let every = every_nth(self.line, slot);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let most_lines = (slot * f32_of(every) / self.line).floor().clamp(1.0, 2.0) as usize;
        let names: Vec<(usize, Vec<String>)> = self
            .chart
            .categories
            .iter()
            .enumerate()
            .take(count)
            .step_by(every)
            .map(|(index, name)| {
                (
                    index,
                    wrap_text(
                        name,
                        area.width() * CHART_LEGEND_SHARE,
                        most_lines,
                        self.size,
                        self.measure,
                    ),
                )
            })
            .collect();
        let side = names
            .iter()
            .flat_map(|(_, lines)| lines)
            .map(|text| self.width(text))
            .fold(0.0, f32::max);
        plot.min.x += side + self.gap;
        let names_right = plot.left() - self.gap;
        // The outer numbers under the axis stand half outside it.
        let half = self
            .tick_labels(&chart_scale(self.chart, 6))
            .iter()
            .map(|(_, _, width)| width * 0.5)
            .fold(0.0, f32::max);
        let (widest, below) = self.label_room().unwrap_or_default();
        plot.max.x -= half.max(widest + self.gap * 0.5);
        if below {
            plot.min.x += widest + self.gap * 0.5;
        }
        plot.min.x = plot.min.x.max(area.left() + half);
        if !plot.is_positive() {
            return;
        }
        for (index, lines) in names {
            let height = self.line * f32_of(lines.len());
            let mut y = plot.top() + slot * (f32_of(index) + 0.5) - height * 0.5;
            for text in lines {
                let measured = (self.measure)(&text, self.size, false);
                self.put(
                    text,
                    Rect::from_min_size(pos2(names_right - measured.x, y), measured),
                );
                y += self.line;
            }
        }

        // Fewer steps until the numbers under the axis stay clear of each other.
        let mut steps = 6usize;
        let (scale, ticks) = loop {
            let scale = chart_scale(self.chart, steps);
            let ticks = self.tick_labels(&scale);
            let widest = ticks.iter().map(|(_, _, w)| *w).fold(0.0, f32::max);
            let intervals = f32_of(ticks.len().saturating_sub(1).max(1));
            if steps <= 1 || (widest + self.gap) * intervals <= plot.width() {
                break (scale, ticks);
            }
            steps = steps.saturating_sub(1);
        };
        let x_of = |value: f64| plot.left() + scale.fraction(value) * plot.width();
        let zero = 0.0f64.clamp(scale.min, scale.max);
        for (value, text, width) in ticks {
            let x = x_of(value);
            self.out.rules.push(ChartRule {
                from: pos2(x, plot.top()),
                to: pos2(x, plot.bottom()),
                baseline: (value - zero).abs() < scale.step * 1e-6,
            });
            self.put(
                text,
                Rect::from_min_size(
                    pos2(x - width * 0.5, plot.bottom() + self.gap * 0.5),
                    vec2(width, self.line),
                ),
            );
        }
        let series = self.chart.series.len().min(CHART_MAX_SERIES);
        let mut words: Vec<(String, Rect)> = Vec::new();
        for s in 0..series {
            let (top, bottom) = bar_span(s, series, slot);
            for c in 0..count {
                let Some(value) = self.chart.value(s, c) else {
                    continue;
                };
                let start = plot.top() + slot * f32_of(c);
                let x = x_of(value);
                let rect = Rect::from_x_y_ranges(
                    x.min(x_of(zero))..=x.max(x_of(zero)),
                    (start + top)..=(start + bottom),
                );
                self.out.bars.push(ChartBar {
                    series: s,
                    category: c,
                    rect,
                });
                let text = self.label(value);
                let measured = vec2(self.width(&text), self.line);
                let left = if value < 0.0 {
                    x - self.gap * 0.5 - measured.x
                } else {
                    x + self.gap * 0.5
                };
                words.push((
                    text,
                    Rect::from_min_size(pos2(left, rect.center().y - measured.y * 0.5), measured),
                ));
            }
        }
        for (text, rect) in words {
            self.put(text, rect);
        }
    }

    /// A slice's name and number in at most `width`. Only the name is shortened: a
    /// number with digits missing would be another number, so it is left out instead.
    fn slice_label(&self, name: &str, number: String, width: f32) -> String {
        let number = if self.width(&number) <= width {
            number
        } else {
            String::new()
        };
        let room = if number.is_empty() {
            width
        } else {
            width - self.width(&format!(" {number}"))
        };
        let name = fit_text(name, room, self.size, false, self.measure);
        match (name.is_empty(), number.is_empty()) {
            (true, _) => number,
            (false, true) => name,
            (false, false) => format!("{name} {number}"),
        }
    }

    fn pie(&mut self, area: Rect) {
        let slices = pie_slices(self.chart);
        let total = self.chart.slice_total();
        let names = self.chart.legend == ChartLegend::None;
        let words: Vec<String> = slices
            .iter()
            .map(|slice| {
                let value = self.chart.slice(slice.category).unwrap_or(0.0);
                let number = match self.chart.labels {
                    ChartLabels::None => String::new(),
                    ChartLabels::Value => format_chart_number(value, self.decimal_comma),
                    ChartLabels::Percent => format_chart_share(value, total, self.decimal_comma),
                };
                // Without a legend the slice carries its own name.
                let name = if names {
                    self.chart
                        .categories
                        .get(slice.category)
                        .map_or("", String::as_str)
                } else {
                    ""
                };
                self.slice_label(name, number, area.width() * 0.25)
            })
            .collect();
        let widest = words.iter().map(|w| self.width(w)).fold(0.0, f32::max);
        let room = if widest > 0.0 {
            vec2(widest + self.gap, self.line + self.gap)
        } else {
            Vec2::ZERO
        };
        let radius = (area.width() * 0.5 - room.x)
            .min(area.height() * 0.5 - room.y)
            .max(area.width().min(area.height()) * 0.15);
        let center = area.center();
        self.out.center = center;
        self.out.radius = radius;
        let mut placed = Vec::new();
        for (slice, text) in slices.iter().zip(words) {
            let way = turn_direction((slice.from + slice.to) * 0.5);
            let measured = vec2(self.width(&text), self.line);
            let middle = center
                + way * (radius + self.gap * 0.5)
                + vec2(way.x * measured.x * 0.5, way.y * measured.y * 0.5);
            placed.push((text, Rect::from_center_size(middle, measured)));
        }
        self.out.slices = slices;
        for (text, rect) in placed {
            self.put(text, rect);
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn f32_of(count: usize) -> f32 {
    count as f32
}

/// Show every how many names so that each gets `needed` of the axis.
fn every_nth(needed: f32, slot: f32) -> usize {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        (needed / slot)
            .ceil()
            .clamp(1.0, CHART_MAX_CATEGORIES as f32) as usize
    }
}

/// Where bar `series` of `count` starts and ends inside its category's slot, with
/// a thin gap between neighbours.
#[must_use]
pub fn bar_span(series: usize, count: usize, slot: f32) -> (f32, f32) {
    let each = slot * GROUP_FILL / f32_of(count.max(1));
    let start = slot * (1.0 - GROUP_FILL) * 0.5 + each * f32_of(series);
    let gap = if count > 1 { each * 0.06 } else { 0.0 };
    (start + gap, start + each - gap)
}

/// The slices of a pie, clockwise from the top. Zeros and negatives take no part.
#[must_use]
pub fn pie_slices(chart: &Chart) -> Vec<ChartSlice> {
    let total = chart.slice_total();
    if total <= 0.0 {
        return Vec::new();
    }
    let mut sum = 0.0;
    let mut out = Vec::new();
    #[allow(clippy::cast_possible_truncation)]
    let turn = |value: f64| (value / total).clamp(0.0, 1.0) as f32;
    for category in 0..chart.categories.len().min(CHART_MAX_CATEGORIES) {
        if let Some(value) = chart.slice(category) {
            let from = turn(sum);
            sum += value;
            out.push(ChartSlice {
                category,
                from,
                to: turn(sum),
            });
        }
    }
    out
}

/// The direction `turn` points to: 0 is up, 0.25 is right.
#[must_use]
pub fn turn_direction(turn: f32) -> Vec2 {
    let angle = turn * std::f32::consts::TAU;
    vec2(angle.sin(), -angle.cos())
}

/// The outline of a slice, clockwise from the centre.
#[must_use]
pub fn slice_outline(slice: &ChartSlice, center: Pos2, radius: f32) -> Vec<Pos2> {
    let sweep = (slice.to - slice.from).max(0.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let steps = (sweep * 96.0).ceil().clamp(1.0, 96.0) as u32;
    std::iter::once(center)
        .chain((0..=steps).map(|step| {
            #[allow(clippy::cast_precision_loss)]
            let turn = slice.from + sweep * step as f32 / steps as f32;
            center + turn_direction(turn) * radius
        }))
        .collect()
}

#[cfg(test)]
#[path = "chart_layout_tests.rs"]
mod tests;
