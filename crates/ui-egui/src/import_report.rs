//! The Import report window: what an import left out or changed, in rows grouped by area.
//!
//! A row leads to its slide and, where the importer knows it, its object; says what to do
//! instead where that is known; and can be kept as a comment on that slide. The words of a row
//! are the importer's own and are not translated. The report stays with the course until it is
//! closed or replaced (`Editor::replace_course`), so File › Import opens the window again.

use std::collections::{BTreeMap, HashSet};

use coursecraft_course::{Course, Object, kind_name};
use coursecraft_format::review_csv::{ReviewCommentRow, random_comment_id, write_review_csv};
use coursecraft_render::{SPACE_MD, SPACE_SM};
use egui::{RichText, TextEdit, Ui};
use serde_json::json;

use crate::Editor;
use crate::dialog::{Actions, Dialog};

/// Most rows a report keeps; the rest are counted in one last row.
const MAX_ROWS: usize = 10_000;
/// Most rows drawn at once; the filter reaches the others.
const MAX_SHOWN: usize = 300;
/// Most characters of a row that go into a comment.
const MAX_NOTE_CHARS: usize = 4_000;

/// What part of the course a row is about. The order is the order of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ImportArea {
    Questions,
    Triggers,
    Objects,
    Media,
    Animations,
    Look,
    Slides,
    Settings,
    Course,
}

impl ImportArea {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Questions => tl!("Questions and banks"),
            Self::Triggers => tl!("Triggers"),
            Self::Objects => tl!("Objects"),
            Self::Media => tl!("Pictures, sound and video"),
            Self::Animations => tl!("Animations and transitions"),
            Self::Look => tl!("Look"),
            Self::Slides => tl!("Slides"),
            Self::Settings => tl!("Settings"),
            Self::Course => tl!("Whole course"),
        }
    }
}

/// What the author can do instead, where that is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportAdvice {
    DrawAgain,
    InsertMedia,
    SaveAsPicture,
    SaveAsPngOrJpeg,
    MakeTrigger,
    CheckConditions,
    MakeQuestion,
    CheckAnswer,
    MakeBank,
    AddMotionPath,
    CheckAnimation,
    ChooseTransition,
    InsertTable,
    UnhideSlide,
}

impl ImportAdvice {
    #[must_use]
    pub fn text(self) -> &'static str {
        match self {
            Self::DrawAgain => tl!("Make it again from the objects on the Insert tab."),
            Self::InsertMedia => tl!("Insert the file again from the Insert tab."),
            Self::SaveAsPicture => {
                tl!("Save it as a picture in the source file, then insert the picture.")
            }
            Self::SaveAsPngOrJpeg => tl!("Save the picture as PNG or JPEG, then insert it."),
            Self::MakeTrigger => tl!("Make the trigger again in the Triggers panel."),
            Self::CheckConditions => {
                tl!(
                    "Check the trigger in the Triggers panel, or make it again with its conditions."
                )
            }
            Self::MakeQuestion => tl!("Make the question again with Question on the Slides tab."),
            Self::CheckAnswer => tl!("Check the correct answer before you publish."),
            Self::MakeBank => tl!("Make the bank again with Question Banks on the Slides tab."),
            Self::AddMotionPath => tl!("Add a motion path on the Animations tab."),
            Self::CheckAnimation => tl!("Check the animation on the Animations tab."),
            Self::ChooseTransition => tl!("Choose a transition on the Transitions tab."),
            Self::InsertTable => tl!("Insert a table from the Insert tab."),
            Self::UnhideSlide => tl!("Show the slide in the source file, then import it again."),
        }
    }
}

/// One thing the import left out or changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportRow {
    pub area: ImportArea,
    /// The importer's own words, with the slide number it names.
    pub text: String,
    /// The id of the slide it is about.
    pub slide: Option<String>,
    /// The id of the object it is about, on that slide.
    pub object: Option<String>,
    pub advice: Option<ImportAdvice>,
}

/// The report of the import the open course came from.
#[derive(Debug, Clone, Default)]
pub struct ImportReportState {
    /// The words above the rows; the whole report when there are no rows.
    pub(crate) intro: String,
    pub(crate) rows: Vec<ImportRow>,
    pub(crate) filter: String,
    /// Start of the comment ids of this report, so that keeping its rows twice adds them once.
    note_prefix: String,
    /// The kind and the name of each row's object when the report came. An id is given again
    /// after its object is deleted.
    objects: Vec<Option<(&'static str, String)>>,
}

impl ImportReportState {
    fn new(course: &Course, intro: String, rows: Vec<ImportRow>) -> Self {
        let rows = capped(rows);
        let objects = rows
            .iter()
            .map(|row| {
                let (object, _) = course
                    .slide(row.slide.as_deref()?)?
                    .object(row.object.as_deref()?)?;
                Some((kind_name(&object.kind), object.name.clone()))
            })
            .collect();
        Self {
            intro,
            rows,
            objects,
            filter: String::new(),
            note_prefix: random_comment_id().unwrap_or_else(|| "c-import".to_owned()),
        }
    }

    /// Whether the open course has a report to show again.
    #[must_use]
    pub fn available(&self) -> bool {
        !self.intro.is_empty() || !self.rows.is_empty()
    }

    /// The object of the row at `at` and the layer it is on, while the course still has it.
    fn object_of<'a>(
        &self,
        course: &'a Course,
        at: usize,
    ) -> Option<(&'a Object, Option<&'a str>)> {
        let row = self.rows.get(at)?;
        let (kind, name) = self.objects.get(at)?.as_ref()?;
        course
            .slide(row.slide.as_deref()?)?
            .object(row.object.as_deref()?)
            .filter(|(object, _)| kind_name(&object.kind) == *kind && object.name == *name)
    }

    /// The rows the filter leaves, with their place in the report.
    fn matching(&self) -> Vec<(usize, &ImportRow)> {
        let needle = self.filter.trim().to_lowercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, row)| needle.is_empty() || row_matches(row, &needle))
            .collect()
    }

    /// The report as plain text: the words above, then the rows the filter leaves by area.
    fn text(&self) -> String {
        let mut out = self.intro.clone();
        for (area, rows) in by_area(&self.matching()) {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(area.label());
            for (_, row) in rows {
                out.push_str("\n- ");
                out.push_str(&row.text);
                if let Some(advice) = row.advice {
                    out.push_str("\n  ");
                    out.push_str(advice.text());
                }
            }
        }
        out
    }
}

fn capped(mut rows: Vec<ImportRow>) -> Vec<ImportRow> {
    if rows.len() > MAX_ROWS {
        let more = rows.len().saturating_sub(MAX_ROWS);
        rows.truncate(MAX_ROWS);
        rows.push(ImportRow {
            area: ImportArea::Course,
            text: crate::i18n::translate_with(
                "…and {count} more.",
                &[("count", &crate::i18n::format_integer(more))],
            ),
            slide: None,
            object: None,
            advice: None,
        });
    }
    rows
}

fn row_matches(row: &ImportRow, needle: &str) -> bool {
    row.text.to_lowercase().contains(needle)
        || row.area.label().to_lowercase().contains(needle)
        || row
            .advice
            .is_some_and(|advice| advice.text().to_lowercase().contains(needle))
}

type AreaRows<'a> = BTreeMap<ImportArea, Vec<(usize, &'a ImportRow)>>;

fn by_area<'a>(rows: &[(usize, &'a ImportRow)]) -> AreaRows<'a> {
    let mut areas = AreaRows::new();
    for (at, row) in rows {
        areas.entry(row.area).or_default().push((*at, *row));
    }
    areas
}

/// What was clicked in the window.
#[derive(Default)]
struct Picks {
    row: Option<usize>,
    copy: bool,
    keep: bool,
    fix_contrast: bool,
    close: bool,
}

impl Editor {
    /// Show an import's report: `intro` above `rows`. `full` is the report as one text.
    pub fn set_import_rows(
        &mut self,
        full: impl Into<String>,
        intro: impl Into<String>,
        rows: Vec<ImportRow>,
    ) {
        self.ui.import_report = ImportReportState::new(&self.session.course, intro.into(), rows);
        self.ui.pptx_import_report = Some(full.into());
    }

    /// Open the report of the last import again, while its course is open.
    pub fn open_import_report(&mut self) {
        if self.ui.import_report.available() {
            self.ui.pptx_import_report = Some(self.ui.import_report.intro.clone());
        }
    }

    /// Keep the rows the filter leaves as comments on their slides, in one undo step. A row
    /// that is a comment already is not added again.
    pub(crate) fn keep_import_rows_as_notes(&mut self) {
        let comments = note_rows(self);
        if comments.is_empty() {
            self.set_status(tl!("These rows are in the comments already"));
            return;
        }
        let n = comments.len().to_string();
        let csv = match write_review_csv(&comments).map(String::from_utf8) {
            Ok(Ok(csv)) => csv,
            Ok(Err(error)) => {
                self.ui.last_error = Some((error.to_string(), self.ui.current_time));
                return;
            }
            Err(error) => {
                self.ui.last_error = Some((error.to_string(), self.ui.current_time));
                return;
            }
        };
        if self
            .run("comments.import_csv", json!({ "csvs": [csv] }))
            .is_some()
        {
            self.set_status(crate::i18n::translate_with(
                "Notes added to View › Comments: {n}",
                &[("n", &n)],
            ));
        }
    }
}

/// The comments for the rows the filter leaves that are not comments yet.
fn note_rows(editor: &Editor) -> Vec<ReviewCommentRow> {
    let course = &editor.session.course;
    let state = &editor.ui.import_report;
    let Some(first) = course.slides().next().map(|slide| slide.id.clone()) else {
        return Vec::new();
    };
    let kept: HashSet<&str> = course.comments.iter().map(|c| c.id.as_str()).collect();
    let mut reviewer = crate::comments_panel::capped_name(&editor.ui.prefs.author_name);
    if reviewer.is_empty() {
        reviewer = tl!("Import report").to_owned();
    }
    let date = crate::comments_panel::now_iso8601();
    state
        .matching()
        .into_iter()
        .map(|(at, row)| (format!("{}-{at}", state.note_prefix), at, row))
        .filter(|(id, ..)| !kept.contains(id.as_str()))
        .map(|(id, at, row)| {
            let place = place_of(course, row, state.object_of(course, at));
            ReviewCommentRow {
                id,
                slide_id: place.slide.unwrap_or_else(|| first.clone()),
                layer: place.layer,
                x: place.at.map(|(x, _)| x),
                y: place.at.map(|(_, y)| y),
                reviewer: reviewer.clone(),
                date: date.clone(),
                comment: note_text(row),
                ..ReviewCommentRow::default()
            }
        })
        .collect()
}

/// Where a row's comment goes: its slide while the course still has it, pinned to the middle
/// of its object.
#[derive(Default)]
struct Place {
    slide: Option<String>,
    layer: String,
    at: Option<(f64, f64)>,
}

fn place_of(course: &Course, row: &ImportRow, object: Option<(&Object, Option<&str>)>) -> Place {
    let Some(slide) = row.slide.as_deref().and_then(|id| course.slide(id)) else {
        return Place::default();
    };
    let mut place = Place {
        slide: Some(slide.id.clone()),
        ..Place::default()
    };
    if let Some((object, layer)) = object {
        let frame = &object.frame;
        let x = f64::from(frame.x) + f64::from(frame.w) / 2.0;
        let y = f64::from(frame.y) + f64::from(frame.h) / 2.0;
        place.layer = layer.unwrap_or_default().to_owned();
        place.at = (x.is_finite() && y.is_finite()).then_some((x, y));
    }
    place
}

/// A row's words and its advice, without control characters and at a bounded length.
fn note_text(row: &ImportRow) -> String {
    let mut text: String = row
        .text
        .chars()
        .take(MAX_NOTE_CHARS)
        .map(|c| if c.is_control() && c != '\n' { ' ' } else { c })
        .collect();
    if let Some(advice) = row.advice {
        text.push('\n');
        text.push_str(advice.text());
    }
    text
}

/// The window, while `pptx_import_report` holds the text it was opened with.
pub fn show(editor: &mut Editor, ctx: &egui::Context) {
    let Some(opened_with) = editor.ui.pptx_import_report.clone() else {
        return;
    };
    if editor.ui.audit_dirty {
        editor.refresh_audit_now();
    }
    let hard_to_read = crate::contrast_fix::has_pairs(editor);
    // Out of the editor while it is drawn, so the filter can be typed in.
    let mut state = std::mem::take(&mut editor.ui.import_report);
    let picks = window(&mut state, &opened_with, hard_to_read, ctx);
    let copied = picks.copy.then(|| {
        if state.available() {
            state.text()
        } else {
            opened_with
        }
    });
    let target = picks.row.and_then(|at| {
        let object = state.object_of(&editor.session.course, at);
        let slide = state.rows.get(at)?.slide.clone()?;
        Some((slide, object.map(|(object, _)| object.id.clone())))
    });
    editor.ui.import_report = state;

    if let Some(text) = copied {
        ctx.copy_text(text);
        editor.set_status(tl!("Import report copied"));
    }
    if picks.keep {
        editor.keep_import_rows_as_notes();
    }
    if let Some((slide, object)) = target {
        crate::status::go_to_finding(editor, &slide, object.as_deref());
    }
    // A row leads to the slide behind the window, so the window makes way for it.
    if picks.close || picks.fix_contrast || picks.row.is_some() {
        editor.ui.pptx_import_report = None;
    }
    if picks.fix_contrast {
        crate::contrast_fix::open(editor);
    }
}

fn window(
    state: &mut ImportReportState,
    opened_with: &str,
    hard_to_read: bool,
    ctx: &egui::Context,
) -> Picks {
    let mut picks = Picks::default();
    let mut open = true;
    Dialog::new(
        tl!("Import report"),
        egui::Id::unique(("coursecraft_dialog", "Import report")),
    )
    .open(&mut open)
    .width(crate::dialog::DIALOG_MEDIUM)
    .show_with_footer(ctx, |dialog| {
        dialog.body(|ui| {
            if state.rows.is_empty() {
                ui.label(opened_with);
            } else {
                ui.label(state.intro.as_str());
                ui.add_space(SPACE_MD);
                picks.row = rows_ui(state, ui);
            }
            if hard_to_read {
                ui.add_space(SPACE_MD);
                ui.label(tl!("Some text is hard to read on its background."));
                picks.fix_contrast = ui.button(tl!("Fix colours…")).clicked();
            }
        });
        let ((copy, keep), action) =
            dialog.actions_with(Actions::close(), |ui| footer_buttons(state, ui));
        picks.copy = copy;
        picks.keep = keep;
        picks.close = action.is_some();
    });
    picks.close |= !open;
    picks
}

fn footer_buttons(state: &ImportReportState, ui: &mut Ui) -> (bool, bool) {
    let copy = ui
        .button(tl!("Copy as text"))
        .on_hover_text(tl!("Copy the report, with the rows the filter shows"))
        .clicked();
    let keep = !state.rows.is_empty()
        && ui
            .button(tl!("Keep as notes"))
            .on_hover_text(tl!(
                "Add the rows the filter shows to the comments, each on its slide. A row without a slide goes on the first one."
            ))
            .clicked();
    (copy, keep)
}

/// The filter and the rows by area. Returns the place of a clicked row.
fn rows_ui(state: &mut ImportReportState, ui: &mut Ui) -> Option<usize> {
    crate::widgets::text_field(
        ui,
        TextEdit::singleline(&mut state.filter)
            .id_salt("import_report_filter")
            .align(crate::i18n::text_edit_align())
            .hint_text(tl!("Filter the report…"))
            .desired_width(260.0),
    );
    ui.add_space(SPACE_SM);
    let matching = state.matching();
    if matching.is_empty() {
        ui.label(tl!("No row matches the filter."));
        return None;
    }
    let shown = matching.get(..MAX_SHOWN).unwrap_or(&matching);
    let mut clicked = None;
    for (area, rows) in by_area(shown) {
        ui.add_space(SPACE_SM);
        ui.label(RichText::new(area.label()).strong());
        for (at, row) in rows {
            if row_ui(row, at, ui) {
                clicked = Some(at);
            }
        }
    }
    if matching.len() > shown.len() {
        ui.add_space(SPACE_MD);
        ui.label(crate::i18n::translate_with(
            "Showing {shown} of {total} rows. Use the filter to see the others.",
            &[
                ("shown", &shown.len().to_string()),
                ("total", &matching.len().to_string()),
            ],
        ));
    }
    clicked
}

/// One row: a link to its slide when it has one, then what to do instead.
fn row_ui(row: &ImportRow, at: usize, ui: &mut Ui) -> bool {
    let clicked = ui
        .push_id(("import_row", at), |ui| {
            if row.slide.is_none() {
                ui.label(row.text.as_str());
                return false;
            }
            let hint = if row.object.is_some() {
                tl!("Go to the object")
            } else {
                tl!("Go to the slide")
            };
            ui.link(row.text.as_str()).on_hover_text(hint).clicked()
        })
        .inner;
    if let Some(advice) = row.advice {
        let color = coursecraft_render::palette(ui.ctx()).text_secondary;
        ui.label(coursecraft_render::small(advice.text()).color(color));
    }
    clicked
}
