//! Properties › Object › Chart: the chart's type, its numbers, series and look.

use super::{
    color_swatch_picker, inspector_row, inspector_section_header, is_committed, show_color_field,
};
use crate::tl;
use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_LABEL_CHARS, CHART_MAX_SERIES, Chart, ChartLabels, ChartLegend,
    ChartSeries, ChartType, Color, Theme, chart_data_to_tsv, parse_chart_cells, parse_chart_number,
};
use coursecraft_render::Icon;
use egui::{CornerRadius, DragValue, RichText, Stroke, StrokeKind, TextEdit, Ui};
use serde_json::{Value as Json, json};

/// Width of the category names and of one column of numbers.
const NAME_WIDTH: f32 = 96.0;
const VALUE_WIDTH: f32 = 68.0;

/// The section's edit buffers.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartDraft {
    pub title: String,
    pub size: f32,
    pub text_color: String,
    /// The data as the author types it. Row 0 holds the series names and column 0 the
    /// category names; the corner stays empty.
    pub cells: Vec<Vec<String>>,
    /// Whether the numbers above are written with a decimal comma.
    comma: bool,
    /// The field with the keyboard focus, as (widget, row, column).
    focus: Option<(egui::Id, usize, usize)>,
    /// What the last paste lost, until the next edit.
    lost: Option<PasteLoss>,
}

/// What a paste into a chart could not keep.
#[derive(Debug, Clone, PartialEq)]
struct PasteLoss {
    object: String,
    /// Cells that are no number, now gaps.
    not_numbers: usize,
    /// Whether cells past the chart's limits were left out.
    cut: bool,
}

/// A chart value as an editable text, with nothing rounded away.
fn value_text(value: f64, comma: bool) -> String {
    let text = value.to_string();
    if comma { text.replace('.', ",") } else { text }
}

impl ChartDraft {
    /// Fill the buffers from the chart.
    pub fn load(&mut self, chart: &Chart, comma: bool) {
        self.comma = comma;
        self.title.clone_from(&chart.title);
        self.size = chart.style.size;
        self.text_color.clone_from(&chart.style.color.0);
        let names = std::iter::once(String::new())
            .chain(chart.series.iter().map(|series| series.name.clone()))
            .collect();
        let rows = chart.categories.iter().enumerate().map(|(row, name)| {
            std::iter::once(name.clone())
                .chain((0..chart.series.len()).map(|series| {
                    chart
                        .value(series, row)
                        .map_or_else(String::new, |value| value_text(value, comma))
                }))
                .collect()
        });
        self.cells = std::iter::once(names).chain(rows).collect();
    }

    /// The categories and series the buffers hold. A cell that is no number keeps the
    /// chart's value. Colours stay with their column.
    fn data(&self, chart: &Chart, comma: bool) -> (Vec<String>, Vec<ChartSeries>) {
        let rows = self.cells.get(1..).unwrap_or_default();
        let name = |cell: Option<&String>| cell.map_or("", |c| c.trim()).to_owned();
        let categories = rows.iter().map(|row| name(row.first())).collect();
        let columns = self.cells.first().map_or(0, Vec::len);
        let series = (1..columns)
            .map(|column| {
                let index = column.saturating_sub(1);
                ChartSeries {
                    name: name(self.cells.first().and_then(|row| row.get(column))),
                    values: rows
                        .iter()
                        .enumerate()
                        .map(|(row, cells)| {
                            let text = cells.get(column).map_or("", |c| c.trim());
                            if text.is_empty() {
                                None
                            } else {
                                parse_chart_number(text, comma).or_else(|| chart.value(index, row))
                            }
                        })
                        .collect(),
                    color: chart.series.get(index).and_then(|s| s.color.clone()),
                }
            })
            .collect();
        (categories, series)
    }

    /// The command that stores the buffers' data, when it differs from the chart's.
    fn data_action(
        &self,
        slide: &str,
        object: &str,
        chart: &Chart,
        comma: bool,
    ) -> Option<(&'static str, Json)> {
        let (categories, series) = self.data(chart, comma);
        let same = categories
            .iter()
            .map(String::as_str)
            .eq(chart.categories.iter().map(|c| c.trim()))
            && series.len() == chart.series.len()
            && series
                .iter()
                .zip(&chart.series)
                .enumerate()
                .all(|(index, (new, old))| {
                    new.name == old.name.trim()
                        && new
                            .values
                            .iter()
                            .enumerate()
                            .all(|(row, value)| *value == chart.value(index, row))
                });
        (!same).then(|| {
            (
                "chart.set_data",
                json!({
                    "slide": slide,
                    "object": object,
                    "categories": categories,
                    "series": series,
                }),
            )
        })
    }

    /// Commands for what the author typed but did not commit yet.
    pub(super) fn pending(
        &self,
        slide: &str,
        object: &str,
        chart: &Chart,
        actions: &mut Vec<(&'static str, Json)>,
    ) {
        if self.title.trim() != chart.title.trim() {
            actions.push(options(
                slide,
                object,
                json!({ "title": self.title.trim() }),
            ));
        }
        actions.extend(self.data_action(slide, object, chart, self.comma));
    }
}

/// Whether pasted text is more than one cell.
fn is_block(text: &str) -> bool {
    let text = text.trim_end_matches(['\r', '\n']);
    text.contains(['\t', '\n'])
}

/// Write copied cells into the grid from (`row`, `column`) on. The grid grows up to
/// the chart's limits; cells past them are left out. A cell that is no number becomes
/// a gap where a number belongs. Returns how many did, and whether cells were left out.
fn fill_block(
    cells: &mut Vec<Vec<String>>,
    row: usize,
    column: usize,
    text: &str,
    comma: bool,
) -> (usize, bool) {
    let width = cells.first().map_or(1, Vec::len);
    let lines: Vec<Vec<&str>> = text
        .trim_end_matches(['\r', '\n'])
        .lines()
        .map(|line| line.split('\t').collect())
        .collect();
    let columns = lines.iter().map(Vec::len).max().unwrap_or(0);
    let (most_rows, most_columns) = (
        CHART_MAX_CATEGORIES.saturating_add(1),
        CHART_MAX_SERIES.saturating_add(1),
    );
    let (bottom, right) = (
        row.saturating_add(lines.len()),
        column.saturating_add(columns),
    );
    let cut = bottom > most_rows || right > most_columns;
    let width = width.max(right).min(most_columns);
    let height = cells.len().max(bottom).min(most_rows);
    cells.resize_with(height, Vec::new);
    for line in cells.iter_mut() {
        line.resize_with(width, String::new);
    }
    let mut not_numbers = 0_usize;
    for (line, (at_row, target)) in lines.iter().zip(cells.iter_mut().enumerate().skip(row)) {
        for (cell, (at_column, slot)) in line.iter().zip(target.iter_mut().enumerate().skip(column))
        {
            let text = cell.trim().trim_matches('"');
            if at_row > 0
                && at_column > 0
                && !text.is_empty()
                && parse_chart_number(text, comma).is_none()
            {
                not_numbers = not_numbers.saturating_add(1);
                slot.clear();
            } else {
                *slot = text.chars().take(CHART_MAX_LABEL_CHARS).collect();
            }
        }
    }
    (not_numbers, cut)
}

fn options(slide: &str, object: &str, mut patch: Json) -> (&'static str, Json) {
    if let Some(map) = patch.as_object_mut() {
        map.insert("slide".into(), json!(slide));
        map.insert("object".into(), json!(object));
    }
    ("chart.set_options", patch)
}

/// The name of a chart type.
fn type_label(kind: ChartType) -> &'static str {
    match kind {
        ChartType::Column => tl!("Column"),
        ChartType::Bar => tl!("Bar"),
        ChartType::Line => tl!("Line"),
        ChartType::Pie => tl!("Pie"),
    }
}

fn legend_label(legend: ChartLegend) -> &'static str {
    match legend {
        ChartLegend::None => tl!("None"),
        ChartLegend::Top => tl!("Top"),
        ChartLegend::Bottom => tl!("Bottom"),
        ChartLegend::Right => tl!("Right"),
    }
}

fn labels_label(labels: ChartLabels) -> &'static str {
    match labels {
        ChartLabels::None => tl!("None"),
        ChartLabels::Value => tl!("Value"),
        ChartLabels::Percent => tl!("Percent"),
    }
}

/// A row with a list of choices. Returns the one just picked.
fn choice_row<T: Copy + PartialEq>(
    ui: &mut Ui,
    label: &str,
    salt: &str,
    current: T,
    choices: &[T],
    name: fn(T) -> &'static str,
) -> Option<T> {
    let mut picked = None;
    inspector_row(ui, label, |ui| {
        egui::ComboBox::from_id_salt(salt)
            .selected_text(name(current))
            .show_ui(ui, |ui| {
                for choice in choices {
                    if ui
                        .selectable_label(*choice == current, name(*choice))
                        .clicked()
                        && *choice != current
                    {
                        picked = Some(*choice);
                    }
                }
            });
    });
    picked
}

/// The Chart section's rows.
#[allow(clippy::too_many_arguments)]
pub(super) fn show_chart_controls(
    ui: &mut Ui,
    draft: &mut ChartDraft,
    slide: &str,
    object: &str,
    chart: &Chart,
    comma: bool,
    theme: &Theme,
    ground: Option<&Color>,
    state_locked: bool,
    actions: &mut Vec<(&'static str, Json)>,
) {
    if state_locked {
        ui.label(
            RichText::new(tl!(crate::STATE_LOCK_TOOLTIP))
                .color(coursecraft_render::palette(ui.ctx()).text_secondary)
                .size(coursecraft_render::SIZE_SMALL),
        );
    }
    ui.add_enabled_ui(!state_locked, |ui| {
        use ChartType::{Bar, Column, Line, Pie};
        if let Some(kind) = choice_row(
            ui,
            "Type",
            "prop_chart_type",
            chart.chart,
            &[Column, Bar, Line, Pie],
            type_label,
        ) {
            actions.push(options(slide, object, json!({ "chart": kind })));
        }
        inspector_row(ui, "Title", |ui| {
            let width = ui.available_width().max(30.0);
            let field = crate::widgets::text_field_sized(
                ui,
                [width, coursecraft_render::CONTROL_COMPACT],
                TextEdit::singleline(&mut draft.title)
                    .align(egui::Align2::LEFT_CENTER)
                    .char_limit(CHART_MAX_LABEL_CHARS)
                    .id_salt("prop_chart_title"),
            );
            if is_committed(&field, ui) && draft.title.trim() != chart.title {
                actions.push(options(
                    slide,
                    object,
                    json!({ "title": draft.title.trim() }),
                ));
            }
        });
        if let Some(legend) = choice_row(
            ui,
            "Legend",
            "prop_chart_legend",
            chart.legend,
            &[
                ChartLegend::None,
                ChartLegend::Top,
                ChartLegend::Bottom,
                ChartLegend::Right,
            ],
            legend_label,
        ) {
            actions.push(options(slide, object, json!({ "legend": legend })));
        }
        // Only a pie has shares to write.
        let labels: &[ChartLabels] = if chart.chart == Pie {
            &[ChartLabels::None, ChartLabels::Value, ChartLabels::Percent]
        } else {
            &[ChartLabels::None, ChartLabels::Value]
        };
        if let Some(labels) = choice_row(
            ui,
            "Labels",
            "prop_chart_labels",
            chart.labels,
            labels,
            labels_label,
        ) {
            actions.push(options(slide, object, json!({ "labels": labels })));
        }
        inspector_row(ui, "Text size", |ui| {
            let field = ui.add(
                DragValue::new(&mut draft.size)
                    .speed(0.25)
                    .range(4.0..=200.0)
                    .suffix(" px"),
            );
            if (field.drag_stopped() || field.lost_focus())
                && (draft.size - chart.style.size).abs() > f32::EPSILON
            {
                actions.push(options(slide, object, json!({ "size": draft.size })));
            }
        });
        inspector_row(ui, "Text colour", |ui| {
            let (field, valid) =
                show_color_field(ui, "", &mut draft.text_color, "prop_chart_text_color");
            if is_committed(&field, ui) && valid && draft.text_color.trim() != chart.style.color.0 {
                actions.push(options(
                    slide,
                    object,
                    json!({ "color": draft.text_color.trim() }),
                ));
            }
        });

        ui.add_space(8.0);
        inspector_section_header(ui, "Data");
        show_data(ui, draft, slide, object, chart, comma, actions);

        ui.add_space(8.0);
        inspector_section_header(ui, "Series");
        show_series(
            ui, draft, slide, object, chart, comma, theme, ground, actions,
        );
    });
}

/// The grid of names and numbers, and the buttons under it.
fn show_data(
    ui: &mut Ui,
    draft: &mut ChartDraft,
    slide: &str,
    object: &str,
    chart: &Chart,
    comma: bool,
    actions: &mut Vec<(&'static str, Json)>,
) {
    let p = coursecraft_render::palette(ui.ctx());
    ui.label(
        RichText::new(tl!(
            "Paste cells from a spreadsheet into any field. In the empty corner they replace all the data."
        ))
        .color(p.text_secondary)
        .size(coursecraft_render::SIZE_SMALL),
    );
    let mut commit = false;
    let mut lost = None;
    let mut pasted = false;

    // Several cells pasted into one field spread over the grid.
    if let Some((id, row, column)) = draft.focus
        && ui.memory(|m| m.has_focus(id))
        && let Some(text) = take_block(ui)
    {
        let (not_numbers, cut) = if (row, column) == (0, 0) {
            let read = parse_chart_cells(&text, comma);
            actions.push((
                "chart.paste",
                json!({ "slide": slide, "object": object, "text": text }),
            ));
            read.map_or((0, false), |data| (data.not_numbers, data.truncated))
        } else {
            commit = true;
            fill_block(&mut draft.cells, row, column, &text, comma)
        };
        lost = (not_numbers > 0 || cut).then(|| PasteLoss {
            object: object.to_owned(),
            not_numbers,
            cut,
        });
        pasted = true;
    }

    let row_height = coursecraft_render::CONTROL_COMPACT;
    let rows = draft.cells.len();
    let mut focus = None;
    let mut remove = None;
    egui::ScrollArea::both()
        .id_salt("prop_chart_data")
        .max_height(280.0)
        .auto_shrink([false, true])
        .show_rows(ui, row_height, rows, |ui, range| {
            for row in range {
                let Some(cells) = draft.cells.get_mut(row) else {
                    continue;
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    for (column, text) in cells.iter_mut().enumerate() {
                        let field = cell_field(ui, text, (row, column), comma);
                        if field.has_focus() {
                            focus = Some((field.id, row, column));
                        }
                        if (row, column) == (0, 0) {
                            // The corner only takes pasted cells.
                            text.clear();
                        } else if is_committed(&field, ui) {
                            commit = true;
                        }
                    }
                    if row > 0
                        && crate::widgets::icon_button_danger(
                            ui,
                            Icon::X,
                            rows > 2,
                            tl!("Remove category"),
                        )
                        .clicked()
                    {
                        remove = Some(row);
                    }
                });
            }
        });
    draft.focus = focus;
    if let Some(row) = remove {
        draft.cells.remove(row);
        commit = true;
    }

    ui.horizontal_wrapped(|ui| {
        let categories = rows.saturating_sub(1);
        if crate::quiet_button_enabled(
            ui,
            tl!("Add category"),
            crate::QuietTone::Accent,
            categories < CHART_MAX_CATEGORIES,
            tl!("A chart can have at most 100 categories"),
        )
        .clicked()
        {
            let columns = draft.cells.first().map_or(1, Vec::len);
            let mut row = vec![String::new(); columns.max(1)];
            if let Some(name) = row.first_mut() {
                *name = crate::i18n::translate_with(
                    "Category {number}",
                    &[("number", &number(categories))],
                );
            }
            draft.cells.push(row);
            commit = true;
        }
        let series = chart.series.len();
        if crate::quiet_button_enabled(
            ui,
            tl!("Add series"),
            crate::QuietTone::Accent,
            series < CHART_MAX_SERIES,
            tl!("A chart can have at most 12 series"),
        )
        .clicked()
        {
            for (index, row) in draft.cells.iter_mut().enumerate() {
                row.push(if index == 0 {
                    crate::i18n::translate_with("Series {number}", &[("number", &number(series))])
                } else {
                    String::new()
                });
            }
            commit = true;
        }
        if crate::quiet_button(ui, tl!("Copy data"), crate::QuietTone::Secondary, true).clicked() {
            ui.ctx().copy_text(chart_data_to_tsv(chart, comma));
        }
    });

    let action = commit
        .then(|| draft.data_action(slide, object, chart, comma))
        .flatten();
    // The message stays until the data changes; leaving a field changes nothing.
    if pasted || action.is_some() {
        draft.lost = lost;
    }
    if let Some(lost) = draft.lost.as_ref().filter(|lost| lost.object == object) {
        let mut lines = Vec::new();
        if lost.not_numbers > 0 {
            lines.push(crate::i18n::translate_with(
                "Pasted cells that are not numbers, now empty: {count}",
                &[("count", &lost.not_numbers.to_string())],
            ));
        }
        if lost.cut {
            lines.push(tl!("Cells past 100 categories or 12 series were left out.").to_owned());
        }
        ui.label(
            RichText::new(lines.join("\n"))
                .color(p.danger)
                .size(coursecraft_render::SIZE_SMALL),
        );
    }

    match action {
        Some(action) => actions.push(action),
        // Nothing to store: a cell that is no number shows its value again.
        None if commit => draft.load(chart, comma),
        None => {}
    }
}

/// The number after `count`, as text.
fn number(count: usize) -> String {
    count.saturating_add(1).to_string()
}

/// The first paste of this frame that holds several cells, taken from the field.
fn take_block(ui: &Ui) -> Option<String> {
    ui.input_mut(|input| {
        let at = input
            .events
            .iter()
            .position(|event| matches!(event, egui::Event::Paste(text) if is_block(text)))?;
        match input.events.remove(at) {
            egui::Event::Paste(text) => Some(text),
            _ => None,
        }
    })
}

fn cell_field(
    ui: &mut Ui,
    text: &mut String,
    (row, column): (usize, usize),
    comma: bool,
) -> egui::Response {
    let is_value = row > 0 && column > 0;
    let wrong = is_value && !text.trim().is_empty() && parse_chart_number(text, comma).is_none();
    let mut edit = TextEdit::singleline(text)
        .id_salt(("prop_chart_cell", row, column))
        .char_limit(CHART_MAX_LABEL_CHARS)
        .align(if is_value {
            egui::Align2::RIGHT_CENTER
        } else {
            egui::Align2::LEFT_CENTER
        });
    if (row, column) == (0, 0) {
        edit = edit.hint_text(tl!("Paste cells"));
    }
    let width = if column == 0 { NAME_WIDTH } else { VALUE_WIDTH };
    let field =
        crate::widgets::text_field_sized(ui, [width, coursecraft_render::CONTROL_COMPACT], edit);
    let name = match (row, column) {
        (0, 0) => tl!("Paste cells").to_owned(),
        (0, _) => crate::i18n::translate_with(
            "Name of series {number}",
            &[("number", &number(column.saturating_sub(1)))],
        ),
        (_, 0) => crate::i18n::translate_with(
            "Name of category {number}",
            &[("number", &number(row.saturating_sub(1)))],
        ),
        _ => crate::i18n::translate_with(
            "Value of category {category}, series {series}",
            &[
                ("category", row.to_string().as_str()),
                ("series", column.to_string().as_str()),
            ],
        ),
    };
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(name));
    if wrong {
        let p = coursecraft_render::palette(ui.ctx());
        ui.painter().rect_stroke(
            field.rect,
            CornerRadius::same(4),
            Stroke::new(1.5, p.danger),
            StrokeKind::Outside,
        );
        return field.on_hover_text(tl!("Not a number"));
    }
    field
}

/// One row per series: its colour, and removing it.
#[allow(clippy::too_many_arguments)]
fn show_series(
    ui: &mut Ui,
    draft: &mut ChartDraft,
    slide: &str,
    object: &str,
    chart: &Chart,
    comma: bool,
    theme: &Theme,
    ground: Option<&Color>,
    actions: &mut Vec<(&'static str, Json)>,
) {
    if chart.chart == ChartType::Pie {
        let p = coursecraft_render::palette(ui.ctx());
        ui.label(
            RichText::new(tl!(
                "A pie shows the first series. Its slices take theme colours."
            ))
            .color(p.text_secondary)
            .size(coursecraft_render::SIZE_SMALL),
        );
    }
    let own: Vec<Option<Color>> = chart.series.iter().map(|s| s.color.clone()).collect();
    let colors = coursecraft_course::chart_colors_on(theme, &own, ground);
    let mut remove = None;
    for (index, series) in chart.series.iter().enumerate() {
        let name = if series.name.trim().is_empty() {
            crate::i18n::translate_with("Series {number}", &[("number", &number(index))])
        } else {
            series.name.clone()
        };
        inspector_row(ui, &name, |ui| {
            ui.horizontal(|ui| {
                let mut color = |value: Json| {
                    actions.push((
                        "chart.set_series",
                        json!({ "slide": slide, "object": object, "index": index, "color": value }),
                    ));
                };
                if chart.chart != ChartType::Pie {
                    let mut hex = colors
                        .get(index)
                        .map_or_else(String::new, |color| color.0.clone());
                    if color_swatch_picker(ui, &mut hex, ("prop_chart_series", index), 18.0, 4)
                        && coursecraft_render::parse_color(&Color(hex.trim().to_owned())).is_some()
                    {
                        color(json!(hex.trim()));
                    }
                    if series.color.is_none() {
                        ui.label(tl!("Automatic"));
                    } else if crate::quiet_button(
                        ui,
                        tl!("Automatic"),
                        crate::QuietTone::Secondary,
                        true,
                    )
                    .on_hover_text(tl!("Take a colour from the theme"))
                    .clicked()
                    {
                        color(Json::Null);
                    }
                }
                if crate::widgets::icon_button_danger(
                    ui,
                    Icon::X,
                    chart.series.len() > 1,
                    tl!("Remove series"),
                )
                .clicked()
                {
                    remove = Some(index);
                }
            });
        });
    }
    // Colours stay with their series, so the change goes from the chart, not the grid.
    if let Some(index) = remove {
        let (categories, mut series) = draft.data(chart, comma);
        if index < series.len() {
            series.remove(index);
        }
        actions.push((
            "chart.set_data",
            json!({
                "slide": slide, "object": object, "categories": categories, "series": series,
            }),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::{ChartDraft, fill_block, is_block};
    use coursecraft_course::Chart;

    fn chart() -> Chart {
        serde_json::from_value(serde_json::json!({
            "chart": "column",
            "categories": ["A", "B"],
            "series": [{ "name": "S", "values": [1.5, null], "color": "#0B7F72" }]
        }))
        .expect("chart")
    }

    #[test]
    fn the_grid_holds_the_data_and_stores_only_a_change() {
        let chart = chart();
        let mut draft = ChartDraft::default();
        draft.load(&chart, true);
        assert_eq!(draft.cells, [["", "S"], ["A", "1,5"], ["B", ""]]);
        assert!(draft.data_action("s", "o", &chart, true).is_none());

        draft.cells[2][1] = "word".into();
        assert!(
            draft.data_action("s", "o", &chart, true).is_none(),
            "a word is no number: the old value stays"
        );
        draft.cells[2][1] = "2,25".into();
        let (id, params) = draft.data_action("s", "o", &chart, true).expect("change");
        assert_eq!(id, "chart.set_data");
        assert_eq!(
            params["series"][0]["values"],
            serde_json::json!([1.5, 2.25])
        );
        assert_eq!(params["series"][0]["color"], "#0B7F72");
    }

    #[test]
    fn a_pasted_block_grows_the_grid_up_to_the_limits() {
        assert!(is_block("1\t2") && is_block("1\n2"));
        assert!(!is_block("12\r\n"), "one cell is typed text");
        let mut draft = ChartDraft::default();
        draft.load(&chart(), false);
        let kept = fill_block(&mut draft.cells, 2, 1, "7\t8\r\n9\t10\r\n", false);
        assert_eq!(kept, (0, false));
        assert_eq!(
            draft.cells,
            [
                ["", "S", ""],
                ["A", "1.5", ""],
                ["B", "7", "8"],
                ["", "9", "10"]
            ]
        );
        fill_block(&mut draft.cells, 1, 1, &"1\t".repeat(500), false);
        fill_block(&mut draft.cells, 1, 1, &"1\n".repeat(500), false);
        assert_eq!(draft.cells.len(), 101);
        assert!(draft.cells.iter().all(|row| row.len() == 13));
    }

    #[test]
    fn a_pasted_word_becomes_a_gap_and_is_counted() {
        let chart = chart();
        let mut draft = ChartDraft::default();
        draft.load(&chart, false);
        let lost = fill_block(&mut draft.cells, 1, 0, "North\tn/a\nSouth\t4", false);
        assert_eq!(lost, (1, false));
        let (_, params) = draft.data_action("s", "o", &chart, false).expect("change");
        assert_eq!(
            params["series"][0]["values"],
            serde_json::json!([null, 4.0]),
            "the old 1.5 is gone"
        );
        assert!(fill_block(&mut draft.cells, 100, 1, "1\n2", false).1);
    }
}
