//! Chart model types and deterministic value formatting.

use serde::{Deserialize, Serialize};

use super::theme::{Color, Theme, ThemeColorSlot};

/// Maximum number of series allowed in a single chart.
pub const CHART_MAX_SERIES: usize = 12;
/// Maximum number of categories allowed in a single chart.
pub const CHART_MAX_CATEGORIES: usize = 64;
/// Maximum UTF-8 byte length of any chart label (title, axis title, category, series name).
pub const CHART_MAX_LABEL_BYTES: usize = 256;
/// Maximum character length of a chart value `prefix` or `suffix`.
pub const CHART_MAX_AFFIX_CHARS: usize = 8;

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

/// One data series in a chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    pub name: String,
    pub values: Vec<Option<f64>>,
    pub color: Color,
    /// Optional per-category slice colours (pie and doughnut charts). Omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub point_colors: Vec<Color>,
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
/// Non-finite values render as `"—"`. Very large (`|v| >= 1e12`, or `>= 1e9`
/// for `Auto`/`Percent`) and tiny non-zero (`0 < |v| < 1e-4` for `Auto`) values
/// use compact scientific notation so strings never grow unboundedly.
/// Optional `prefix` and `suffix` are wrapped around the formatted magnitude,
/// with a leading `-` placed before `prefix` (e.g. `-₹1,250`).
#[must_use]
pub fn format_chart_value(
    value: f64,
    fmt: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> String {
    if !value.is_finite() {
        return "\u{2014}".to_owned();
    }
    let neg = value < 0.0;
    let abs = value.abs();

    let (body, is_percent) = match fmt {
        ChartNumberFormat::Auto => (format_auto(abs), false),
        ChartNumberFormat::Integer => (format_integer(abs), false),
        ChartNumberFormat::Decimal => (format_decimal(abs), false),
        ChartNumberFormat::Percent => (format_auto(abs), true),
    };

    let is_zero = body == "0" || body == "0.00" || body == "0.0";
    let mut out = String::new();
    if neg && !is_zero {
        out.push('-');
    }
    if let Some(p) = prefix.filter(|s| !s.is_empty()) {
        out.push_str(p);
    }
    out.push_str(&body);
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

fn format_auto(abs: f64) -> String {
    if abs == 0.0 {
        return "0".to_owned();
    }
    if !(1e-4..1e9).contains(&abs) {
        return format_sci(abs);
    }
    let rounded_int = abs.round();
    if (abs - rounded_int).abs() <= 1e-9 * abs.max(1.0) && rounded_int < 1e9 {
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
