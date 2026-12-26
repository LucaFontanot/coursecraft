//! Chart data and look.

use coursecraft_course::{
    Chart, ChartLabels, ChartLegend, ChartSeries, ChartType, Color, ObjectKind,
    language_uses_decimal_comma, parse_chart_cells,
};
use serde_json::{Value as Json, json};

use super::{bad, find_object_mut, keep_valid, obj, opt, req, slide_mut, text, validate_color};
use crate::{EngineError, Result, Session};

/// The most bytes `chart.paste` reads: the names and numbers of a full chart, 101 rows
/// of 13 cells, with room to spare for formatting.
const MAX_CELLS_TEXT: usize = 256 * 1024;

fn chart_mut<'a>(s: &'a mut Session, cmd: &str, p: &Json) -> Result<&'a mut Chart> {
    let sid: String = req(cmd, p, "slide")?;
    let oid: String = req(cmd, p, "object")?;
    let object = find_object_mut(slide_mut(s, &sid)?, &oid)?;
    match &mut object.kind {
        ObjectKind::Chart { chart } => Ok(chart),
        _ => Err(bad(cmd, format!("object {oid:?} is not a chart"))),
    }
}

/// Replace the categories and the numbers. Limits are checked with the course.
pub(super) fn chart_set_data(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.set_data";
    let was_valid = s.is_playable();
    let categories: Vec<String> = req(C, p, "categories")?;
    let mut series: Vec<ChartSeries> = req(C, p, "series")?;
    for one in &mut series {
        // Numbers past the last category belong to nothing.
        one.values.truncate(categories.len());
        if let Some(color) = &one.color {
            validate_color(C, color)?;
        }
    }
    let chart = chart_mut(s, C, p)?;
    chart.categories = categories;
    chart.series = series;
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// Replace the data with cells copied from a spreadsheet. A series keeps the
/// colour of the one it replaces.
pub(super) fn chart_paste(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.paste";
    let was_valid = s.is_playable();
    let cells: String = req(C, p, "text")?;
    if cells.len() > MAX_CELLS_TEXT {
        return Err(bad(
            C,
            format!("`text` is longer than {MAX_CELLS_TEXT} bytes"),
        ));
    }
    let comma = language_uses_decimal_comma(s.course.language.as_deref());
    let chart = chart_mut(s, C, p)?;
    let mut data = parse_chart_cells(&cells, comma)
        .ok_or_else(|| bad(C, "`text` has no numbers to put in the chart"))?;
    for (new, old) in data.series.iter_mut().zip(&chart.series) {
        new.color.clone_from(&old.color);
    }
    let result = json!({
        "categories": data.categories.len(),
        "series": data.series.len(),
        "not_numbers": data.not_numbers,
        "truncated": data.truncated,
    });
    chart.categories = data.categories;
    chart.series = data.series;
    keep_valid(s, was_valid)?;
    Ok(result)
}

pub(super) fn chart_set_options(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.set_options";
    let was_valid = s.is_playable();
    let kind: Option<ChartType> = opt(C, p, "chart")?;
    let title: Option<String> = opt(C, p, "title")?;
    let legend: Option<ChartLegend> = opt(C, p, "legend")?;
    let labels: Option<ChartLabels> = opt(C, p, "labels")?;
    let font: Option<String> = opt(C, p, "font")?;
    let size: Option<f32> = opt(C, p, "size")?;
    let color: Option<Color> = opt(C, p, "color")?;
    let bold: Option<bool> = opt(C, p, "bold")?;
    let italic: Option<bool> = opt(C, p, "italic")?;
    if let Some(color) = &color {
        validate_color(C, color)?;
    }
    if size.is_some_and(|size| !size.is_finite() || size <= 0.0) {
        return Err(bad(C, "`size` must be above zero"));
    }
    let title = title.map(|title| text(C, title, "title")).transpose()?;
    let chart = chart_mut(s, C, p)?;
    if let Some(kind) = kind {
        chart.chart = kind;
    }
    if let Some(title) = title {
        chart.title = title;
    }
    if let Some(legend) = legend {
        chart.legend = legend;
    }
    if let Some(labels) = labels {
        chart.labels = labels;
    }
    if let Some(font) = font {
        chart.style.font = font;
        chart.style.weight = None;
    }
    if let Some(size) = size {
        chart.style.size = size;
    }
    if let Some(color) = color {
        chart.style.color = color;
    }
    if let Some(bold) = bold {
        chart.style.bold = bold;
        chart.style.weight = None;
    }
    if let Some(italic) = italic {
        chart.style.italic = italic;
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

pub(super) fn chart_set_series(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.set_series";
    let was_valid = s.is_playable();
    let index: usize = req(C, p, "index")?;
    let name: Option<String> = opt(C, p, "name")?;
    // `null` gives the colour back to the theme.
    let color: Option<Option<Color>> = if obj(C, p)?.contains_key("color") {
        Some(opt(C, p, "color")?)
    } else {
        None
    };
    if let Some(Some(color)) = &color {
        validate_color(C, color)?;
    }
    let series = chart_mut(s, C, p)?
        .series
        .get_mut(index)
        .ok_or_else(|| EngineError::NotFound(format!("no chart series {index}")))?;
    if let Some(name) = name {
        series.name = name;
    }
    if let Some(color) = color {
        series.color = color;
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}
