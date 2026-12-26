//! Charts: the data of a column, bar, line or pie object, its limits, and what
//! its numbers look like. Drawing is in `coursecraft-render`; automatic colours
//! are in [`palette`] and pasted cells in [`data`].

mod data;
mod palette;
#[cfg(test)]
mod tests;

pub use data::{ChartData, chart_data_to_tsv, parse_chart_cells, parse_chart_number};
pub use palette::{CHART_MIN_COLOR_DISTANCE, chart_color_distance, chart_colors, chart_colors_on};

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

/// The most of the chart's height or width the legend may take.
pub const CHART_LEGEND_SHARE: f32 = 0.35;
/// The sizes a legend's text may shrink to, as parts of the chart's text size.
pub const CHART_LEGEND_SIZES: [f32; 3] = [1.0, 0.85, 0.7];
/// The most columns of a legend beside the chart.
pub const CHART_LEGEND_COLUMNS: usize = 3;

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

    /// Whether a chart of this size may have no room for its whole legend, even with
    /// the smallest text. Letters are taken to be half as wide as they are high, so
    /// this is an estimate for the validator; drawing measures the words.
    #[must_use]
    pub fn legend_may_overflow(&self, width: f32, height: f32) -> bool {
        let names: Vec<&str> = if self.chart == ChartType::Pie {
            self.categories
                .iter()
                .enumerate()
                .take(CHART_MAX_CATEGORIES)
                .filter(|(index, _)| self.slice(*index).is_some())
                .map(|(_, name)| name.as_str())
                .collect()
        } else {
            let series = self.series.iter().take(CHART_MAX_SERIES);
            series.map(|series| series.name.as_str()).collect()
        };
        let needed = self.chart == ChartType::Pie || names.len() > 1;
        let size = self.style.size.min(height * 0.12).min(width * 0.12);
        if self.legend == ChartLegend::None || !needed || !size.is_finite() || size <= 0.0 {
            return false;
        }
        let height = if self.title.trim().is_empty() {
            height
        } else {
            height - size * 2.1
        };
        let size = size * CHART_LEGEND_SIZES.last().copied().unwrap_or(1.0);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let whole = |count: f32| count.floor().clamp(1.0, 1000.0) as usize;
        let row = size * 1.4;
        if self.legend == ChartLegend::Right {
            let columns =
                whole((width * CHART_LEGEND_SHARE + size) / (size * 5.2)).min(CHART_LEGEND_COLUMNS);
            return names.len() > whole(height / row).saturating_mul(columns);
        }
        let (mut rows, mut used) = (1_usize, 0.0_f32);
        for name in names {
            #[allow(clippy::cast_precision_loss)]
            let letters = name.chars().count() as f32;
            let entry = (size * (1.2 + letters * 0.5)).min(width);
            if used > 0.0 && used + entry > width {
                rows = rows.saturating_add(1);
                used = 0.0;
            }
            used += entry + size;
        }
        rows > whole(height * CHART_LEGEND_SHARE / row)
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

/// A chart number as learners read it: at most two decimals (more below 1) and a
/// decimal comma when the course language writes one. Only a number too small for
/// that has an exponent, such as `1.23e-12`: it must not read as zero.
#[must_use]
pub fn format_chart_number(value: f64, decimal_comma: bool) -> String {
    if !value.is_finite() {
        return String::new();
    }
    let size = value.abs();
    if size > 0.0 && size < 1e-9 {
        let text = format!("{value:.2e}");
        let (mantissa, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let text = format!("{mantissa}e{exponent}");
        return if decimal_comma {
            text.replace('.', ",")
        } else {
            text
        };
    }
    let decimals = if size >= 1.0 || size <= 0.0 {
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
