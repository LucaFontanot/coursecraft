//! Chart Data Grid modal editor.
//!
//! Opens from Chart Tools › Edit Data…, Properties › Object › Chart › Edit data…,
//! or double-clicking a chart on the canvas. Holds editable plain labels and
//! numbers (empty cell = gap, never `0`) and commits in one `chart.set_data`
//! undo step when the author clicks Apply.

use crate::Editor;
use crate::dialog::{Action, Actions, Dialog};
use coursecraft_course::{
    CHART_MAX_CATEGORIES, CHART_MAX_SERIES, ChartKind, ChartNumberFormat, ChartSeries, Color,
    ObjectKind, Theme, chart_default_series_color,
};
use coursecraft_render::{CONTROL_COMPACT, Icon, RADIUS_SM, SIZE_SMALL, palette};
use egui::{CornerRadius, ScrollArea, Stroke, StrokeKind, TextEdit, vec2};
use serde_json::json;

const MIN_CAT_COL_W: f32 = 180.0;
const MIN_VAL_COL_W: f32 = 136.0;
const ROW_CTRL_W: f32 = 96.0;
const COL_GAP: f32 = 8.0;

/// One editable series column in the Chart Data Grid.
#[derive(Debug, Clone, PartialEq)]
pub struct EditableSeries {
    pub name: String,
    pub color: Color,
    /// Per-category slice colours preserved across reorder/delete/add (pie/doughnut).
    pub point_colors: Vec<Color>,
    /// Cell text per category; empty string represents `None` (a gap, never `0`).
    pub cells: Vec<String>,
}

/// Result of parsing spreadsheet TSV or CSV text.
#[derive(Debug, Clone, PartialEq)]
pub struct ParsedGrid {
    pub has_header: bool,
    pub series_names: Vec<String>,
    pub categories: Vec<String>,
    /// Column-major: `columns[series_idx][cat_idx]`, `""` for gaps.
    pub columns: Vec<Vec<String>>,
    pub truncated_rows: bool,
    pub truncated_cols: bool,
}

/// Open Chart Data Grid modal state stored on [`crate::ui_state::UiState`].
#[derive(Debug, Clone, PartialEq)]
pub struct ChartDataEditor {
    pub slide_id: String,
    pub object_id: String,
    pub chart_kind: ChartKind,
    pub number_format: ChartNumberFormat,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub categories: Vec<String>,
    pub series: Vec<EditableSeries>,
    pub paste_box_open: bool,
    pub paste_text: String,
    pub status_note: Option<String>,
}

/// Error returned when a chart grid cell contains non-numeric or non-finite text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidNumber;

/// Parse one editable cell string into an optional finite `f64`.
///
/// Blank/whitespace returns `Ok(None)` (gap, never `0`). Non-finite values and
/// non-numeric strings return `Err(InvalidNumber)`.
pub fn parse_cell(raw: &str) -> Result<Option<f64>, InvalidNumber> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let normalized = trimmed.replace(',', "");
    match normalized.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok(Some(v)),
        _ => Err(InvalidNumber),
    }
}

fn is_gap_token(raw: &str) -> bool {
    let t = raw.trim();
    t.is_empty() || t == "-" || t.eq_ignore_ascii_case("N/A") || t.eq_ignore_ascii_case("#N/A")
}

fn split_csv_line(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut chars = line.chars().peekable();
    let mut in_quotes = false;
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    let _ = chars.next();
                    cur.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cur.push(ch);
            }
        } else if ch == '"' && cur.is_empty() {
            in_quotes = true;
        } else if ch == ',' {
            fields.push(cur.trim().to_owned());
            cur.clear();
        } else {
            cur.push(ch);
        }
    }
    fields.push(cur.trim().to_owned());
    fields
}

/// Parse pasted TSV (Excel, Google Sheets, Calc) or CSV text into a bounded grid.
///
/// Automatically detects a header row when row 0's value columns are non-numeric
/// labels. Blank cells and `"-"`, `"N/A"`, `"#N/A"` become `""` (`None` gap).
/// Clamps to [`CHART_MAX_CATEGORIES`] rows and [`CHART_MAX_SERIES`] series.
#[must_use]
pub fn parse_spreadsheet_paste(text: &str) -> ParsedGrid {
    let cleaned = text.replace("\r\n", "\n").replace('\r', "\n");
    let raw_lines: Vec<&str> = cleaned
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if raw_lines.is_empty() {
        return ParsedGrid {
            has_header: false,
            series_names: Vec::new(),
            categories: Vec::new(),
            columns: Vec::new(),
            truncated_rows: false,
            truncated_cols: false,
        };
    }

    let use_tabs = raw_lines.iter().any(|l| l.contains('\t'));
    let rows: Vec<Vec<String>> = raw_lines
        .iter()
        .map(|line| {
            if use_tabs {
                line.split('\t').map(|s| s.trim().to_owned()).collect()
            } else if line.contains(',') {
                split_csv_line(line)
            } else {
                vec![line.trim().to_owned()]
            }
        })
        .collect();

    let max_cols = rows.iter().map(Vec::len).max().unwrap_or(0);
    if max_cols == 0 {
        return ParsedGrid {
            has_header: false,
            series_names: Vec::new(),
            categories: Vec::new(),
            columns: Vec::new(),
            truncated_rows: false,
            truncated_cols: false,
        };
    }

    // Header row: row 0 has value columns and none of its non-gap value cells parse as numbers.
    let has_header = rows.first().is_some_and(|r| {
        if r.len() < 2 {
            return false;
        }
        let val_cells: Vec<&str> = r.iter().skip(1).map(String::as_str).collect();
        let any_non_gap = val_cells.iter().any(|c| !is_gap_token(c));
        any_non_gap
            && val_cells
                .iter()
                .all(|c| is_gap_token(c) || parse_cell(c).is_err())
    });

    let total_val_cols = max_cols.saturating_sub(1).max(1);
    let truncated_cols = total_val_cols > CHART_MAX_SERIES;
    let series_count = total_val_cols.min(CHART_MAX_SERIES);

    let data_start = usize::from(has_header);
    let total_data_rows = rows.len().saturating_sub(data_start);
    let truncated_rows = total_data_rows > CHART_MAX_CATEGORIES;
    let cat_count = total_data_rows.min(CHART_MAX_CATEGORIES);

    let mut series_names = Vec::with_capacity(series_count);
    for s in 0..series_count {
        let name = if has_header {
            rows.first()
                .and_then(|r| r.get(s + 1))
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| format!("Series {}", s + 1))
        } else {
            format!("Series {}", s + 1)
        };
        series_names.push(name);
    }

    let mut categories = Vec::with_capacity(cat_count);
    let mut columns: Vec<Vec<String>> = vec![Vec::with_capacity(cat_count); series_count];
    for r_idx in 0..cat_count {
        let row = rows.get(data_start + r_idx);
        let cat = row
            .and_then(|r| r.first())
            .map(|s| s.trim().to_owned())
            .unwrap_or_default();
        categories.push(cat);
        for (s, col) in columns.iter_mut().enumerate() {
            let raw = row
                .and_then(|r| r.get(s + 1))
                .map(String::as_str)
                .unwrap_or("");
            let cell = if is_gap_token(raw) {
                String::new()
            } else {
                raw.trim().to_owned()
            };
            col.push(cell);
        }
    }

    ParsedGrid {
        has_header,
        series_names,
        categories,
        columns,
        truncated_rows,
        truncated_cols,
    }
}

fn format_num_for_cell(value: Option<f64>) -> String {
    let Some(v) = value else {
        return String::new();
    };
    if !v.is_finite() {
        return String::new();
    }
    if v == 0.0 {
        return "0".to_owned();
    }
    let rounded = v.round();
    if v.abs() < 1e15 && (v - rounded).abs() <= 1e-9 * v.abs().max(1.0) {
        format!("{rounded:.0}")
    } else {
        format!("{v}")
    }
}

impl ChartDataEditor {
    /// Build an editor snapshot from a slide chart object.
    #[must_use]
    pub fn from_object(slide_id: String, object_id: String, kind: &ObjectKind) -> Option<Self> {
        let ObjectKind::Chart {
            chart_kind,
            categories,
            series,
            number_format,
            prefix,
            suffix,
            ..
        } = kind
        else {
            return None;
        };
        let cat_len = categories.len();
        let editable_series = series
            .iter()
            .map(|s: &ChartSeries| {
                let mut cells: Vec<String> = s
                    .values
                    .iter()
                    .take(cat_len)
                    .copied()
                    .map(format_num_for_cell)
                    .collect();
                cells.resize(cat_len, String::new());
                EditableSeries {
                    name: s.name.clone(),
                    color: s.color.clone(),
                    point_colors: s.point_colors.clone(),
                    cells,
                }
            })
            .collect();
        Some(Self {
            slide_id,
            object_id,
            chart_kind: *chart_kind,
            number_format: *number_format,
            prefix: prefix.clone(),
            suffix: suffix.clone(),
            categories: categories.clone(),
            series: editable_series,
            paste_box_open: false,
            paste_text: String::new(),
            status_note: None,
        })
    }

    /// True if every value cell parses as either blank (`None`) or a finite `f64`.
    #[must_use]
    pub fn all_cells_valid(&self) -> bool {
        self.series
            .iter()
            .all(|s| s.cells.iter().all(|c| parse_cell(c).is_ok()))
    }

    /// Count of invalid numeric cells currently in the grid.
    #[must_use]
    pub fn invalid_cell_count(&self) -> usize {
        self.series
            .iter()
            .flat_map(|s| s.cells.iter())
            .filter(|c| parse_cell(c).is_err())
            .count()
    }

    /// Apply a parsed spreadsheet grid, preserving existing series colours.
    pub fn apply_paste(&mut self, parsed: ParsedGrid, theme: &Theme) -> bool {
        if parsed.categories.is_empty() || parsed.series_names.is_empty() {
            self.status_note = Some(tl!("No rows found to paste").to_owned());
            return false;
        }
        let cat_len = parsed.categories.len();
        let old_colors: Vec<Color> = self.series.iter().map(|s| s.color.clone()).collect();
        let old_points: Vec<Vec<Color>> =
            self.series.iter().map(|s| s.point_colors.clone()).collect();
        self.categories = parsed.categories;
        self.series = parsed
            .series_names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let mut cells = parsed.columns.get(i).cloned().unwrap_or_default();
                cells.resize(cat_len, String::new());
                let color = old_colors
                    .get(i)
                    .cloned()
                    .unwrap_or_else(|| chart_default_series_color(theme, i));
                let point_colors = if let Some(mut pts) = old_points.get(i).cloned() {
                    if !pts.is_empty() {
                        if pts.len() < cat_len {
                            for idx in pts.len()..cat_len {
                                pts.push(chart_default_series_color(theme, idx));
                            }
                        } else {
                            pts.truncate(cat_len);
                        }
                    }
                    pts
                } else if self.chart_kind.is_pie_like() {
                    (0..cat_len)
                        .map(|idx| chart_default_series_color(theme, idx))
                        .collect()
                } else {
                    Vec::new()
                };
                EditableSeries {
                    name,
                    color,
                    point_colors,
                    cells,
                }
            })
            .collect();
        self.status_note = if parsed.truncated_rows && parsed.truncated_cols {
            Some(crate::i18n::translate_with(
                "Pasted grid was trimmed to {rows} categories and {cols} series.",
                &[
                    ("rows", &CHART_MAX_CATEGORIES.to_string()),
                    ("cols", &CHART_MAX_SERIES.to_string()),
                ],
            ))
        } else if parsed.truncated_rows {
            Some(crate::i18n::translate_with(
                "Pasted grid was trimmed to {rows} categories.",
                &[("rows", &CHART_MAX_CATEGORIES.to_string())],
            ))
        } else if parsed.truncated_cols {
            Some(crate::i18n::translate_with(
                "Pasted grid was trimmed to {cols} series.",
                &[("cols", &CHART_MAX_SERIES.to_string())],
            ))
        } else {
            None
        };
        true
    }

    /// Add one category row at the end (clamped at [`CHART_MAX_CATEGORIES`]).
    pub fn add_category(&mut self, theme: &Theme) -> bool {
        if self.categories.len() >= CHART_MAX_CATEGORIES {
            return false;
        }
        let next_idx = self.categories.len();
        self.categories.push(format!("Category {}", next_idx + 1));
        for s in &mut self.series {
            s.cells.push(String::new());
            if !s.point_colors.is_empty() || self.chart_kind.is_pie_like() {
                s.point_colors
                    .push(chart_default_series_color(theme, next_idx));
            }
        }
        true
    }

    /// Delete category row `idx` (refuses when only 1 category remains).
    pub fn delete_category(&mut self, idx: usize) -> bool {
        if self.categories.len() <= 1 || idx >= self.categories.len() {
            return false;
        }
        self.categories.remove(idx);
        for s in &mut self.series {
            if idx < s.cells.len() {
                s.cells.remove(idx);
            }
            if idx < s.point_colors.len() {
                s.point_colors.remove(idx);
            }
        }
        true
    }

    /// Move category row `idx` by `delta` (-1 = up, +1 = down), carrying slice colours along.
    pub fn move_category(&mut self, idx: usize, delta: isize) -> bool {
        let len = self.categories.len();
        let Ok(target) = usize::try_from(idx as isize + delta) else {
            return false;
        };
        if idx >= len || target >= len || idx == target {
            return false;
        }
        self.categories.swap(idx, target);
        for s in &mut self.series {
            if idx < s.cells.len() && target < s.cells.len() {
                s.cells.swap(idx, target);
            }
            if !s.point_colors.is_empty() {
                let need = idx.max(target) + 1;
                if s.point_colors.len() >= need {
                    s.point_colors.swap(idx, target);
                }
            }
        }
        true
    }

    /// Add one series column at the end (clamped at [`CHART_MAX_SERIES`]).
    pub fn add_series(&mut self, theme: &Theme) -> bool {
        if self.series.len() >= CHART_MAX_SERIES {
            return false;
        }
        let next_idx = self.series.len();
        let cat_len = self.categories.len();
        let point_colors = if self.chart_kind.is_pie_like() {
            (0..cat_len)
                .map(|i| chart_default_series_color(theme, i))
                .collect()
        } else {
            Vec::new()
        };
        self.series.push(EditableSeries {
            name: format!("Series {}", next_idx + 1),
            color: chart_default_series_color(theme, next_idx),
            point_colors,
            cells: vec![String::new(); cat_len],
        });
        true
    }

    /// Delete series column `idx` (refuses when only 1 series remains).
    pub fn delete_series(&mut self, idx: usize) -> bool {
        if self.series.len() <= 1 || idx >= self.series.len() {
            return false;
        }
        self.series.remove(idx);
        true
    }

    /// Move series column `idx` by `delta` (-1 = left, +1 = right).
    pub fn move_series(&mut self, idx: usize, delta: isize) -> bool {
        let len = self.series.len();
        let Ok(target) = usize::try_from(idx as isize + delta) else {
            return false;
        };
        if idx >= len || target >= len || idx == target {
            return false;
        }
        self.series.swap(idx, target);
        true
    }

    /// Build the `chart.set_data` JSON payload if every cell parses cleanly.
    #[must_use]
    pub fn to_command_params(&self) -> Option<serde_json::Value> {
        if !self.all_cells_valid() {
            return None;
        }
        let cat_len = self.categories.len();
        let mut series_json = Vec::with_capacity(self.series.len());
        for s in &self.series {
            let mut values = Vec::with_capacity(cat_len);
            for i in 0..cat_len {
                let raw = s.cells.get(i).map(String::as_str).unwrap_or("");
                let v = parse_cell(raw).ok()?;
                values.push(v);
            }
            let mut obj = serde_json::Map::new();
            obj.insert("name".to_owned(), json!(s.name));
            obj.insert("values".to_owned(), json!(values));
            obj.insert("color".to_owned(), json!(s.color));
            if !s.point_colors.is_empty() {
                let mut pts = s.point_colors.clone();
                pts.truncate(cat_len);
                obj.insert("point_colors".to_owned(), json!(pts));
            }
            series_json.push(serde_json::Value::Object(obj));
        }
        Some(json!({
            "slide": self.slide_id,
            "object": self.object_id,
            "categories": self.categories,
            "series": series_json,
        }))
    }
}

/// Open the Chart Data Grid modal for a specific chart object.
pub fn open(editor: &mut Editor, slide_id: &str, object_id: &str) {
    if editor.editing_custom_state().is_some() {
        editor.set_status(tl!(crate::STATE_LOCK_TOOLTIP));
        return;
    }
    let Some(slide) = editor.session.course.slide(slide_id) else {
        return;
    };
    let Some((object, _)) = slide.object(object_id) else {
        return;
    };
    if let Some(state) =
        ChartDataEditor::from_object(slide_id.to_owned(), object_id.to_owned(), &object.kind)
    {
        editor.ui.chart_data = Some(state);
    }
}

/// Open the Chart Data Grid modal for the currently selected chart object.
pub fn open_selected(editor: &mut Editor) {
    let slide_id = editor.selection.slide.clone();
    let Some(object_id) = editor.selection.object.clone() else {
        return;
    };
    if editor.selection.is_multi() {
        return;
    }
    open(editor, &slide_id, &object_id);
}

fn format_affix_badge(
    number_format: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> String {
    let fmt_name = match number_format {
        ChartNumberFormat::Auto => tl!("Auto"),
        ChartNumberFormat::Integer => tl!("Integer"),
        ChartNumberFormat::Decimal => tl!("Decimal"),
        ChartNumberFormat::Percent => tl!("Percent"),
    };
    let pre = prefix.unwrap_or("").trim();
    let suf = suffix.unwrap_or("").trim();
    if pre.is_empty() && suf.is_empty() {
        fmt_name.to_owned()
    } else {
        format!("{fmt_name} · {pre}…{suf}")
    }
}

/// Show the floating Chart Data Grid modal when open.
pub fn show_window(editor: &mut Editor, ctx: &egui::Context) {
    let Some(mut state) = editor.ui.chart_data.take() else {
        return;
    };
    let theme = editor.session.course.theme.clone();
    let mut keep_open = true;
    let mut apply_params: Option<serde_json::Value> = None;

    // Paste shortcut when no TextEdit inside the grid is holding focus.
    if !ctx.egui_wants_keyboard_input() {
        let pasted = ctx.input(|input| {
            input.events.iter().find_map(|ev| match ev {
                egui::Event::Paste(text) if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            })
        });
        if let Some(text) = pasted {
            let parsed = parse_spreadsheet_paste(&text);
            state.apply_paste(parsed, &theme);
        }
    }

    let p = palette(ctx);
    let rtl = crate::i18n::is_rtl();
    let mut dialog_open = true;
    let _ = Dialog::new(tl!("Chart data"), egui::Id::unique("chart_data_dialog"))
        .open(&mut dialog_open)
        .default_size(vec2(720.0, 480.0))
        .resizable(true)
        .fills()
        .show_with_footer(ctx, |d| {
            d.body(|ui| {
                // Toolbar row: add category, add series, paste, format hint.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    let can_add_cat = state.categories.len() < CHART_MAX_CATEGORIES;
                    if ui
                        .add_enabled(can_add_cat, egui::Button::new(tl!("Add category")))
                        .on_disabled_hover_text(tl!("Maximum number of categories reached"))
                        .clicked()
                    {
                        state.add_category(&theme);
                    }
                    let can_add_series = state.series.len() < CHART_MAX_SERIES;
                    if ui
                        .add_enabled(can_add_series, egui::Button::new(tl!("Add series")))
                        .on_disabled_hover_text(tl!("Maximum number of series reached"))
                        .clicked()
                    {
                        state.add_series(&theme);
                    }
                    if ui
                        .button(tl!("Paste from spreadsheet"))
                        .on_hover_text(tl!("Paste tab- or comma-separated data from a spreadsheet"))
                        .clicked()
                    {
                        state.paste_box_open = !state.paste_box_open;
                    }
                    let badge = format_affix_badge(
                        state.number_format,
                        state.prefix.as_deref(),
                        state.suffix.as_deref(),
                    );
                    ui.label(
                        egui::RichText::new(badge)
                            .size(SIZE_SMALL)
                            .color(p.text_secondary),
                    );
                });

                if state.paste_box_open {
                    ui.add_space(6.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new(tl!(
                                "Paste tab-separated or CSV rows below, then choose Replace grid"
                            ))
                            .size(SIZE_SMALL)
                            .color(p.text_secondary),
                        );
                        crate::widgets::text_field(
                            ui,
                            TextEdit::multiline(&mut state.paste_text)
                                .desired_rows(4)
                                .desired_width(f32::INFINITY)
                                .id_salt("chart_data_paste_input"),
                        );
                        ui.horizontal(|ui| {
                            let can_replace = !state.paste_text.trim().is_empty();
                            if ui
                                .add_enabled(can_replace, egui::Button::new(tl!("Replace grid")))
                                .on_disabled_hover_text(tl!("Paste spreadsheet data first"))
                                .clicked()
                            {
                                let parsed = parse_spreadsheet_paste(&state.paste_text);
                                if state.apply_paste(parsed, &theme) {
                                    state.paste_text.clear();
                                    state.paste_box_open = false;
                                }
                            }
                            if ui.button(tl!("Close")).clicked() {
                                state.paste_box_open = false;
                            }
                        });
                    });
                }

                ui.add_space(8.0);

                // Grid rows (plain horizontal rows avoid egui::Grid's RTL panic).
                let mut move_cat: Option<(usize, isize)> = None;
                let mut del_cat: Option<usize> = None;
                let mut move_ser: Option<(usize, isize)> = None;
                let mut del_ser: Option<usize> = None;
                let can_del_cat = state.categories.len() > 1;
                let can_del_ser = state.series.len() > 1;
                let series_count = state.series.len();
                let cat_count = state.categories.len();
                let arrow_prev = crate::i18n::mirror_icon(Icon::ArrowLeft);
                let arrow_next = crate::i18n::mirror_icon(Icon::ArrowRight);

                ScrollArea::both()
                    .id_salt("chart_data_grid_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let row_h = CONTROL_COMPACT;
                        let total_w = ROW_CTRL_W
                            + COL_GAP
                            + MIN_CAT_COL_W
                            + series_count as f32 * (COL_GAP + MIN_VAL_COL_W);

                        // Place cell rect `col` (0 = row controls, 1 = category, 2.. = series),
                        // mirrored horizontally when the UI language is right-to-left.
                        let cell_rect = |row_rect: egui::Rect, col_x: f32, col_w: f32| {
                            let x = if rtl {
                                row_rect.right() - col_x - col_w
                            } else {
                                row_rect.left() + col_x
                            };
                            egui::Rect::from_min_size(
                                egui::pos2(x, row_rect.top()),
                                vec2(col_w, row_h),
                            )
                        };
                        let series_x = |s_idx: usize| {
                            ROW_CTRL_W
                                + COL_GAP
                                + MIN_CAT_COL_W
                                + COL_GAP
                                + s_idx as f32 * (MIN_VAL_COL_W + COL_GAP)
                        };
                        let cat_x = ROW_CTRL_W + COL_GAP;
                        let ctrl_x = 0.0_f32;

                        // Series column control row (move earlier/later, delete).
                        let (ctrl_row, _) =
                            ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::hover());
                        for s_idx in 0..series_count {
                            let rect = cell_rect(ctrl_row, series_x(s_idx), MIN_VAL_COL_W);
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(rect)
                                    .layout(crate::i18n::row_layout()),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if crate::widgets::icon_button_enabled(
                                        ui,
                                        arrow_prev,
                                        s_idx > 0,
                                        tl!("Move series earlier"),
                                    )
                                    .clicked()
                                    {
                                        move_ser = Some((s_idx, -1));
                                    }
                                    if crate::widgets::icon_button_enabled(
                                        ui,
                                        arrow_next,
                                        s_idx + 1 < series_count,
                                        tl!("Move series later"),
                                    )
                                    .clicked()
                                    {
                                        move_ser = Some((s_idx, 1));
                                    }
                                    if crate::widgets::icon_button_enabled_reason(
                                        ui,
                                        Icon::Trash,
                                        can_del_ser,
                                        tl!("Delete series"),
                                        tl!("A chart must have at least one series"),
                                    )
                                    .clicked()
                                    {
                                        del_ser = Some(s_idx);
                                    }
                                },
                            );
                        }

                        ui.add_space(4.0);

                        // Header row: Category label + series colour swatch & name editors.
                        let (hdr_row, _) =
                            ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::hover());
                        let cat_hdr_rect = cell_rect(hdr_row, cat_x, MIN_CAT_COL_W);
                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(cat_hdr_rect)
                                .layout(crate::i18n::row_layout()),
                            |ui| {
                                ui.label(
                                    egui::RichText::new(tl!("Category"))
                                        .strong()
                                        .color(p.text_secondary),
                                );
                            },
                        );
                        for (s_idx, ser) in state.series.iter_mut().enumerate() {
                            let rect = cell_rect(hdr_row, series_x(s_idx), MIN_VAL_COL_W);
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(rect)
                                    .layout(crate::i18n::row_layout()),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    let swatch = coursecraft_render::parse_color(&ser.color)
                                        .unwrap_or(p.accent);
                                    let (sr, _) = ui.allocate_exact_size(
                                        vec2(10.0, 10.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().rect_filled(sr, CornerRadius::same(2), swatch);
                                    let w = ui.available_width().max(40.0);
                                    crate::widgets::text_field_sized(
                                        ui,
                                        vec2(w, row_h),
                                        TextEdit::singleline(&mut ser.name)
                                            .id_salt(("chart_ser_name", s_idx))
                                            .desired_width(w),
                                    );
                                },
                            );
                        }

                        ui.add_space(4.0);

                        // Data rows.
                        for r_idx in 0..cat_count {
                            let (data_row, _) =
                                ui.allocate_exact_size(vec2(total_w, row_h), egui::Sense::hover());
                            let r_ctrl_rect = cell_rect(data_row, ctrl_x, ROW_CTRL_W);
                            ui.scope_builder(
                                egui::UiBuilder::new()
                                    .max_rect(r_ctrl_rect)
                                    .layout(crate::i18n::row_layout()),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if crate::widgets::icon_button_enabled(
                                        ui,
                                        Icon::ArrowUp,
                                        r_idx > 0,
                                        tl!("Move category up"),
                                    )
                                    .clicked()
                                    {
                                        move_cat = Some((r_idx, -1));
                                    }
                                    if crate::widgets::icon_button_enabled(
                                        ui,
                                        Icon::ArrowDown,
                                        r_idx + 1 < cat_count,
                                        tl!("Move category down"),
                                    )
                                    .clicked()
                                    {
                                        move_cat = Some((r_idx, 1));
                                    }
                                    if crate::widgets::icon_button_enabled_reason(
                                        ui,
                                        Icon::Trash,
                                        can_del_cat,
                                        tl!("Delete category"),
                                        tl!("A chart must have at least one category"),
                                    )
                                    .clicked()
                                    {
                                        del_cat = Some(r_idx);
                                    }
                                },
                            );

                            if let Some(cat) = state.categories.get_mut(r_idx) {
                                let rect = cell_rect(data_row, cat_x, MIN_CAT_COL_W);
                                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                                    crate::widgets::text_field_sized(
                                        ui,
                                        vec2(MIN_CAT_COL_W, row_h),
                                        TextEdit::singleline(cat)
                                            .id_salt(("chart_cat_name", r_idx))
                                            .desired_width(MIN_CAT_COL_W),
                                    );
                                });
                            }

                            for (s_idx, ser) in state.series.iter_mut().enumerate() {
                                if let Some(cell) = ser.cells.get_mut(r_idx) {
                                    let rect = cell_rect(data_row, series_x(s_idx), MIN_VAL_COL_W);
                                    let valid = parse_cell(cell.as_str()).is_ok();
                                    let align = if rtl {
                                        egui::Align2::LEFT_CENTER
                                    } else {
                                        egui::Align2::RIGHT_CENTER
                                    };
                                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                                        let resp = crate::widgets::text_field_sized(
                                            ui,
                                            vec2(MIN_VAL_COL_W, row_h),
                                            TextEdit::singleline(cell)
                                                .align(align)
                                                .hint_text(crate::widgets::hint_text(ui, "—"))
                                                .id_salt(("chart_cell", r_idx, s_idx))
                                                .desired_width(MIN_VAL_COL_W),
                                        );
                                        if !valid {
                                            ui.painter().rect_stroke(
                                                resp.rect,
                                                CornerRadius::same(RADIUS_SM as u8),
                                                Stroke::new(1.5, p.danger),
                                                StrokeKind::Outside,
                                            );
                                            resp.on_hover_text(tl!(
                                                "Enter a finite number or leave blank for a gap"
                                            ));
                                        }
                                    });
                                }
                            }

                            ui.add_space(4.0);
                        }
                    });

                if let Some((idx, delta)) = move_cat {
                    state.move_category(idx, delta);
                } else if let Some(idx) = del_cat {
                    state.delete_category(idx);
                } else if let Some((idx, delta)) = move_ser {
                    state.move_series(idx, delta);
                } else if let Some(idx) = del_ser {
                    state.delete_series(idx);
                }

                // Inline error / status line.
                let invalid = state.invalid_cell_count();
                if invalid > 0 {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(crate::i18n::translate_with(
                            "{n} cell(s) have invalid numbers. Leave a cell blank for a gap.",
                            &[("n", &invalid.to_string())],
                        ))
                        .size(SIZE_SMALL)
                        .color(p.danger),
                    );
                } else if let Some(note) = &state.status_note {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(note)
                            .size(SIZE_SMALL)
                            .color(p.text_secondary),
                    );
                }
            });

            let valid = state.all_cells_valid();
            match d.actions(Actions::new().cancel(tl!("Cancel")).primary_enabled(
                tl!("Apply"),
                valid,
                tl!("Fix invalid numbers before applying"),
            )) {
                Some(Action::Primary) if valid => {
                    apply_params = state.to_command_params();
                    keep_open = false;
                }
                Some(Action::Cancel) => keep_open = false,
                _ => {}
            }
        });

    if !dialog_open {
        keep_open = false;
    }
    if let Some(params) = apply_params {
        editor.run("chart.set_data", params);
        editor.ui.chart_data = None;
    } else if keep_open {
        editor.ui.chart_data = Some(state);
    } else {
        editor.ui.chart_data = None;
    }
}
