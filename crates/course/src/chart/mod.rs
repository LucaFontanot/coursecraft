//! Helpers for the data of a chart object: colours a chart can pick from the theme,
//! in [`palette`], and cells copied to and from a spreadsheet, in [`data`]. The
//! stored chart and its limits are in `model/chart.rs`.

mod data;
mod palette;
#[cfg(test)]
mod tests;

pub use data::{
    ChartData, ChartDataSeries, chart_data_to_tsv, parse_chart_cells, parse_chart_number,
};
pub use palette::{
    CHART_MIN_COLOR_DISTANCE, chart_color_distance, chart_colors, chart_colors_on,
    chart_fill_colors, chart_own_colors,
};
