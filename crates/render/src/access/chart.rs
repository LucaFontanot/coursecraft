//! A chart for assistive technology: its data as a table, named by its title and
//! description. Series are the column headers and each category heads its row.

use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_SERIES, Chart, ChartType, Object, ObjectKind, Slide,
    format_chart_number, language_uses_decimal_comma,
};
use coursecraft_logic::Player;
use egui::{Rect, pos2};

use super::{AccessNode, AccessRole, object_item};
use crate::compose::DrawItem;

/// The chart's name: its title and the author's description, else the object's
/// name, else the word for a table.
pub(super) fn chart_label(player: &Player<'_>, object: &Object, chart: &Chart) -> String {
    let description = object
        .description
        .as_deref()
        .map(|text| player.display_text(text))
        .unwrap_or_default();
    let words: Vec<&str> = [chart.title.trim(), description.trim()]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect();
    if !words.is_empty() {
        words.join(", ")
    } else if object.name.trim().is_empty() {
        player.course().chrome_string("table").to_owned()
    } else {
        object.name.clone()
    }
}

/// The data of a chart the learner can press or drag, as a table after the control
/// itself. Does nothing for other objects.
pub(super) fn push_chart_data(
    player: &Player<'_>,
    slide: &Slide,
    items: &[DrawItem],
    object: &Object,
    nodes: &mut Vec<AccessNode>,
) {
    if let ObjectKind::Chart { chart } = &object.kind
        && !object.decorative
    {
        let key = format!("chart:{}:{}", slide.id, object.id);
        push_chart_nodes(player, items, object, chart, &key, nodes);
    }
}

/// Emit a table node, a row of series names, then one row per category.
pub(super) fn push_chart_nodes(
    player: &Player<'_>,
    items: &[DrawItem],
    object: &Object,
    chart: &Chart,
    key: &str,
    nodes: &mut Vec<AccessNode>,
) {
    let Some(item) = object_item(items, object) else {
        return;
    };
    let frame = item.rect;
    nodes.push(node(
        format!("{key}:table"),
        AccessRole::Table,
        chart_label(player, object, chart),
        frame,
    ));
    // A pie draws its first series only.
    let drawn = if chart.chart == ChartType::Pie {
        1
    } else {
        CHART_MAX_SERIES
    };
    let series = chart.series.len().min(drawn);
    let categories = chart.categories.len().min(CHART_MAX_CATEGORIES);
    let comma = language_uses_decimal_comma(player.course().slides_language());
    let rows = std::iter::once((String::new(), AccessRole::ColumnHeader)).chain(
        chart
            .categories
            .iter()
            .take(categories)
            .map(|name| (name.clone(), AccessRole::RowHeader)),
    );
    for (row, (name, role)) in rows.enumerate() {
        let line = part(frame, (row, categories.saturating_add(1)), (0, 1));
        nodes.push(node(
            format!("{key}:row:{row}"),
            AccessRole::Row,
            String::new(),
            line,
        ));
        let values = (0..series).map(|index| match row.checked_sub(1) {
            None => chart
                .series
                .get(index)
                .map_or_else(String::new, |series| series.name.clone()),
            Some(category) => chart
                .value(index, category)
                .map_or_else(String::new, |value| format_chart_number(value, comma)),
        });
        for (column, label) in std::iter::once(name).chain(values).enumerate() {
            // Only the first cell of a row names it.
            let role = if column > 0 && role == AccessRole::RowHeader {
                AccessRole::Cell
            } else {
                role
            };
            nodes.push(node(
                format!("{key}:cell:{row}:{column}"),
                role,
                label,
                part(line, (0, 1), (column, series.saturating_add(1))),
            ));
        }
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
