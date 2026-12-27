//! Helpers for the data of a chart object: colours a chart can pick from the theme,
//! in [`palette`], and cells copied to and from a spreadsheet, in [`data`]. The
//! stored chart and its limits are in `model/chart.rs`.

mod data;
mod legend;
mod palette;
#[cfg(test)]
mod tests;

pub use data::{
    ChartCells, ChartData, ChartDataSeries, InvalidChartNumber, chart_data_to_tsv,
    parse_chart_cell, parse_chart_cells, parse_chart_number, read_chart_block, read_chart_cells,
};
pub use legend::chart_legend_may_overflow;
pub use palette::{
    CHART_MIN_COLOR_DISTANCE, chart_color_distance, chart_colors, chart_colors_on,
    chart_fill_colors, chart_own_colors,
};
