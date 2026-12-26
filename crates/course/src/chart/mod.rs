//! Charts: the data of a column, bar, line or pie object, its limits, and what
//! its numbers look like. Drawing is in `coursecraft-render`; automatic colours
//! are in [`palette`] and pasted cells in [`data`].

mod data;
mod palette;
#[cfg(test)]
mod tests;

pub use data::{ChartData, chart_data_to_tsv, parse_chart_cells, parse_chart_number};
pub use palette::{CHART_MIN_COLOR_DISTANCE, chart_color_distance, chart_colors};

use serde::{Deserialize, Serialize};

use crate::{Color, TextStyle};

/// The most series a chart may have.
pub const CHART_MAX_SERIES: usize = 12;
/// The most categories a chart may have.
pub const CHART_MAX_CATEGORIES: usize = 100;
/// The most characters in a chart title, category or series name.
pub const CHART_MAX_LABEL_CHARS: usize = 200;
/// The largest size of a chart value, either side of zero.
pub const CHART_MAX_VALUE: f64 = 1e15;
/// The text size a new chart starts with, in slide pixels.
pub const CHART_DEFAULT_TEXT_SIZE: f32 = 16.0;

/// How a chart draws its data.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartType {
    /// Upright bars side by side.
    #[default]
    Column,
    /// Bars that run from left to right.
    Bar,
    Line,
    /// Slices of the first series.
    Pie,
}

/// Where the legend sits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartLegend {
    None,
    Top,
    #[default]
    Bottom,
    Right,
}

impl ChartLegend {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// What is written beside each bar, point or slice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChartLabels {
    #[default]
    None,
    Value,
    /// A slice's share of the whole. Other chart types write the value.
    Percent,
}

impl ChartLabels {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// One row of numbers: a bar colour, a line, or the slices of a pie.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartSeries {
    #[serde(default)]
    pub name: String,
    /// One value per category. `null` is a gap; missing values at the end are gaps.
    #[serde(default)]
    pub values: Vec<Option<f64>>,
    /// The author's colour. Omitted when the chart picks one from the theme.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
}

/// The content of a chart object.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chart {
    pub chart: ChartType,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub series: Vec<ChartSeries>,
    #[serde(default, skip_serializing_if = "ChartLegend::is_default")]
    pub legend: ChartLegend,
    #[serde(default, skip_serializing_if = "ChartLabels::is_default")]
    pub labels: ChartLabels,
    /// Font, size and colour of every word in the chart. The title is larger and bold.
    #[serde(default)]
    pub style: TextStyle,
}

impl Chart {
    /// The value to draw for one series and category: `None` for a gap, a number
    /// that is not finite, or a place outside the data. Clamped to
    /// [`CHART_MAX_VALUE`].
    #[must_use]
    pub fn value(&self, series: usize, category: usize) -> Option<f64> {
        if category >= self.categories.len() {
            return None;
        }
        self.series
            .get(series)?
            .values
            .get(category)
            .copied()
            .flatten()
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-CHART_MAX_VALUE, CHART_MAX_VALUE))
    }

    /// The size of one pie slice: the first series' value when above zero.
    #[must_use]
    pub fn slice(&self, category: usize) -> Option<f64> {
        self.value(0, category).filter(|v| *v > 0.0)
    }

    /// The sum of the pie's slices.
    #[must_use]
    pub fn slice_total(&self) -> f64 {
        (0..self.categories.len().min(CHART_MAX_CATEGORIES))
            .filter_map(|c| self.slice(c))
            .sum()
    }

    /// Whether a pie leaves out a negative number.
    #[must_use]
    pub fn pie_ignores_negatives(&self) -> bool {
        self.chart == ChartType::Pie
            && (0..self.categories.len()).any(|c| self.value(0, c).is_some_and(|v| v < 0.0))
    }

    /// How many colours the chart needs: one per slice of a pie, else one per series.
    #[must_use]
    pub fn color_count(&self) -> usize {
        if self.chart == ChartType::Pie {
            self.categories.len().min(CHART_MAX_CATEGORIES)
        } else {
            self.series.len().min(CHART_MAX_SERIES)
        }
    }

    /// The chart's own words, joined for search and accessible names.
    #[must_use]
    pub fn plain_text(&self) -> String {
        std::iter::once(self.title.as_str())
            .chain(self.categories.iter().map(String::as_str))
            .chain(self.series.iter().map(|s| s.name.as_str()))
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// A chart number as learners read it: at most two decimals (more below 1), no
/// exponent, and a decimal comma when the course language writes one.
#[must_use]
pub fn format_chart_number(value: f64, decimal_comma: bool) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let size = value.abs();
    let decimals = if size >= 1.0 || size < 1e-9 {
        2
    } else {
        // Three digits after the leading zeros.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let zeros = (-size.log10()).floor().clamp(0.0, 9.0) as usize;
        zeros.saturating_add(3)
    };
    format_with_decimals(value, decimals, decimal_comma)
}

/// `value` with at most `decimals` decimals and no zeros at the end.
#[must_use]
pub fn format_with_decimals(value: f64, decimals: usize, decimal_comma: bool) -> String {
    let mut text = format!("{value:.decimals$}");
    if text.contains('.') {
        let kept = text.trim_end_matches('0').trim_end_matches('.').len();
        text.truncate(kept);
    }
    if text == "-0" {
        return "0".to_owned();
    }
    if decimal_comma {
        text = text.replace('.', ",");
    }
    text
}

/// A slice's share of the whole, such as `12.5%`.
#[must_use]
pub fn format_chart_share(value: f64, total: f64, decimal_comma: bool) -> String {
    if !value.is_finite() || !total.is_finite() || total <= 0.0 {
        return String::new();
    }
    let share = (value / total * 100.0).clamp(0.0, 100.0);
    format!("{}%", format_with_decimals(share, 1, decimal_comma))
}
