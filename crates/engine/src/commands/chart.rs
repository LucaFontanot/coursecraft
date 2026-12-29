//! Chart insertion, data (typed or pasted), options, and series/slice colour commands.

use coursecraft_course::{
    CHART_MAX_AFFIX_CHARS, CHART_MAX_AXIS_BOUND, CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES,
    CHART_MAX_SERIES, ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries,
    ChartSliceLabels, Color, MAX_TEXT_SIZE, Object, ObjectKind, Rect, chart_own_colors,
    language_uses_decimal_comma, parse_chart_cells,
};
use serde::Deserialize;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

use super::language::{SameItem, item_origins, move_texts, reordered};
use super::{
    bad, clamp_frame, find_object_mut, fresh_id_in, keep_valid, obj, opt, req, slide_mut,
    validate_color,
};
use crate::{EngineError, Result, Session};

/// The most bytes `chart.paste` reads: the names and numbers of a full chart, with room
/// to spare for formatting.
const MAX_CELLS_TEXT: usize = 256 * 1024;

/// The word a command takes in place of a colour that the chart picks from the theme.
const AUTO: &str = "auto";

/// A colour of a command: [`AUTO`] is none of its own.
fn own_color(cmd: &'static str, color: Color) -> Result<Option<Color>> {
    if color.0 == AUTO {
        return Ok(None);
    }
    validate_color(cmd, &color)?;
    Ok(Some(color))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SeriesInput {
    name: String,
    values: Vec<Option<f64>>,
    /// Left out, the series keeps the colour it has.
    #[serde(default)]
    color: Option<Color>,
    #[serde(default)]
    point_colors: Option<Vec<Option<Color>>>,
}

struct ChartMut<'a> {
    chart_kind: &'a mut ChartKind,
    title: &'a mut Option<String>,
    categories: &'a mut Vec<String>,
    series: &'a mut Vec<ChartSeries>,
    legend: &'a mut ChartLegendPosition,
    category_axis_title: &'a mut Option<String>,
    value_axis_title: &'a mut Option<String>,
    show_values: &'a mut bool,
    slice_labels: &'a mut Option<ChartSliceLabels>,
    patterns: &'a mut bool,
    number_format: &'a mut ChartNumberFormat,
    prefix: &'a mut Option<String>,
    suffix: &'a mut Option<String>,
    min: &'a mut Option<f64>,
    max: &'a mut Option<f64>,
    font: &'a mut Option<String>,
    text_size: &'a mut Option<f32>,
    bold: &'a mut bool,
    italic: &'a mut bool,
    text_color: &'a mut Option<Color>,
    background: &'a mut Option<Color>,
}

fn chart_mut<'a>(
    s: &'a mut Session,
    sid: &str,
    oid: &str,
    cmd: &'static str,
) -> Result<ChartMut<'a>> {
    let slide = slide_mut(s, sid)?;
    let object = find_object_mut(slide, oid)?;
    match &mut object.kind {
        ObjectKind::Chart {
            chart_kind,
            title,
            categories,
            series,
            legend,
            category_axis_title,
            value_axis_title,
            show_values,
            slice_labels,
            patterns,
            number_format,
            prefix,
            suffix,
            min,
            max,
            font,
            text_size,
            bold,
            italic,
            text_color,
            background,
        } => Ok(ChartMut {
            chart_kind,
            title,
            categories,
            series,
            legend,
            category_axis_title,
            value_axis_title,
            show_values,
            slice_labels,
            patterns,
            number_format,
            prefix,
            suffix,
            min,
            max,
            font,
            text_size,
            bold,
            italic,
            text_color,
            background,
        }),
        _ => Err(bad(cmd, format!("object {oid:?} is not a chart"))),
    }
}

fn check_label(cmd: &str, field: &str, value: &str) -> Result<()> {
    if value.len() > CHART_MAX_LABEL_BYTES {
        return Err(bad(
            cmd,
            format!("`{field}` exceeds {CHART_MAX_LABEL_BYTES} bytes"),
        ));
    }
    Ok(())
}

fn check_affix(cmd: &str, field: &str, value: &str) -> Result<()> {
    if value.chars().count() > CHART_MAX_AFFIX_CHARS {
        return Err(bad(
            cmd,
            format!("`{field}` exceeds {CHART_MAX_AFFIX_CHARS} characters"),
        ));
    }
    Ok(())
}

fn check_categories(cmd: &str, categories: &[String]) -> Result<()> {
    if categories.is_empty() || categories.len() > CHART_MAX_CATEGORIES {
        return Err(bad(
            cmd,
            format!("`categories` must have 1..={CHART_MAX_CATEGORIES} items"),
        ));
    }
    for label in categories {
        check_label(cmd, "categories", label)?;
    }
    Ok(())
}

fn check_text_size(cmd: &str, size: f32) -> Result<()> {
    if !size.is_finite() || size <= 0.0 || size > MAX_TEXT_SIZE {
        return Err(bad(
            cmd,
            format!("`text_size` must be finite and within (0, {MAX_TEXT_SIZE}]"),
        ));
    }
    Ok(())
}

fn check_bounds(cmd: &str, min: Option<f64>, max: Option<f64>) -> Result<()> {
    if let Some(v) = min {
        if !v.is_finite() {
            return Err(bad(cmd, "`min` must be finite"));
        }
        if v.abs() > CHART_MAX_AXIS_BOUND {
            return Err(bad(cmd, "`min` must be between -1e15 and 1e15"));
        }
    }
    if let Some(v) = max {
        if !v.is_finite() {
            return Err(bad(cmd, "`max` must be finite"));
        }
        if v.abs() > CHART_MAX_AXIS_BOUND {
            return Err(bad(cmd, "`max` must be between -1e15 and 1e15"));
        }
    }
    if let (Some(lo), Some(hi)) = (min, max)
        && lo >= hi
    {
        return Err(bad(cmd, "`max` must be greater than `min`"));
    }
    Ok(())
}

fn normalize_opt_string(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty())
}

fn build_series(
    cmd: &'static str,
    categories_len: usize,
    inputs: Vec<SeriesInput>,
    existing: Option<&[ChartSeries]>,
    pie_like: bool,
) -> Result<Vec<ChartSeries>> {
    if inputs.is_empty() || inputs.len() > CHART_MAX_SERIES {
        return Err(bad(
            cmd,
            format!("`series` must have 1..={CHART_MAX_SERIES} items"),
        ));
    }
    let mut out = Vec::with_capacity(inputs.len());
    for (i, item) in inputs.into_iter().enumerate() {
        check_label(cmd, "series.name", &item.name)?;
        if item.values.len() != categories_len {
            return Err(bad(
                cmd,
                format!(
                    "series {i} has {} values but chart has {categories_len} categories",
                    item.values.len()
                ),
            ));
        }
        for value in &item.values {
            if let Some(v) = value
                && !v.is_finite()
            {
                return Err(bad(cmd, format!("series {i} contains a non-finite value")));
            }
        }
        let prev = existing.and_then(|list| list.get(i));
        let color = match item.color {
            Some(c) => own_color(cmd, c)?,
            None => prev.and_then(|p| p.color.clone()),
        };
        let point_colors = match item.point_colors {
            Some(pcs) => {
                if pcs.len() > categories_len {
                    return Err(bad(
                        cmd,
                        format!(
                            "series {i} has {} slice colors but chart has {categories_len} categories",
                            pcs.len()
                        ),
                    ));
                }
                pcs.into_iter()
                    .map(|pc| pc.map_or(Ok(None), |pc| own_color(cmd, pc)))
                    .collect::<Result<_>>()?
            }
            None => {
                if let Some(prev_s) = prev {
                    let mut kept = prev_s.point_colors.clone();
                    kept.truncate(categories_len);
                    kept
                } else if pie_like && i == 0 && color.is_some() {
                    // The colour of the series is not that of its slices.
                    vec![None; categories_len]
                } else {
                    Vec::new()
                }
            }
        };
        out.push(ChartSeries {
            name: item.name,
            values: item.values,
            color,
            point_colors,
        });
    }
    Ok(out)
}

fn default_sample_values(seed: &[f64], len: usize) -> Vec<Option<f64>> {
    (0..len)
        .map(|i| Some(seed.get(i % seed.len()).copied().unwrap_or(10.0)))
        .collect()
}

/// The `slice_labels` and `show_values` a command stores, or `None` when it names
/// neither. `slice_labels` alone decides when it is there; `show_values` alone asks for
/// the labels of a chart without it, so a pie has its shares and the value beside them.
fn labels_param(cmd: &'static str, p: &Json) -> Result<Option<(Option<ChartSliceLabels>, bool)>> {
    let slices: Option<ChartSliceLabels> = opt(cmd, p, "slice_labels")?;
    let values: Option<bool> = opt(cmd, p, "show_values")?;
    Ok(match (slices, values) {
        (Some(labels), _) => Some(labels.stored()),
        (None, Some(values)) => Some((None, values)),
        (None, None) => None,
    })
}

pub(super) fn chart_insert(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.insert";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    if s.course.master(&sid).is_some() {
        return Err(bad(C, "Charts can't be placed on a slide master."));
    }
    let layer_id: Option<String> = opt(C, p, "layer")?;
    let chart_kind: ChartKind = opt(C, p, "chart_kind")?.unwrap_or_default();
    let title: Option<String> = opt(C, p, "title")?;
    if let Some(t) = title.as_deref() {
        check_label(C, "title", t)?;
    }
    let category_axis_title: Option<String> = opt(C, p, "category_axis_title")?;
    if let Some(t) = category_axis_title.as_deref() {
        check_label(C, "category_axis_title", t)?;
    }
    let value_axis_title: Option<String> = opt(C, p, "value_axis_title")?;
    if let Some(t) = value_axis_title.as_deref() {
        check_label(C, "value_axis_title", t)?;
    }
    let legend: ChartLegendPosition = opt(C, p, "legend")?.unwrap_or_default();
    let (slice_labels, show_values) = labels_param(C, p)?.unwrap_or_default();
    let bold: bool = opt(C, p, "bold")?.unwrap_or(false);
    let italic: bool = opt(C, p, "italic")?.unwrap_or(false);
    let patterns: bool = opt(C, p, "patterns")?.unwrap_or(false);
    let number_format: ChartNumberFormat = opt(C, p, "number_format")?.unwrap_or_default();
    let prefix = normalize_opt_string(opt(C, p, "prefix")?);
    if let Some(px) = prefix.as_deref() {
        check_affix(C, "prefix", px)?;
    }
    let suffix = normalize_opt_string(opt(C, p, "suffix")?);
    if let Some(sx) = suffix.as_deref() {
        check_affix(C, "suffix", sx)?;
    }
    let min: Option<f64> = opt(C, p, "min")?;
    let max: Option<f64> = opt(C, p, "max")?;
    check_bounds(C, min, max)?;
    let font: Option<String> = normalize_opt_string(opt(C, p, "font")?);
    let text_size: Option<f32> = opt(C, p, "text_size")?;
    if let Some(size) = text_size {
        check_text_size(C, size)?;
    }
    let text_color: Option<Color> = opt(C, p, "text_color")?;
    if let Some(c) = text_color.as_ref() {
        validate_color(C, c)?;
    }
    let background: Option<Color> = opt(C, p, "background")?;
    if let Some(c) = background.as_ref() {
        validate_color(C, c)?;
    }

    let categories: Vec<String> = match opt::<Vec<String>>(C, p, "categories")? {
        Some(cats) => cats,
        None => vec![
            "Q1".to_owned(),
            "Q2".to_owned(),
            "Q3".to_owned(),
            "Q4".to_owned(),
        ],
    };
    check_categories(C, &categories)?;

    let series = match opt::<Vec<SeriesInput>>(C, p, "series")? {
        Some(inputs) => build_series(C, categories.len(), inputs, None, chart_kind.is_pie_like())?,
        None if chart_kind.is_pie_like() => vec![ChartSeries {
            name: "Share".to_owned(),
            values: default_sample_values(&[40.0, 30.0, 20.0, 10.0], categories.len()),
            color: None,
            point_colors: Vec::new(),
        }],
        None => vec![
            ChartSeries {
                name: "Series 1".to_owned(),
                values: default_sample_values(&[40.0, 65.0, 50.0, 80.0], categories.len()),
                color: None,
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Series 2".to_owned(),
                values: default_sample_values(&[30.0, 45.0, 70.0, 60.0], categories.len()),
                color: None,
                point_colors: Vec::new(),
            },
        ],
    };

    let slide_size = s.course.slide_size;
    let mut frame = match opt::<Rect>(C, p, "frame")? {
        Some(f) => f,
        None => {
            let sw = slide_size.w as f32;
            let sh = slide_size.h as f32;
            let w = 640.0_f32.min(sw.max(120.0));
            let h = 380.0_f32.min(sh.max(100.0));
            Rect {
                x: ((sw - w) * 0.5).max(0.0),
                y: ((sh - h) * 0.5).max(0.0),
                w,
                h,
            }
        }
    };
    clamp_frame(&mut frame, slide_size);

    let requested_id: Option<String> = opt(C, p, "id")?;
    let linked = super::master_link_ids(&s.course, &sid);
    let slide = slide_mut(s, &sid)?;
    let mut taken: BTreeSet<String> = slide.local_ids().map(str::to_owned).collect();
    let id = match requested_id {
        Some(custom) => {
            if custom.trim().is_empty() {
                return Err(bad(C, "`id` must not be empty"));
            }
            if taken.contains(&custom) {
                return Err(bad(C, format!("id {custom:?} already exists")));
            }
            custom
        }
        None => {
            // A master's object can be named on this slide too.
            taken.extend(linked);
            fresh_id_in("chart", &taken)
        }
    };

    let name = title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| "Chart".to_owned());
    let object = Object {
        id: id.clone(),
        name,
        kind: ObjectKind::Chart {
            chart_kind,
            title,
            categories,
            series,
            legend,
            category_axis_title,
            value_axis_title,
            show_values,
            slice_labels,
            patterns,
            number_format,
            prefix,
            suffix,
            min,
            max,
            font,
            text_size,
            bold,
            italic,
            text_color,
            background,
        },
        frame,
        timing: Default::default(),
        states: Vec::new(),
        initial_state: "normal".to_owned(),
        state_transition_ms: 0,
        opacity: 1.0,
        rotation: 0.0,
        flip_h: false,
        flip_v: false,
        shadow: None,
        glow: None,
        description: None,
        decorative: false,
        focus_order: None,
        drag: None,
        locked: false,
        editor_hidden: false,
        placeholder: None,
        stretch: false,
        place: None,
        phone: None,
        backdrop: None,
        group: None,
        former_group: None,
        panel: None,
        button_set: None,
        entrance: None,
        exit: None,
        emphasis: Vec::new(),
        motion_paths: Vec::new(),
    };
    let target = match layer_id.as_deref() {
        Some(lid) => {
            &mut slide
                .layers
                .iter_mut()
                .find(|l| l.id == lid)
                .ok_or_else(|| EngineError::NotFound(format!("no layer {lid:?}")))?
                .objects
        }
        None => &mut slide.objects,
    };
    target.push(object);
    keep_valid(s, was_valid)?;
    Ok(json!({ "id": id }))
}

/// For each new category or series, the index it had before; `None` for a new one.
type Origins = Vec<Option<usize>>;

/// The `key` list of a command, checked against the `old` items it points at and
/// the `new` ones it describes. Left out, it is `None`.
fn origins_param(
    cmd: &'static str,
    p: &Json,
    key: &str,
    old: usize,
    new: usize,
) -> Result<Option<Origins>> {
    let Some(origins) = opt::<Origins>(cmd, p, key)? else {
        return Ok(None);
    };
    if origins.len() != new {
        return Err(bad(
            cmd,
            format!(
                "`{key}` has {} entries but there are {new} items",
                origins.len()
            ),
        ));
    }
    let mut taken = BTreeSet::new();
    for &index in origins.iter().flatten() {
        if index >= old {
            return Err(bad(
                cmd,
                format!("`{key}` names item {index} but there were {old} items"),
            ));
        }
        if !taken.insert(index) {
            return Err(bad(cmd, format!("`{key}` names item {index} twice")));
        }
    }
    Ok(Some(origins))
}

/// Where the translations of a chart's category and series names go when its
/// data is replaced: where `from` says (categories, then series), else with the
/// same name and numbers, else the same name, else (a renamed one) the same place.
fn chart_text_moves(
    (slide, object): (&str, &str),
    old: (&[String], &[ChartSeries]),
    new: (&[String], &[ChartSeries]),
    from: (Option<Origins>, Option<Origins>),
) -> Vec<(String, Option<String>)> {
    type Named<'a> = (&'a str, Vec<Option<f64>>);
    fn categories<'a>(names: &'a [String], series: &[ChartSeries]) -> Vec<Named<'a>> {
        names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let column = series.iter().map(|s| s.values.get(i).copied().flatten());
                (name.as_str(), column.collect())
            })
            .collect()
    }
    fn series(series: &[ChartSeries]) -> Vec<Named<'_>> {
        series
            .iter()
            .map(|s| (s.name.as_str(), s.values.clone()))
            .collect()
    }
    let passes: [SameItem<Named<'_>>; 2] = [|a, b| a == b, |a, b| a.0 == b.0];
    let origins = from.0.unwrap_or_else(|| {
        item_origins(
            &categories(old.0, old.1),
            &categories(new.0, new.1),
            &passes,
        )
    });
    let mut moves = reordered(old.0.len(), &origins, |i| {
        format!("/{slide}/object/{object}/categories/{i}")
    });
    // A series' numbers are compared category by category: read the new ones in
    // the old order, so that moving the categories too changes no series.
    let mut new_series = series(new.1);
    for (_, values) in &mut new_series {
        let moved = (0..old.0.len()).map(|was| {
            let now = origins.iter().position(|origin| *origin == Some(was));
            now.and_then(|i| values.get(i).copied().flatten())
        });
        *values = moved.collect();
    }
    let origins = from
        .1
        .unwrap_or_else(|| item_origins(&series(old.1), &new_series, &passes));
    moves.extend(reordered(old.1.len(), &origins, |i| {
        format!("/{slide}/object/{object}/series/{i}/name")
    }));
    moves
}

pub(super) fn chart_set_data(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.set_data";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let oid: String = req(C, p, "object")?;
    let categories: Vec<String> = req(C, p, "categories")?;
    let inputs: Vec<SeriesInput> = req(C, p, "series")?;
    check_categories(C, &categories)?;

    let chart = chart_mut(s, &sid, &oid, C)?;
    let new_series = build_series(
        C,
        categories.len(),
        inputs,
        Some(chart.series.as_slice()),
        false,
    )?;
    let from = (
        origins_param(
            C,
            p,
            "categories_from",
            chart.categories.len(),
            categories.len(),
        )?,
        origins_param(C, p, "series_from", chart.series.len(), new_series.len())?,
    );
    let same_data = *chart.categories == categories && *chart.series == new_series;
    let moves = chart_text_moves(
        (&sid, &oid),
        (chart.categories.as_slice(), chart.series.as_slice()),
        (&categories, &new_series),
        from,
    );
    // Equal rows that trade places change no data, but their translations move.
    if same_data && moves.iter().all(|(from, to)| to.as_ref() == Some(from)) {
        return Ok(Json::Null);
    }
    *chart.categories = categories;
    *chart.series = new_series;
    move_texts(&mut s.course, &moves);
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}

/// Replace the data with cells copied from a spreadsheet, or with CSV text. Each series
/// keeps the colours of the one it replaces, as in `chart.set_data`.
pub(super) fn chart_paste(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.paste";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let oid: String = req(C, p, "object")?;
    let cells: String = req(C, p, "text")?;
    if cells.len() > MAX_CELLS_TEXT {
        return Err(bad(
            C,
            format!("`text` is longer than {MAX_CELLS_TEXT} bytes"),
        ));
    }
    let comma = language_uses_decimal_comma(s.course.slides_language());
    let chart = chart_mut(s, &sid, &oid, C)?;
    let data = parse_chart_cells(&cells, comma)
        .ok_or_else(|| bad(C, "`text` has no numbers to put in the chart"))?;
    check_categories(C, &data.categories)?;
    let result = json!({
        "categories": data.categories.len(),
        "series": data.series.len(),
        "not_numbers": data.not_numbers,
        "truncated": data.truncated,
    });
    let inputs = data
        .series
        .into_iter()
        .map(|series| {
            let mut values = series.values;
            values.resize(data.categories.len(), None);
            SeriesInput {
                name: series.name,
                values,
                color: None,
                point_colors: None,
            }
        })
        .collect();
    let new_series = build_series(
        C,
        data.categories.len(),
        inputs,
        Some(chart.series.as_slice()),
        false,
    )?;
    let moves = chart_text_moves(
        (&sid, &oid),
        (chart.categories.as_slice(), chart.series.as_slice()),
        (&data.categories, &new_series),
        (None, None),
    );
    *chart.categories = data.categories;
    *chart.series = new_series;
    move_texts(&mut s.course, &moves);
    keep_valid(s, was_valid)?;
    Ok(result)
}

pub(super) fn chart_set_options(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.set_options";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let oid: String = req(C, p, "object")?;
    let map = obj(C, p)?;

    let chart_kind: Option<ChartKind> = opt(C, p, "chart_kind")?;
    let legend: Option<ChartLegendPosition> = opt(C, p, "legend")?;
    let labels = labels_param(C, p)?;
    let bold: Option<bool> = opt(C, p, "bold")?;
    let italic: Option<bool> = opt(C, p, "italic")?;
    let patterns: Option<bool> = opt(C, p, "patterns")?;
    let number_format: Option<ChartNumberFormat> = opt(C, p, "number_format")?;

    let parse_opt_label = |field: &str| -> Result<Option<Option<String>>> {
        let Some(v) = map.get(field) else {
            return Ok(None);
        };
        if v.is_null() {
            return Ok(Some(None));
        }
        let s: String =
            serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`{field}`: {e}")))?;
        check_label(C, field, &s)?;
        Ok(Some(Some(s)))
    };
    let parse_opt_affix = |field: &str| -> Result<Option<Option<String>>> {
        let Some(v) = map.get(field) else {
            return Ok(None);
        };
        if v.is_null() {
            return Ok(Some(None));
        }
        let s: String =
            serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`{field}`: {e}")))?;
        check_affix(C, field, &s)?;
        Ok(Some(normalize_opt_string(Some(s))))
    };
    let parse_opt_f64 = |field: &str| -> Result<Option<Option<f64>>> {
        let Some(v) = map.get(field) else {
            return Ok(None);
        };
        if v.is_null() {
            return Ok(Some(None));
        }
        let n: f64 =
            serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`{field}`: {e}")))?;
        if !n.is_finite() {
            return Err(bad(C, format!("`{field}` must be finite")));
        }
        Ok(Some(Some(n)))
    };
    let parse_opt_color = |field: &str| -> Result<Option<Option<Color>>> {
        let Some(v) = map.get(field) else {
            return Ok(None);
        };
        if v.is_null() {
            return Ok(Some(None));
        }
        let c: Color =
            serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`{field}`: {e}")))?;
        validate_color(C, &c)?;
        Ok(Some(Some(c)))
    };

    let title = parse_opt_label("title")?;
    let category_axis_title = parse_opt_label("category_axis_title")?;
    let value_axis_title = parse_opt_label("value_axis_title")?;
    let prefix = parse_opt_affix("prefix")?;
    let suffix = parse_opt_affix("suffix")?;
    let min = parse_opt_f64("min")?;
    let max = parse_opt_f64("max")?;
    let font = if let Some(v) = map.get("font") {
        if v.is_null() {
            Some(None)
        } else {
            let f: String =
                serde_json::from_value(v.clone()).map_err(|e| bad(C, format!("`font`: {e}")))?;
            Some(normalize_opt_string(Some(f)))
        }
    } else {
        None
    };
    let text_size = if let Some(v) = map.get("text_size") {
        if v.is_null() {
            Some(None)
        } else {
            let sz: f32 = serde_json::from_value(v.clone())
                .map_err(|e| bad(C, format!("`text_size`: {e}")))?;
            check_text_size(C, sz)?;
            Some(Some(sz))
        }
    } else {
        None
    };
    let text_color = parse_opt_color("text_color")?;
    let background = parse_opt_color("background")?;

    let chart = chart_mut(s, &sid, &oid, C)?;
    let next_min = min.unwrap_or(*chart.min);
    let next_max = max.unwrap_or(*chart.max);
    check_bounds(C, next_min, next_max)?;

    let mut changed = false;
    if let Some(v) = chart_kind
        && *chart.chart_kind != v
    {
        *chart.chart_kind = v;
        changed = true;
    }
    if let Some(v) = title
        && *chart.title != v
    {
        *chart.title = v;
        changed = true;
    }
    if let Some(v) = legend
        && *chart.legend != v
    {
        *chart.legend = v;
        changed = true;
    }
    if let Some(v) = category_axis_title
        && *chart.category_axis_title != v
    {
        *chart.category_axis_title = v;
        changed = true;
    }
    if let Some(v) = value_axis_title
        && *chart.value_axis_title != v
    {
        *chart.value_axis_title = v;
        changed = true;
    }
    if let Some((slice_labels, show_values)) = labels
        && (*chart.slice_labels, *chart.show_values) != (slice_labels, show_values)
    {
        *chart.slice_labels = slice_labels;
        *chart.show_values = show_values;
        changed = true;
    }
    if let Some(v) = bold
        && *chart.bold != v
    {
        *chart.bold = v;
        changed = true;
    }
    if let Some(v) = italic
        && *chart.italic != v
    {
        *chart.italic = v;
        changed = true;
    }
    if let Some(v) = patterns
        && *chart.patterns != v
    {
        *chart.patterns = v;
        changed = true;
    }
    if let Some(v) = number_format
        && *chart.number_format != v
    {
        *chart.number_format = v;
        changed = true;
    }
    if let Some(v) = prefix
        && *chart.prefix != v
    {
        *chart.prefix = v;
        changed = true;
    }
    if let Some(v) = suffix
        && *chart.suffix != v
    {
        *chart.suffix = v;
        changed = true;
    }
    if let Some(v) = min
        && *chart.min != v
    {
        *chart.min = v;
        changed = true;
    }
    if let Some(v) = max
        && *chart.max != v
    {
        *chart.max = v;
        changed = true;
    }
    if let Some(v) = font
        && *chart.font != v
    {
        *chart.font = v;
        changed = true;
    }
    if let Some(v) = text_size
        && *chart.text_size != v
    {
        *chart.text_size = v;
        changed = true;
    }
    if let Some(v) = text_color
        && *chart.text_color != v
    {
        *chart.text_color = v;
        changed = true;
    }
    if let Some(v) = background
        && *chart.background != v
    {
        *chart.background = v;
        changed = true;
    }

    if changed {
        keep_valid(s, was_valid)?;
    }
    Ok(Json::Null)
}

/// Before the first series of a pie gets its first colour: the slices that are automatic
/// stay so, one `null` each, where a colour alone would send them round the accents.
pub(super) fn keep_automatic_slices(
    series: &mut ChartSeries,
    color: Option<&Color>,
    categories: usize,
) {
    if series.color.is_none() && color.is_some() && series.point_colors.len() < categories {
        series.point_colors.resize(categories, None);
    }
}

pub(super) fn chart_set_series_color(s: &mut Session, p: &Json) -> Result<Json> {
    const C: &str = "chart.set_series_color";
    let was_valid = s.is_playable();
    let sid: String = req(C, p, "slide")?;
    let oid: String = req(C, p, "object")?;
    let series_idx: usize = req(C, p, "series")?;
    let point_idx: Option<usize> = opt(C, p, "point")?;
    // `null` clears the colour, as in the other commands.
    let color = match obj(C, p)?.get("color") {
        Some(Json::Null) => None,
        _ => own_color(C, req(C, p, "color")?)?,
    };

    let theme = s.course.theme.clone();
    let chart = chart_mut(s, &sid, &oid, C)?;
    let cat_len = chart.categories.len();
    let drawn = chart_own_colors(*chart.chart_kind, chart.series, cat_len, &theme);
    let item = chart
        .series
        .get_mut(series_idx)
        .ok_or_else(|| EngineError::NotFound(format!("no chart series {series_idx}")))?;

    match point_idx {
        None => {
            if item.color == color {
                return Ok(Json::Null);
            }
            if chart.chart_kind.is_pie_like() && series_idx == 0 {
                keep_automatic_slices(item, color.as_ref(), cat_len);
            }
            item.color = color;
        }
        Some(pi) => {
            if pi >= cat_len {
                return Err(EngineError::NotFound(format!("no chart category {pi}")));
            }
            // The slices before this one keep the colour they are drawn with.
            for idx in item.point_colors.len()..=pi {
                let kept = if chart.chart_kind.is_pie_like() && series_idx == 0 {
                    drawn.get(idx).cloned().flatten()
                } else {
                    None
                };
                item.point_colors.push(kept);
            }
            let slot = item
                .point_colors
                .get_mut(pi)
                .ok_or_else(|| EngineError::NotFound(format!("no chart category {pi}")))?;
            *slot = color;
            // A series without a colour of its own has automatic slices anyway.
            if item.color.is_none() && item.point_colors.iter().all(Option::is_none) {
                item.point_colors.clear();
            }
        }
    }
    keep_valid(s, was_valid)?;
    Ok(Json::Null)
}
