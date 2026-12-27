//! Chart model types and deterministic value formatting.

use serde::{Deserialize, Serialize};

use super::theme::{Color, Theme, ThemeColorSlot};

/// Maximum number of series allowed in a single chart.
pub const CHART_MAX_SERIES: usize = 12;
/// Maximum number of categories allowed in a single chart.
pub const CHART_MAX_CATEGORIES: usize = 100;
/// The text sizes a legend tries, as parts of its usual one, before it leaves names out.
pub const CHART_LEGEND_SIZES: [f32; 3] = [1.0, 0.85, 0.7];
/// The most columns of a legend at the side. One is tried at every size before two.
pub const CHART_LEGEND_COLUMNS: usize = 3;
/// The most of a chart's width a legend of several columns takes, when its names need it.
pub const CHART_LEGEND_SHARE: f32 = 0.44;
/// Maximum UTF-8 byte length of any chart label (title, axis title, category, series name).
pub const CHART_MAX_LABEL_BYTES: usize = 256;
/// Maximum character length of a chart value `prefix` or `suffix`.
pub const CHART_MAX_AFFIX_CHARS: usize = 8;
/// Maximum allowed magnitude for an explicit chart axis `min` or `max` limit.
pub const CHART_MAX_AXIS_BOUND: f64 = 1e15;

const CHART_ACCENT_SLOTS: [ThemeColorSlot; 6] = [
    ThemeColorSlot::Accent,
    ThemeColorSlot::Accent2,
    ThemeColorSlot::Accent3,
    ThemeColorSlot::Accent4,
    ThemeColorSlot::Accent5,
    ThemeColorSlot::Accent6,
];

/// The visual geometry of an [`ObjectKind::Chart`](super::ObjectKind::Chart).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartKind {
    #[default]
    Column,
    ColumnStacked,
    Bar,
    BarStacked,
    Line,
    Pie,
    Doughnut,
}

impl ChartKind {
    /// True for pie and doughnut charts (single-series radial slices).
    #[must_use]
    pub const fn is_pie_like(self) -> bool {
        matches!(self, Self::Pie | Self::Doughnut)
    }
}

/// Where the chart legend is placed relative to the plot area.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartLegendPosition {
    #[default]
    Bottom,
    Top,
    Left,
    Right,
    None,
}

impl ChartLegendPosition {
    /// Serde skip helper.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Bottom)
    }
}

/// Numeric formatting applied to chart values and axis ticks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartNumberFormat {
    #[default]
    Auto,
    Integer,
    Decimal,
    /// Author writes `75`, displayed as `75%`.
    Percent,
}

impl ChartNumberFormat {
    /// Serde skip helper.
    #[must_use]
    pub const fn is_default(&self) -> bool {
        matches!(self, Self::Auto)
    }
}

/// What a pie or doughnut chart writes on its slices.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartSliceLabels {
    None,
    /// The value, as other charts write it.
    Value,
    /// The share of the whole.
    #[default]
    Percent,
    /// The value above the share.
    ValuePercent,
}

impl ChartSliceLabels {
    /// What the slices say, from the two fields a chart stores. Without `slice_labels`
    /// they have their share, and `show_values` adds the value.
    #[must_use]
    pub const fn of(slice_labels: Option<Self>, show_values: bool) -> Self {
        match (slice_labels, show_values) {
            (Some(labels), _) => labels,
            (None, true) => Self::ValuePercent,
            (None, false) => Self::Percent,
        }
    }

    /// The `slice_labels` and `show_values` to store: the first only where the second
    /// cannot say it alone.
    #[must_use]
    pub const fn stored(self) -> (Option<Self>, bool) {
        match self {
            Self::None => (Some(Self::None), false),
            Self::Value => (Some(Self::Value), true),
            Self::Percent => (None, false),
            Self::ValuePercent => (None, true),
        }
    }

    #[must_use]
    pub const fn has_value(self) -> bool {
        matches!(self, Self::Value | Self::ValuePercent)
    }

    #[must_use]
    pub const fn has_percent(self) -> bool {
        matches!(self, Self::Percent | Self::ValuePercent)
    }
}

/// The marks a language writes numbers with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChartNumberMarks {
    pub decimal: char,
    /// Between groups of three digits.
    pub group: char,
}

impl Default for ChartNumberMarks {
    fn default() -> Self {
        Self {
            decimal: '.',
            group: ',',
        }
    }
}

impl ChartNumberMarks {
    /// The marks of a course language (a BCP-47 tag). Without a language, and in one that
    /// writes a decimal point, they are `1,234.5`.
    #[must_use]
    pub fn of(language: Option<&str>) -> Self {
        if !super::language_uses_decimal_comma(language) {
            return Self::default();
        }
        let primary = language
            .and_then(|tag| tag.split(['-', '_']).next())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let spaced = matches!(
            primary.as_str(),
            "af" | "be"
                | "bg"
                | "cs"
                | "et"
                | "fi"
                | "fr"
                | "hu"
                | "lt"
                | "lv"
                | "nb"
                | "nn"
                | "no"
                | "pl"
                | "ru"
                | "sk"
                | "sq"
                | "sv"
                | "uk"
        );
        Self {
            decimal: ',',
            group: if spaced { '\u{a0}' } else { '.' },
        }
    }

    /// `body`, digits written `1,234.5`, with these marks.
    fn apply(self, body: String) -> String {
        if self == Self::default() {
            return body;
        }
        body.chars()
            .map(|c| match c {
                '.' => self.decimal,
                ',' => self.group,
                other => other,
            })
            .collect()
    }
}

/// One data series in a chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
    /// The author's colour. Omitted when the chart takes one from the theme each time it
    /// is drawn; see [`chart_fill_colors`](crate::chart_fill_colors).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    /// Optional per-category slice colours (pie and doughnut charts), `null` for a slice
    /// that takes its colour from the theme. Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub point_colors: Vec<Option<Color>>,
}

/// Default colour for series (or pie slice) `index`, cycling the theme accents.
#[must_use]
pub fn chart_default_series_color(theme: &Theme, index: usize) -> Color {
    let slot = CHART_ACCENT_SLOTS
        .get(index % CHART_ACCENT_SLOTS.len())
        .copied()
        .unwrap_or(ThemeColorSlot::Accent);
    theme.effective_slot(slot)
}

/// Serde skip helper for optional short strings omitted when empty.
pub(super) fn is_none_or_empty(opt: &Option<String>) -> bool {
    opt.as_deref().is_none_or(str::is_empty)
}

/// Format a single chart numeric value deterministically.
///
/// Non-finite values render as `"—"`. Very large (`|v| >= 1e15` for `Auto`,
/// `>= 1e12` for `Integer`/`Decimal`, `>= 1e9` for `Percent`) and tiny non-zero
/// (`0 < |v| < 1e-4` for `Auto`/`Percent`) values use compact scientific notation
/// so strings never grow unboundedly.
/// Optional `prefix` and `suffix` are wrapped around the formatted magnitude,
/// with a leading `-` placed before `prefix` (e.g. `-₹1,250`).
#[must_use]
pub fn format_chart_value(
    value: f64,
    fmt: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> String {
    format_chart_value_in(value, fmt, prefix, suffix, ChartNumberMarks::default())
}

/// [`format_chart_value`] with the number `marks` of a language.
#[must_use]
pub fn format_chart_value_in(
    value: f64,
    fmt: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
    marks: ChartNumberMarks,
) -> String {
    if !value.is_finite() {
        return "\u{2014}".to_owned();
    }
    let neg = value < 0.0;
    let abs = value.abs();

    let (body, is_percent) = match fmt {
        ChartNumberFormat::Auto => (format_auto_with_max(abs, 1e15), false),
        ChartNumberFormat::Integer => (format_integer(abs), false),
        ChartNumberFormat::Decimal => (format_decimal(abs), false),
        ChartNumberFormat::Percent => (format_auto_with_max(abs, 1e9), true),
    };

    let is_zero = body == "0" || body == "0.00" || body == "0.0";
    let mut out = String::new();
    if neg && !is_zero {
        out.push('-');
    }
    if let Some(p) = prefix.filter(|s| !s.is_empty()) {
        out.push_str(p);
    }
    out.push_str(&marks.apply(body));
    if is_percent {
        out.push('%');
    }
    if let Some(s) = suffix.filter(|s| !s.is_empty()) {
        out.push_str(s);
    }
    out
}

fn format_sci(abs: f64) -> String {
    let raw = format!("{abs:.2e}");
    if let Some((mantissa, exp)) = raw.split_once('e') {
        let trimmed = mantissa.trim_end_matches('0').trim_end_matches('.');
        format!("{trimmed}e{exp}")
    } else {
        raw
    }
}

fn group_thousands(digits: &str) -> String {
    let len = digits.len();
    if len <= 3 {
        return digits.to_owned();
    }
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_integer(abs: f64) -> String {
    if abs >= 1e12 {
        return format_sci(abs);
    }
    let rounded = abs.round();
    if !rounded.is_finite() || rounded >= 1e12 {
        return format_sci(abs);
    }
    // rounded is non-negative and < 1e12, so it fits cleanly without decimals.
    let digits = format!("{rounded:.0}");
    group_thousands(&digits)
}

fn format_decimal(abs: f64) -> String {
    if abs >= 1e12 {
        return format_sci(abs);
    }
    let fixed = format!("{abs:.2}");
    if let Some((whole, frac)) = fixed.split_once('.') {
        format!("{}.{}", group_thousands(whole), frac)
    } else {
        group_thousands(&fixed)
    }
}

fn format_auto_with_max(abs: f64, sci_max: f64) -> String {
    if abs == 0.0 {
        return "0".to_owned();
    }
    if !(1e-4..sci_max).contains(&abs) {
        return format_sci(abs);
    }
    let rounded_int = abs.round();
    if (abs - rounded_int).abs() <= 1e-9 * abs.max(1.0) && rounded_int < sci_max {
        let digits = format!("{rounded_int:.0}");
        return group_thousands(&digits);
    }
    let fixed = if abs >= 100.0 {
        format!("{abs:.1}")
    } else if abs >= 1.0 {
        format!("{abs:.2}")
    } else {
        format!("{abs:.4}")
    };
    if let Some((whole, frac)) = fixed.split_once('.') {
        let frac = frac.trim_end_matches('0');
        if frac.is_empty() {
            group_thousands(whole)
        } else {
            format!("{}.{}", group_thousands(whole), frac)
        }
    } else {
        group_thousands(&fixed)
    }
}

/// Format an axis tick value using axis-wide `step` and `max_abs` so every tick
/// on an axis stays exact, distinct, and consistent in scientific vs fixed notation.
#[must_use]
pub fn format_chart_tick(
    value: f64,
    step: f64,
    max_abs: f64,
    fmt: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> String {
    let marks = ChartNumberMarks::default();
    format_chart_tick_in(value, step, max_abs, fmt, prefix, suffix, marks)
}

/// [`format_chart_tick`] with the number `marks` of a language.
#[must_use]
pub fn format_chart_tick_in(
    value: f64,
    step: f64,
    max_abs: f64,
    fmt: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
    marks: ChartNumberMarks,
) -> String {
    if !value.is_finite() {
        return "\u{2014}".to_owned();
    }
    let neg = value < 0.0;
    let abs = value.abs();
    let max_abs = if max_abs.is_finite() {
        max_abs.abs()
    } else {
        abs
    };
    let safe_step = if step.is_finite() && step > 0.0 {
        step
    } else {
        0.0
    };

    let use_sci = match fmt {
        ChartNumberFormat::Integer => max_abs >= 1e12,
        ChartNumberFormat::Decimal => max_abs >= 1e12 || (max_abs > 0.0 && max_abs < 1e-6),
        ChartNumberFormat::Auto => max_abs >= 1e15 || (max_abs > 0.0 && max_abs < 1e-4),
        ChartNumberFormat::Percent => max_abs >= 1e9 || (max_abs > 0.0 && max_abs < 1e-4),
    };

    let (body, is_percent) = if use_sci {
        (
            format_sci_axis(abs, safe_step, max_abs),
            fmt == ChartNumberFormat::Percent,
        )
    } else {
        match fmt {
            ChartNumberFormat::Integer => (format_integer(abs), false),
            ChartNumberFormat::Decimal => {
                let d = tick_decimals(safe_step).max(2);
                (format_fixed_grouped(abs, d, false), false)
            }
            ChartNumberFormat::Auto => {
                let d = tick_decimals(safe_step);
                (format_fixed_grouped(abs, d, true), false)
            }
            ChartNumberFormat::Percent => {
                let d = tick_decimals(safe_step);
                (format_fixed_grouped(abs, d, true), true)
            }
        }
    };

    let is_zero = is_zero_body(&body);
    let mut out = String::new();
    if neg && !is_zero {
        out.push('-');
    }
    if let Some(p) = prefix.filter(|s| !s.is_empty()) {
        out.push_str(p);
    }
    out.push_str(&marks.apply(body));
    if is_percent {
        out.push('%');
    }
    if let Some(s) = suffix.filter(|s| !s.is_empty()) {
        out.push_str(s);
    }
    out
}

fn is_zero_body(body: &str) -> bool {
    let body = body.split_once('e').map_or(body, |(m, _)| m);
    !body.is_empty() && body.bytes().all(|b| b == b'0' || b == b'.')
}

fn tick_decimals(step: f64) -> usize {
    if !step.is_finite() || step <= 0.0 {
        return 0;
    }
    let mut d = (-step.log10().floor()).clamp(0.0, 12.0) as usize;
    while d < 10 {
        let scaled = step * 10.0_f64.powi(d as i32);
        if !scaled.is_finite() {
            break;
        }
        if (scaled - scaled.round()).abs() <= 1e-6 * scaled.abs().max(1.0) {
            break;
        }
        d += 1;
    }
    d
}

fn format_fixed_grouped(abs: f64, decimals: usize, trim_trailing: bool) -> String {
    if abs == 0.0 && trim_trailing {
        return "0".to_owned();
    }
    let fixed = format!("{abs:.decimals$}");
    if let Some((whole, frac)) = fixed.split_once('.') {
        let frac = if trim_trailing {
            frac.trim_end_matches('0')
        } else {
            frac
        };
        if frac.is_empty() {
            group_thousands(whole)
        } else {
            format!("{}.{}", group_thousands(whole), frac)
        }
    } else {
        group_thousands(&fixed)
    }
}

fn format_sci_axis(abs: f64, step: f64, max_abs: f64) -> String {
    if abs == 0.0 {
        return "0".to_owned();
    }
    let exp_f = max_abs.log10().floor();
    let pow10 = 10.0_f64.powf(exp_f);
    let mantissa_decimals = if step > 0.0 && pow10.is_finite() && pow10 > 0.0 {
        let m_step = step / pow10;
        if m_step.is_finite() && m_step > 0.0 {
            (-m_step.log10().floor()).clamp(0.0, 12.0) as usize
        } else {
            2
        }
    } else {
        2
    };
    let decimals = mantissa_decimals.clamp(2, 12);
    // Keep exponent consistent across the axis when abs is non-zero and close to max_abs.
    let exp_i = exp_f as i32;
    let scaled = abs / pow10;
    if scaled.is_finite() && (0.01..1000.0).contains(&scaled) {
        let raw = format!("{scaled:.decimals$}");
        let trimmed = if let Some((w, f)) = raw.split_once('.') {
            let f = f.trim_end_matches('0');
            if f.is_empty() {
                w.to_owned()
            } else {
                format!("{w}.{f}")
            }
        } else {
            raw
        };
        format!("{trimmed}e{exp_i}")
    } else {
        let raw = format!("{abs:.decimals$e}");
        if let Some((mantissa, exp)) = raw.split_once('e') {
            let trimmed = mantissa.trim_end_matches('0').trim_end_matches('.');
            format!("{trimmed}e{exp}")
        } else {
            raw
        }
    }
}

/// Compute scaled pie/doughnut slice weights so large values (such as `1e308`)
/// never overflow their sum.
///
/// Only finite positive values up to `limit` are included. Returns
/// `(entries, total_weight)` where each entry is `(index, value, weight)` and
/// `weight / total_weight` is the exact slice fraction in `(0.0, 1.0]`.
#[must_use]
pub fn pie_slice_weights(values: &[Option<f64>], limit: usize) -> (Vec<(usize, f64, f64)>, f64) {
    let cap = values.len().min(limit);
    let max_v = values
        .iter()
        .take(cap)
        .filter_map(|v| v.filter(|n| n.is_finite() && *n > 0.0))
        .fold(0.0_f64, f64::max);
    if !max_v.is_finite() || max_v <= 0.0 {
        return (Vec::new(), 0.0);
    }
    let mut entries = Vec::new();
    let mut total_weight = 0.0_f64;
    for (idx, opt) in values.iter().take(cap).enumerate() {
        let Some(v) = opt.filter(|n| n.is_finite() && *n > 0.0) else {
            continue;
        };
        let w = v / max_v;
        if w.is_finite() && w > 0.0 {
            let next = total_weight + w;
            if next.is_finite() {
                total_weight = next;
                entries.push((idx, v, w));
            }
        }
    }
    if !total_weight.is_finite() || total_weight <= 0.0 {
        return (Vec::new(), 0.0);
    }
    (entries, total_weight)
}

/// Format a share percentage from scaled `weight` and `total_weight`.
#[must_use]
pub fn format_chart_share(weight: f64, total_weight: f64) -> String {
    format_chart_share_in(weight, total_weight, ChartNumberMarks::default())
}

/// [`format_chart_share`] with the number `marks` of a language.
#[must_use]
pub fn format_chart_share_in(weight: f64, total_weight: f64, marks: ChartNumberMarks) -> String {
    if !weight.is_finite() || !total_weight.is_finite() || total_weight <= 0.0 || weight < 0.0 {
        return "0%".to_owned();
    }
    let pct = (weight / total_weight) * 100.0;
    if !pct.is_finite() {
        return "0%".to_owned();
    }
    let rounded = pct.round();
    if (pct - rounded).abs() < 0.05 {
        format!("{rounded:.0}%")
    } else {
        marks.apply(format!("{pct:.1}%"))
    }
}
