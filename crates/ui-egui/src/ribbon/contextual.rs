//! The contextual tabs (docs/ui/contextual-tabs.md): which ones the selection
//! shows, and the controls that act on the selected object.

use coursecraft_course::{Object, ObjectKind, Rect, Slide};
use egui::{Response, Ui};
use serde_json::json;

use super::spec::{CONTEXT_TABS, Context, ContextOp, ContextTab, FrameField, Item};
use crate::{Editor, EditorRequest};

/// The contexts the selection needs, in strip order.
#[must_use]
pub fn contexts(editor: &Editor) -> Vec<Context> {
    let mut found = Vec::new();
    if editor.ui.story_view {
        return found;
    }
    let Some(slide) = editor.session.course.slide(&editor.selection.slide) else {
        return found;
    };
    for id in editor.selection.ids() {
        let Some((object, _)) = slide.object(&id) else {
            continue;
        };
        if let Some(context) = context_of(object) {
            found.push(context);
        }
    }
    if editor.ui.inline_edit.is_some() {
        found.push(Context::Drawing);
    }
    // A button shows Button Tools instead of Drawing Tools.
    if found.contains(&Context::Button) {
        found.retain(|c| *c != Context::Drawing);
    }
    if !editor.ui.master_view && slide.question.is_some() {
        found.push(Context::Question);
    }
    let mut ordered = Vec::new();
    for tab in CONTEXT_TABS {
        if found.contains(&tab.context) && !ordered.contains(&tab.context) {
            ordered.push(tab.context);
        }
    }
    ordered
}

fn context_of(object: &Object) -> Option<Context> {
    Some(match object.kind {
        ObjectKind::Text { .. }
        | ObjectKind::Shape { .. }
        | ObjectKind::Path { .. }
        | ObjectKind::Marker { .. }
        | ObjectKind::Slider { .. }
        | ObjectKind::Dial { .. }
        | ObjectKind::TextEntry { .. }
        | ObjectKind::Checkbox { .. }
        | ObjectKind::RadioGroup { .. } => Context::Drawing,
        ObjectKind::Button { .. } => Context::Button,
        ObjectKind::Image { .. } => Context::Picture,
        ObjectKind::Video { .. } => Context::Video,
        ObjectKind::Audio { .. } => Context::Audio,
        ObjectKind::Table { .. } => Context::Table,
        ObjectKind::Icon { .. } => Context::Icon,
        _ => return None,
    })
}

/// The contextual tabs to draw now, in strip order.
#[must_use]
pub fn visible_tabs(editor: &Editor) -> Vec<&'static ContextTab> {
    let contexts = contexts(editor);
    CONTEXT_TABS
        .iter()
        .filter(|t| contexts.contains(&t.context))
        .collect()
}

/// Keep the open tab valid, and open an object's tab when it was just
/// inserted (selecting an existing object leaves the tab alone).
pub fn follow_selection(editor: &mut Editor) {
    let visible = visible_tabs(editor);
    if super::spec::context_tab_of(editor.ui.ribbon.tab).is_some()
        && !visible.iter().any(|t| t.tab.id == editor.ui.ribbon.tab)
    {
        editor.ui.ribbon.tab = "home";
    }
    let Some(slide) = editor.session.course.slide(&editor.selection.slide) else {
        editor.ui.ribbon.seen_objects = None;
        return;
    };
    let ids: Vec<String> = slide.local_ids().map(str::to_owned).collect();
    let selected = editor.selection.ids();
    let inserted = match (&editor.ui.ribbon.seen_objects, selected.as_slice()) {
        (Some((seen_slide, seen)), [one]) if *seen_slide == slide.id => {
            !seen.contains(one) && ids.contains(one)
        }
        _ => false,
    };
    // A collapsed ribbon stays collapsed: the author chose to hide it.
    if inserted
        && !editor.ui.ribbon.collapsed
        && let Some(context) = selected
            .first()
            .and_then(|id| slide.object(id))
            .and_then(|(o, _)| context_of(o))
        && let Some(tab) = CONTEXT_TABS.iter().find(|t| t.context == context)
    {
        editor.ui.ribbon.tab = tab.tab.id;
    }
    editor.ui.ribbon.seen_objects = Some((slide.id.clone(), ids));
}

/// The one selected object of the current slide.
fn one(editor: &Editor) -> Option<(&Slide, &Object)> {
    let slide = editor.session.course.slide(&editor.selection.slide)?;
    match editor.selection.ids().as_slice() {
        [id] => slide.object(id).map(|(o, _)| (slide, o)),
        _ => None,
    }
}

const ONE: &str = "Select one object";

/// The media file a picture, video or audio object shows.
fn media_src(object: &coursecraft_course::Object) -> Option<&str> {
    match &object.kind {
        ObjectKind::Image { src, .. }
        | ObjectKind::Video { src, .. }
        | ObjectKind::Audio { src, .. } => Some(src.as_str()).filter(|s| !s.is_empty()),
        _ => None,
    }
}

/// Whether `op` can run now, with the reason when it cannot.
pub fn available(editor: &Editor, op: ContextOp) -> Result<(), &'static str> {
    if editor.ui.editing_state.is_some() && !matches!(op, ContextOp::QuestionPanel) {
        return Err(super::STATE);
    }
    let kind = one(editor).map(|(_, o)| &o.kind);
    let need = |ok: bool, reason: &'static str| if ok { Ok(()) } else { Err(reason) };
    match op {
        ContextOp::Frame(_) => need(kind.is_some(), ONE),
        ContextOp::EditPoints => match kind {
            Some(ObjectKind::Path { path }) => need(
                crate::canvas::path_points_editable(path),
                "A vector graphic is moved and resized by its frame",
            ),
            _ => Err("Select one freeform shape"),
        },
        ContextOp::Crop | ContextOp::ResetPicture => need(
            matches!(kind, Some(ObjectKind::Image { .. })),
            "Select one picture",
        ),
        ContextOp::ExportMedia => need(
            one(editor)
                .is_some_and(|(_, o)| media_src(o).is_some_and(|src| editor.media_contains(src))),
            "Select one picture, video or audio that has its file",
        ),
        ContextOp::ReplaceMedia => need(
            matches!(
                kind,
                Some(
                    ObjectKind::Image { .. } | ObjectKind::Video { .. } | ObjectKind::Audio { .. }
                )
            ),
            "Select one picture, video or audio",
        ),
        ContextOp::ImportCaptions => need(
            matches!(
                kind,
                Some(ObjectKind::Video { .. } | ObjectKind::Audio { .. })
            ),
            "Select one video or audio",
        ),
        ContextOp::TableHeaderRow
        | ContextOp::TableBandedRows
        | ContextOp::TableShading
        | ContextOp::TableBorders
        | ContextOp::TableValign(_)
        | ContextOp::TableMargins
        | ContextOp::TableRowHeight
        | ContextOp::TableColumnWidth
        | ContextOp::TableDistributeRows
        | ContextOp::TableDistributeColumns
        | ContextOp::TableInsertAbove
        | ContextOp::TableInsertBelow
        | ContextOp::TableInsertLeft
        | ContextOp::TableInsertRight => table(editor).map(|_| ()).ok_or("Select one table"),
        ContextOp::TableDeleteRow => match table(editor) {
            None => Err("Select one table"),
            Some(t) if t.rows < 2 => Err("A table must have at least one row"),
            Some(_) => Ok(()),
        },
        ContextOp::TableDeleteColumn => match table(editor) {
            None => Err("Select one table"),
            Some(t) if t.columns < 2 => Err("A table must have at least one column"),
            Some(_) => Ok(()),
        },
        ContextOp::TableSplit => match table(editor) {
            None => Err("Select one table"),
            Some(t) if !t.merged => Err("Select a merged cell first"),
            Some(_) => Ok(()),
        },
        ContextOp::IconChange => need(
            matches!(kind, Some(ObjectKind::Icon { .. })),
            "Select one icon",
        ),
        ContextOp::IconStyle(style) => match icon_names(editor) {
            names if names.is_empty() => Err("Select an icon"),
            names
                if names.iter().all(|name| {
                    coursecraft_icons::get(name).is_some_and(|icon| {
                        icon.glyph(crate::icon_ui::library_style(style)).is_some()
                    })
                }) =>
            {
                Ok(())
            }
            _ => Err("The selected icon has no such style"),
        },
        ContextOp::IconBackground(_) => need(!icon_names(editor).is_empty(), "Select an icon"),
        ContextOp::QuestionPanel | ContextOp::QuestionShuffle => need(
            !editor.ui.master_view
                && editor
                    .session
                    .course
                    .slide(&editor.selection.slide)
                    .is_some_and(|s| s.question.is_some()),
            "This slide has no question",
        ),
    }
}

/// Whether a toggle-like control shows as on.
#[must_use]
pub fn selected(editor: &Editor, op: ContextOp) -> bool {
    match op {
        ContextOp::TableHeaderRow => table(editor).is_some_and(|t| t.header_row),
        ContextOp::TableBandedRows => table(editor).is_some_and(|t| t.banded_rows),
        ContextOp::TableValign(v) => table(editor).is_some_and(|t| t.valign == Some(v)),
        ContextOp::IconStyle(want) => {
            let icons = selected_icons(editor);
            !icons.is_empty()
                && icons
                    .iter()
                    .all(|o| matches!(&o.kind, ObjectKind::Icon { style, .. } if *style == want))
        }
        ContextOp::IconBackground(want) => {
            let icons = selected_icons(editor);
            !icons.is_empty()
                && icons.iter().all(|o| {
                    matches!(&o.kind, ObjectKind::Icon { background, .. }
                        if background.as_ref().map(|b| b.shape) == want)
                })
        }
        ContextOp::QuestionShuffle => editor
            .session
            .course
            .slide(&editor.selection.slide)
            .and_then(|s| s.question.as_ref())
            .is_some_and(|q| q.shuffle),
        _ => false,
    }
}

/// The selected icons of the current slide.
fn selected_icons(editor: &Editor) -> Vec<&Object> {
    let Some(slide) = editor.session.course.slide(&editor.selection.slide) else {
        return Vec::new();
    };
    editor
        .selection
        .ids()
        .iter()
        .filter_map(|id| slide.object(id).map(|(o, _)| o))
        .filter(|o| matches!(o.kind, ObjectKind::Icon { .. }))
        .collect()
}

/// The library names of the selected icons.
fn icon_names(editor: &Editor) -> Vec<String> {
    selected_icons(editor)
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Icon { name, .. } => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// The selected table and its selected cell.
struct TableAt {
    slide: String,
    object: String,
    rows: usize,
    columns: usize,
    header_row: bool,
    banded_rows: bool,
    /// The selected cell's vertical alignment (none without a selected cell).
    valign: Option<coursecraft_course::VAlign>,
    /// Uniform cell margin (in px) if all four sides of the selected cell (or
    /// every cell in the table) share the same value.
    uniform_margin: Option<f32>,
    /// The cells Table Tools format: the selected cell with its spans, else
    /// every cell, as (row, column, rows, columns).
    range: (usize, usize, usize, usize),
    /// Column width fractions and row height fractions.
    widths: Vec<f32>,
    heights: Vec<f32>,
    frame: Rect,
    /// The selected cell, or the row and column past the end.
    row: usize,
    column: usize,
    /// The selected cell spans more than one row or column.
    merged: bool,
}

fn effective_cell_margins(cell: &coursecraft_course::TableCell) -> coursecraft_course::TextInsets {
    cell.margins.unwrap_or(coursecraft_course::TextInsets {
        left: coursecraft_course::TABLE_CELL_MARGIN,
        top: coursecraft_course::TABLE_CELL_MARGIN,
        right: coursecraft_course::TABLE_CELL_MARGIN,
        bottom: coursecraft_course::TABLE_CELL_MARGIN,
    })
}

fn table(editor: &Editor) -> Option<TableAt> {
    let (slide, object) = one(editor)?;
    let ObjectKind::Table {
        columns,
        rows,
        header_row,
        banded_rows,
        ..
    } = &object.kind
    else {
        return None;
    };
    let cell = editor.ui.table_cell;
    let selected = cell.and_then(|(r, c)| rows.get(r).and_then(|line| line.cells.get(c)));
    let merged = selected.is_some_and(|cell| cell.row_span > 1 || cell.col_span > 1);
    let range = match (cell, selected) {
        (Some((r, c)), Some(at)) => (
            r,
            c,
            usize::from(at.row_span.max(1)),
            usize::from(at.col_span.max(1)),
        ),
        _ => (0, 0, rows.len(), columns.len()),
    };
    let uniform_margin = if let Some(cell) = selected {
        let m = effective_cell_margins(cell);
        ((m.left - m.top).abs() < 0.01
            && (m.left - m.right).abs() < 0.01
            && (m.left - m.bottom).abs() < 0.01)
            .then_some(m.left)
    } else {
        let mut all = rows.iter().flat_map(|r| r.cells.iter());
        all.next().and_then(|first| {
            let m = effective_cell_margins(first);
            let same_sides = (m.left - m.top).abs() < 0.01
                && (m.left - m.right).abs() < 0.01
                && (m.left - m.bottom).abs() < 0.01;
            let all_match = all.all(|c| {
                let cm = effective_cell_margins(c);
                (cm.left - m.left).abs() < 0.01
                    && (cm.top - m.top).abs() < 0.01
                    && (cm.right - m.right).abs() < 0.01
                    && (cm.bottom - m.bottom).abs() < 0.01
            });
            (same_sides && all_match).then_some(m.left)
        })
    };
    Some(TableAt {
        slide: slide.id.clone(),
        object: object.id.clone(),
        rows: rows.len(),
        columns: columns.len(),
        header_row: *header_row,
        banded_rows: *banded_rows,
        valign: selected.map(|c| c.valign),
        uniform_margin,
        range,
        widths: columns.clone(),
        heights: rows.iter().map(|r| r.height).collect(),
        frame: object.frame,
        row: cell.map_or(rows.len(), |(r, _)| r.min(rows.len())),
        column: cell.map_or(columns.len(), |(_, c)| c.min(columns.len())),
        merged,
    })
}

/// Run an enabled contextual control.
pub fn run(editor: &mut Editor, op: ContextOp, _requests: &mut Vec<EditorRequest>) {
    if available(editor, op).is_err() {
        return;
    }
    match op {
        // The field commits its own value.
        ContextOp::Frame(_) => {}
        ContextOp::EditPoints => {
            if let Some((_, o)) = one(editor) {
                let id = o.id.clone();
                crate::canvas::start_path_edit(editor, &id);
            }
        }
        ContextOp::Crop => {
            if let Some((_, o)) = one(editor) {
                let id = o.id.clone();
                editor.start_crop(&id);
            }
        }
        ContextOp::ReplaceMedia | ContextOp::ImportCaptions => {
            let Some((_, o)) = one(editor) else {
                return;
            };
            let request = match (&o.kind, op) {
                (_, ContextOp::ImportCaptions) => EditorRequest::PickCaptions,
                (ObjectKind::Image { .. }, _) => EditorRequest::PickImage,
                (ObjectKind::Video { .. }, _) => EditorRequest::PickVideo,
                _ => EditorRequest::PickAudio,
            };
            editor.pending_image_pick = Some(crate::PendingImagePick::ReplaceObject(o.id.clone()));
            editor.request(request);
        }
        ContextOp::ResetPicture => reset_picture(editor),
        ContextOp::ExportMedia => {
            if let Some(src) = one(editor).and_then(|(_, o)| media_src(o)) {
                let src = src.to_owned();
                editor.request(EditorRequest::ExportMedia { src });
            }
        }
        ContextOp::IconChange => {
            if let Some((slide, o)) = one(editor) {
                let (slide, o) = (slide.id.clone(), o.clone());
                crate::icon_ui::open_replace(editor, &slide, &o);
            }
        }
        ContextOp::IconStyle(style) => {
            let ids: Vec<String> = selected_icons(editor)
                .iter()
                .map(|o| o.id.clone())
                .collect();
            let slide = editor.selection.slide.clone();
            editor.run(
                "icon.set",
                json!({ "slide": slide, "objects": ids, "style": style }),
            );
        }
        ContextOp::IconBackground(shape) => {
            let icons: Vec<(String, Option<coursecraft_course::IconBackground>)> =
                selected_icons(editor)
                    .iter()
                    .filter_map(|o| match &o.kind {
                        ObjectKind::Icon { background, .. } => {
                            Some((o.id.clone(), background.clone()))
                        }
                        _ => None,
                    })
                    .collect();
            let slide = editor.selection.slide.clone();
            // Each icon keeps its own colours, so one command per icon, as one step.
            if let [(id, background)] = icons.as_slice() {
                editor.run(
                    "icon.set",
                    json!({ "slide": slide, "object": id,
                            "background": crate::icon_ui::background_patch(background.as_ref(), shape) }),
                );
            } else {
                let ids: Vec<&String> = icons.iter().map(|(id, _)| id).collect();
                editor.run(
                    "icon.set",
                    json!({ "slide": slide, "objects": ids,
                            "background": crate::icon_ui::background_patch(None, shape) }),
                );
            }
        }
        ContextOp::TableHeaderRow => {
            if let Some(t) = table(editor) {
                editor.run(
                    "table.set_header_row",
                    json!({ "slide": t.slide, "object": t.object, "header_row": !t.header_row }),
                );
            }
        }
        ContextOp::TableBandedRows => {
            if let Some(t) = table(editor) {
                editor.run(
                    "table.set_options",
                    json!({ "slide": t.slide, "object": t.object, "banded_rows": !t.banded_rows }),
                );
            }
        }
        ContextOp::TableShading => {
            let color = editor.ui.table_pen.shading.clone();
            format_cells(editor, json!({ "fill": color }));
        }
        ContextOp::TableBorders => {
            let line = editor.ui.table_pen.line();
            format_cells(editor, json!({ "border": "all", "line": line }));
        }
        ContextOp::TableValign(v) => format_cells(editor, json!({ "valign": v })),
        // The field and the menu act on their own.
        ContextOp::TableMargins | ContextOp::TableRowHeight | ContextOp::TableColumnWidth => {}
        ContextOp::TableDistributeRows | ContextOp::TableDistributeColumns => {
            if let Some(t) = table(editor) {
                let (key, n) = if op == ContextOp::TableDistributeRows {
                    ("rows", t.rows)
                } else {
                    ("columns", t.columns)
                };
                #[allow(clippy::cast_precision_loss)]
                let share = 1.0 / n.max(1) as f32;
                editor.run(
                    "table.resize",
                    json!({ "slide": t.slide, "object": t.object, key: vec![share; n] }),
                );
            }
        }
        ContextOp::TableInsertAbove
        | ContextOp::TableInsertBelow
        | ContextOp::TableInsertLeft
        | ContextOp::TableInsertRight
        | ContextOp::TableDeleteRow
        | ContextOp::TableDeleteColumn
        | ContextOp::TableSplit => table_edit(editor, op),
        ContextOp::QuestionPanel => {
            crate::dock::request_bottom_tab(editor, crate::BottomTab::Question);
        }
        ContextOp::QuestionShuffle => {
            let Some(slide) = editor.session.course.slide(&editor.selection.slide) else {
                return;
            };
            let Some(mut question) = slide.question.clone() else {
                return;
            };
            question.shuffle = !question.shuffle;
            let slide = slide.id.clone();
            editor.run(
                "question.set",
                json!({ "slide": slide, "question": question }),
            );
        }
    }
}

fn table_edit(editor: &mut Editor, op: ContextOp) {
    let Some(t) = table(editor) else {
        return;
    };
    let (cmd, index) = match op {
        ContextOp::TableInsertAbove => ("table.insert_row", t.row),
        ContextOp::TableInsertBelow => ("table.insert_row", (t.row + 1).min(t.rows)),
        ContextOp::TableInsertLeft => ("table.insert_column", t.column),
        ContextOp::TableInsertRight => ("table.insert_column", (t.column + 1).min(t.columns)),
        ContextOp::TableDeleteRow => ("table.delete_row", t.row.min(t.rows.saturating_sub(1))),
        ContextOp::TableDeleteColumn => (
            "table.delete_column",
            t.column.min(t.columns.saturating_sub(1)),
        ),
        ContextOp::TableSplit => {
            editor.run(
                "table.split",
                json!({ "slide": t.slide, "object": t.object, "row": t.row, "column": t.column }),
            );
            return;
        }
        _ => return,
    };
    editor.run(
        cmd,
        json!({ "slide": t.slide, "object": t.object, "index": index }),
    );
}

/// Clear the crop and give the picture its own size, keeping its top left.
fn reset_picture(editor: &mut Editor) {
    let Some((slide, o)) = one(editor) else {
        return;
    };
    let ObjectKind::Image { src, .. } = &o.kind else {
        return;
    };
    let (slide, id, frame, src) = (slide.id.clone(), o.id.clone(), o.frame, src.clone());
    let mut params = json!({ "slide": slide, "object": id, "crop": null });
    if let Some((w, h)) = editor.natural_image_size(&src)
        && w.is_finite()
        && h.is_finite()
        && w >= 1.0
        && h >= 1.0
    {
        params["frame"] = json!(Rect { w, h, ..frame });
    }
    editor.run("object.set_crop", params);
}

/// Largest offset or size the ribbon's number fields offer, in slide pixels.
const MAX_SPAN: f32 = 20_000.0;

/// A label and a number field of the selected object's frame; a committed
/// edit runs `object.set_frame` once.
pub fn number_field(
    editor: &mut Editor,
    ui: &mut Ui,
    item: &'static Item,
    field: FrameField,
    width: f32,
    enabled: bool,
) -> Response {
    let target = one(editor).map(|(s, o)| (s.id.clone(), o.id.clone(), o.frame));
    let inner = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let p = coursecraft_render::palette(ui.ctx());
        let color = if enabled { p.text } else { p.text_disabled };
        ui.label(egui::RichText::new(tl!(item.label)).size(11.0).color(color));
        let frame = target.as_ref().map_or(Rect::default(), |(_, _, f)| *f);
        let (current, range) = match field {
            FrameField::X => (frame.x, -MAX_SPAN..=MAX_SPAN),
            FrameField::Y => (frame.y, -MAX_SPAN..=MAX_SPAN),
            FrameField::Width => (frame.w, 1.0..=MAX_SPAN),
            FrameField::Height => (frame.h, 1.0..=MAX_SPAN),
        };
        ui.add_enabled_ui(enabled, |ui| {
            ui.set_width(width);
            crate::grid_panel::committed_value(
                ui,
                egui::Id::unique(("ribbon_frame", item.id)),
                current,
                range,
            )
        })
        .inner
    });
    if let (Some(value), Some((slide, object, frame))) = (inner.inner, target) {
        let frame = match field {
            FrameField::X => Rect { x: value, ..frame },
            FrameField::Y => Rect { y: value, ..frame },
            FrameField::Width => Rect { w: value, ..frame },
            FrameField::Height => Rect { h: value, ..frame },
        };
        editor.run(
            "object.set_frame",
            json!({ "slide": slide, "object": object, "frame": frame }),
        );
    }
    inner.response
}

/// The caption colour of a context in theme `mode`. Each colour keeps at least
/// 4.5:1 against the ribbon panel, and against the caption's own tinted block, in
/// its theme: light tints on the dark panel, deep shades on the light one.
#[must_use]
pub fn caption_color(context: Context, mode: coursecraft_render::ThemeMode) -> egui::Color32 {
    use coursecraft_render::ThemeMode;
    let rgb = |hex: u32| egui::Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    match mode {
        ThemeMode::Dark => match context {
            Context::Drawing => rgb(0xF0_A8_47),
            Context::Button => rgb(0x4C_C8_8F),
            Context::Picture => rgb(0xBF_9B_F5),
            Context::Video | Context::Audio => rgb(0xF5_89_B0),
            Context::Table => rgb(0x6F_A6_F5),
            Context::Icon => rgb(0x45_C4_D2),
            Context::Question => rgb(0xEE_8A_5E),
        },
        ThemeMode::Light => match context {
            Context::Drawing => rgb(0x8A_51_00),
            Context::Button => rgb(0x18_66_42),
            Context::Picture => rgb(0x6E_3D_B3),
            Context::Video | Context::Audio => rgb(0xA3_2D_5C),
            Context::Table => rgb(0x24_59_A8),
            Context::Icon => rgb(0x13_6A_76),
            Context::Question => rgb(0x9C_40_15),
        },
    }
}

/// The pen Table Tools › Borders draws with, and the last Shading colour.
#[derive(Debug, Clone, PartialEq)]
pub struct TablePen {
    /// `#RRGGBB`.
    pub color: String,
    /// Slide pixels.
    pub width: f32,
    pub shading: String,
}

impl Default for TablePen {
    fn default() -> Self {
        Self {
            color: "#1F1F1F".into(),
            width: 1.0,
            shading: "#DCE6F2".into(),
        }
    }
}

impl TablePen {
    /// The pen as an outline for `table.format_cells`.
    #[must_use]
    pub fn line(&self) -> serde_json::Value {
        json!({ "color": self.color, "width": self.width })
    }
}

/// Pen weights the Borders menu offers, in slide pixels.
pub const PEN_WEIGHTS: [f32; 7] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.5, 6.0];

/// Cell margin presets: label and the margin on every side, in slide pixels.
pub const MARGIN_PRESETS: [(&str, f32); 4] = [
    ("Normal", 6.0),
    ("None", 0.0),
    ("Narrow", 3.0),
    ("Wide", 12.0),
];

/// Which edges the Borders menu draws: label and `table.format_cells` `border`.
pub const BORDER_SETS: [(&str, &str); 9] = [
    ("All Borders", "all"),
    ("Outside Borders", "outside"),
    ("Inside Borders", "inside"),
    ("Top Border", "top"),
    ("Bottom Border", "bottom"),
    ("Left Border", "left"),
    ("Right Border", "right"),
    ("Inside Horizontal Border", "inside_horizontal"),
    ("Inside Vertical Border", "inside_vertical"),
];

/// Whether one table is selected, for the table style gallery.
pub fn table_available(editor: &Editor) -> Result<(), &'static str> {
    if editor.ui.editing_state.is_some() {
        return Err(super::STATE);
    }
    table(editor).map(|_| ()).ok_or("Select one table")
}

/// The selected table's style.
#[must_use]
pub fn current_table_style(editor: &Editor) -> Option<coursecraft_course::TableStyle> {
    match one(editor).map(|(_, o)| &o.kind) {
        Some(ObjectKind::Table { style, .. }) => style.clone(),
        _ => None,
    }
}

/// Apply `style` (or clear it) on the selected table.
pub fn set_table_style(editor: &mut Editor, style: Option<coursecraft_course::TableStyle>) {
    if let Some(t) = table(editor) {
        editor.run(
            "table.set_style",
            json!({ "slide": t.slide, "object": t.object, "style": style }),
        );
    }
}

/// Run `table.format_cells` on the selected cell, or on every cell.
pub fn format_cells(editor: &mut Editor, change: serde_json::Value) {
    let Some(t) = table(editor) else {
        return;
    };
    let (row, column, rows, columns) = t.range;
    let mut params = json!({
        "slide": t.slide, "object": t.object,
        "row": row, "column": column, "rows": rows, "columns": columns,
    });
    if let (Some(p), Some(c)) = (params.as_object_mut(), change.as_object()) {
        p.extend(c.clone());
    }
    editor.run("table.format_cells", params);
}

/// Shading ▾: the colour picker and No Fill.
pub fn shading_menu(editor: &mut Editor, ui: &mut Ui) {
    if ui.button(crate::tl!("No Fill")).clicked() {
        format_cells(editor, json!({ "fill": null }));
        ui.close();
    }
    ui.separator();
    let pending_id = egui::Id::unique("table_shading_pending");
    let (mut hex, mut pending) = ui
        .ctx()
        .data(|d| d.get_temp::<(String, bool)>(pending_id))
        .filter(|(_, pending)| *pending)
        .unwrap_or_else(|| (editor.ui.table_pen.shading.clone(), false));
    let parsed = coursecraft_render::parse_color(&coursecraft_course::Color(hex.trim().to_owned()));
    let swatch = crate::properties::color_picker_body(
        ui,
        &mut hex,
        parsed,
        pending_id,
        "table_shading",
        &mut pending,
    );
    let commit = swatch || (pending && !ui.input(|i| i.pointer.any_down()));
    if commit && coursecraft_course::Color(hex.clone()).is_valid() {
        crate::properties::remember_color(ui.ctx(), &hex);
        editor.ui.table_pen.shading.clone_from(&hex);
        format_cells(editor, json!({ "fill": hex }));
        pending = false;
    }
    ui.ctx()
        .data_mut(|d| d.insert_temp(pending_id, (hex, pending)));
}

/// Borders ▾: which edges take the pen, No Border, and the pen itself.
pub fn borders_menu(editor: &mut Editor, ui: &mut Ui) {
    for (label, set) in BORDER_SETS {
        if ui.button(crate::tl!(label)).clicked() {
            let line = editor.ui.table_pen.line();
            format_cells(editor, json!({ "border": set, "line": line }));
            ui.close();
        }
    }
    if ui.button(crate::tl!("No Border")).clicked() {
        format_cells(editor, json!({ "border": "all", "line": null }));
        ui.close();
    }
    ui.separator();
    ui.menu_button(crate::tl!("Pen Weight"), |ui| {
        for w in PEN_WEIGHTS {
            let on = (editor.ui.table_pen.width - w).abs() < f32::EPSILON;
            if ui.radio(on, format!("{w} px")).clicked() {
                editor.ui.table_pen.width = w;
            }
        }
    });
    ui.menu_button(crate::tl!("Pen Colour"), |ui| {
        let pending_id = egui::Id::unique("table_pen_pending");
        let mut pending = false;
        let mut hex = editor.ui.table_pen.color.clone();
        let parsed =
            coursecraft_render::parse_color(&coursecraft_course::Color(hex.trim().to_owned()));
        crate::properties::color_picker_body(
            ui,
            &mut hex,
            parsed,
            pending_id,
            "table_pen",
            &mut pending,
        );
        if coursecraft_course::Color(hex.clone()).is_valid() {
            editor.ui.table_pen.color = hex;
        }
    });
}

/// Cell Margins ▾: one preset on every side.
pub fn margins_menu(editor: &mut Editor, ui: &mut Ui) {
    let current = table(editor).and_then(|t| t.uniform_margin);
    for (label, m) in MARGIN_PRESETS {
        let text = format!("{}  ({m} px)", crate::tl!(label));
        let is_current = current.is_some_and(|cur| (cur - m).abs() < 0.01);
        if ui.add(egui::Button::selectable(is_current, text)).clicked() {
            format_cells(
                editor,
                json!({ "margins": { "left": m, "top": m, "right": m, "bottom": m } }),
            );
            ui.close();
        }
    }
}

/// Largest row height or column width the fields offer, in slide pixels.
const MAX_CELL_SPAN: f32 = 10_000.0;

/// Cell Size › Height or Width: the selected cell's row or column in slide
/// pixels. A change keeps the table's frame and shares the rest among the
/// other rows or columns, as they were.
pub fn table_size_field(
    editor: &mut Editor,
    ui: &mut Ui,
    item: &'static Item,
    op: ContextOp,
    width: f32,
    enabled: bool,
) -> Response {
    let t = table(editor);
    let rows_axis = op == ContextOp::TableRowHeight;
    let current = t.as_ref().map_or(0.0, |t| {
        let (fracs, at, total) = if rows_axis {
            (&t.heights, t.row.min(t.rows.saturating_sub(1)), t.frame.h)
        } else {
            (
                &t.widths,
                t.column.min(t.columns.saturating_sub(1)),
                t.frame.w,
            )
        };
        fracs.get(at).copied().unwrap_or(0.0) * total
    });
    let inner = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let p = coursecraft_render::palette(ui.ctx());
        let color = if enabled { p.text } else { p.text_disabled };
        ui.label(
            egui::RichText::new(crate::tl!(item.label))
                .size(11.0)
                .color(color),
        );
        ui.add_enabled_ui(enabled, |ui| {
            ui.set_width(width);
            crate::grid_panel::committed_value(
                ui,
                egui::Id::unique(("ribbon_table_size", item.id)),
                current,
                1.0..=MAX_CELL_SPAN,
            )
        })
        .inner
    });
    if let (Some(value), Some(t)) = (inner.inner, t) {
        let (fracs, at, total, count) = if rows_axis {
            (t.heights.clone(), t.row, t.frame.h, t.rows)
        } else {
            (t.widths.clone(), t.column, t.frame.w, t.columns)
        };
        if let Some(fracs) = resized(&fracs, at.min(count.saturating_sub(1)), value, total) {
            let key = if rows_axis { "rows" } else { "columns" };
            editor.run(
                "table.resize",
                json!({ "slide": t.slide, "object": t.object, key: fracs }),
            );
        }
    }
    inner.response
}

/// `fracs` with entry `at` set to `value / total`, the others scaled to fill
/// the rest. `None` when there is nothing to share it with or the size is bad.
fn resized(fracs: &[f32], at: usize, value: f32, total: f32) -> Option<Vec<f32>> {
    if fracs.len() < 2 || !value.is_finite() || !total.is_finite() || total <= 0.0 {
        return None;
    }
    let target = (value / total).clamp(0.01, 0.95);
    let old = *fracs.get(at)?;
    let rest = (1.0 - old).max(f32::EPSILON);
    let scale = (1.0 - target) / rest;
    Some(
        fracs
            .iter()
            .enumerate()
            .map(|(i, f)| {
                if i == at {
                    target
                } else {
                    (f * scale).max(0.001)
                }
            })
            .collect(),
    )
}
