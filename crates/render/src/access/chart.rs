//! A chart for assistive technology: its data as a table. The first row names the
//! columns and each category heads its row, so a value is read with both.

use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_LABEL_BYTES, CHART_MAX_SERIES, ChartKind, ChartNumberMarks,
    ChartSeries, Course, Object, ObjectKind, fill, format_chart_share_in, format_chart_value_in,
    pie_slice_weights,
};
use coursecraft_logic::Player;
use egui::{Rect, pos2};

use super::{AccessNode, AccessRole, object_item, shown_description};
use crate::compose::DrawItem;

/// A value that has no share of the pie, as a negative one.
const NO_SHARE: &str = "\u{2014}";

fn kind_label(course: &Course, kind: ChartKind) -> &str {
    course.chrome_string(match kind {
        ChartKind::Column => "chartKindColumn",
        ChartKind::ColumnStacked => "chartKindColumnStacked",
        ChartKind::Bar => "chartKindBar",
        ChartKind::BarStacked => "chartKindBarStacked",
        ChartKind::Line => "chartKindLine",
        ChartKind::Pie => "chartKindPie",
        ChartKind::Doughnut => "chartKindDoughnut",
    })
}

/// The author's words with their variables, within the limit of a chart label.
fn shown(player: &Player<'_>, text: &str) -> String {
    let mut text = player.display_text(text);
    if text.len() > CHART_MAX_LABEL_BYTES {
        let mut end = CHART_MAX_LABEL_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// The author's description of the chart, when there is one.
fn description(player: &Player<'_>, object: &Object) -> Option<String> {
    shown_description(player, object)
        .filter(|text| !text.trim().is_empty())
        .map(|text| shown(player, text))
}

/// Whether the player's own sentence names a chart's table, and not the author's
/// description.
pub(super) fn named_by_player(player: &Player<'_>, object: &Object) -> bool {
    matches!(object.kind, ObjectKind::Chart { .. }) && description(player, object).is_none()
}

/// The name of the table: the author's description, or else the title and what kind of
/// chart it is, with how much data.
fn table_name(
    player: &Player<'_>,
    object: &Object,
    (kind, title): (ChartKind, Option<&str>),
    (series, categories): (usize, usize),
) -> String {
    if let Some(text) = description(player, object) {
        return text;
    }
    let course = player.course();
    let summary = fill(
        course.chrome_string("chartSummary"),
        &[
            ("kind", kind_label(course, kind)),
            ("series", &series.to_string()),
            ("categories", &categories.to_string()),
        ],
    );
    let title = title.map(|text| shown(player, text)).unwrap_or_default();
    if title.trim().is_empty() {
        summary
    } else {
        format!("{} \u{2014} {summary}", title.trim())
    }
}

/// The header of the column with each slice's share; never the same words as `series`.
fn share_header(course: &Course, series: &str) -> String {
    let same = |word: &str| word.trim().eq_ignore_ascii_case(series.trim());
    let share = course.chrome_string("chartShare");
    if !same(share) {
        return share.to_owned();
    }
    let percent = course.chrome_string("chartSharePercent");
    if same(percent) {
        format!("{share} (%)")
    } else {
        percent.to_owned()
    }
}

/// The value of a series at a category, when it is a number.
fn value_at(series: &ChartSeries, category: usize) -> Option<f64> {
    series
        .values
        .get(category)
        .copied()
        .flatten()
        .filter(|value| value.is_finite())
}

/// Emit the data of a chart: a table, a row of column names, then a row per category.
/// Does nothing for other objects and for a decorative chart.
pub(super) fn push_chart_nodes(
    player: &Player<'_>,
    items: &[DrawItem],
    object: &Object,
    key: &str,
    nodes: &mut Vec<AccessNode>,
) {
    let ObjectKind::Chart {
        chart_kind,
        title,
        categories,
        series,
        category_axis_title,
        number_format,
        prefix,
        suffix,
        ..
    } = &object.kind
    else {
        return;
    };
    if object.decorative {
        return;
    }
    let Some(item) = object_item(items, object) else {
        return;
    };
    let frame = item.rect;
    let course = player.course();
    let pie = chart_kind.is_pie_like();
    let categories = categories
        .get(..CHART_MAX_CATEGORIES)
        .unwrap_or(categories.as_slice());
    // A pie draws its first series only.
    let most_series = if pie { 1 } else { CHART_MAX_SERIES };
    let series = series.get(..most_series).unwrap_or(series.as_slice());
    let (slices, whole) = match series.first() {
        Some(one) if pie => pie_slice_weights(&one.values, categories.len()),
        _ => (Vec::new(), 0.0),
    };

    let mut name = table_name(
        player,
        object,
        (*chart_kind, title.as_deref()),
        (series.len(), categories.len()),
    );
    if pie && slices.is_empty() {
        let empty = course.chrome_string("chartNoPositiveData");
        if !empty.trim().is_empty() && !name.contains(empty) {
            name = format!("{name} \u{2014} {empty}");
        }
    }
    nodes.push(node(format!("{key}:table"), AccessRole::Table, name, frame));

    let first = category_axis_title
        .as_deref()
        .map(|text| shown(player, text))
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| course.chrome_string("chartCategory").to_owned());
    let mut header = vec![first];
    header.extend(series.iter().map(|one| shown(player, &one.name)));
    if pie {
        // The columns stay in place when there is no series.
        header.resize(2, String::new());
        header.push(share_header(
            course,
            header.last().map_or("", String::as_str),
        ));
    }
    let size = (categories.len().saturating_add(1), header.len());
    push_row(nodes, key, frame, size, 0, header);

    let marks = ChartNumberMarks::of(course.slides_language());
    let no_data = course.chrome_string("chartNoData");
    // The slices come in the order of the categories.
    let mut slices = slices.into_iter().peekable();
    for (category, words) in categories.iter().enumerate() {
        let mut cells = vec![shown(player, words)];
        cells.extend(series.iter().map(|one| {
            value_at(one, category).map_or_else(
                || no_data.to_owned(),
                |value| {
                    format_chart_value_in(
                        value,
                        *number_format,
                        prefix.as_deref(),
                        suffix.as_deref(),
                        marks,
                    )
                },
            )
        }));
        if pie {
            cells.resize(2, no_data.to_owned());
            let slice = slices.next_if(|(place, ..)| *place == category);
            let value = series.first().and_then(|one| value_at(one, category));
            cells.push(match (slice, value) {
                (Some((_, _, weight)), _) => format_chart_share_in(weight, whole, marks),
                (None, Some(_)) => NO_SHARE.to_owned(),
                (None, None) => no_data.to_owned(),
            });
        }
        push_row(nodes, key, frame, size, category.saturating_add(1), cells);
    }
}

/// One row of a table of `(rows, columns)`, and its cells, each over an even part of
/// the chart.
fn push_row(
    nodes: &mut Vec<AccessNode>,
    key: &str,
    frame: Rect,
    (rows, columns): (usize, usize),
    row: usize,
    cells: Vec<String>,
) {
    let line = part(frame, (row, rows), (0, 1));
    nodes.push(node(
        format!("{key}:row:{row}"),
        AccessRole::Row,
        String::new(),
        line,
    ));
    for (column, label) in cells.into_iter().enumerate() {
        let role = match (row, column) {
            (0, _) => AccessRole::ColumnHeader,
            (_, 0) => AccessRole::RowHeader,
            _ => AccessRole::Cell,
        };
        nodes.push(node(
            format!("{key}:cell:{row}:{column}"),
            role,
            label,
            part(line, (0, 1), (column, columns)),
        ));
    }
}

/// One even part of `frame`: `(index, count)` for the row and the column.
fn part(frame: Rect, (row, rows): (usize, usize), (column, columns): (usize, usize)) -> Rect {
    #[allow(clippy::cast_precision_loss)]
    let at = |index: usize, count: usize| index as f32 / count.max(1) as f32;
    Rect::from_min_max(
        pos2(
            frame.left() + frame.width() * at(column, columns),
            frame.top() + frame.height() * at(row, rows),
        ),
        pos2(
            frame.left() + frame.width() * at(column.saturating_add(1), columns),
            frame.top() + frame.height() * at(row.saturating_add(1), rows),
        ),
    )
}

fn node(key: String, role: AccessRole, label: String, rect: Rect) -> AccessNode {
    AccessNode {
        key,
        role,
        label,
        value: None,
        options: Vec::new(),
        checked: None,
        pressed: None,
        expanded: None,
        hint: None,
        parent: None,
        labelled_by: None,
        described_by: None,
        radio_group: None,
        disabled: false,
        current: false,
        target: None,
        rect,
        screen: false,
        lang: None,
    }
}
