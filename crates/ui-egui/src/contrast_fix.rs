//! Hard-to-read colours: one row for each text colour the accessibility check finds hard to
//! read on its background, with a choice of what to do about it. Apply writes every choice
//! as one undo step (`course.fix_contrast`).

use coursecraft_course::{Color, ContrastPair, Rgba, contrast_ratio, normalize_hex, parse_color};
use coursecraft_render::{CONTROL_PRIMARY, CONTROL_TOOLBAR, RADIUS_SM, SPACE_MD, palette};
use egui::{Id, RichText, Sense, Ui, vec2};
use serde_json::json;

use crate::Editor;
use crate::dialog::{Action, Actions, Dialog};
use crate::tl;

/// Width of a colour sample.
const SAMPLE_WIDTH: f32 = 72.0;

/// What to do with one pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Keep,
    Nearest,
    White,
    Black,
    Picked,
}

impl Choice {
    pub const ALL: [Self; 5] = [
        Self::Keep,
        Self::Nearest,
        Self::White,
        Self::Black,
        Self::Picked,
    ];

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Keep => "Keep",
            Self::Nearest => "Nearest readable shade",
            Self::White => "White",
            Self::Black => "Black",
            Self::Picked => "Another colour",
        }
    }
}

#[derive(Debug, Clone)]
pub struct PairRow {
    pub pair: ContrastPair,
    pub choice: Choice,
    /// The colour written for [`Choice::Picked`].
    pub picked: String,
}

impl PairRow {
    /// The colour this row writes, `None` when it keeps the old one.
    #[must_use]
    pub fn new_color(&self) -> Option<Color> {
        match self.choice {
            Choice::Keep => None,
            Choice::Nearest => Some(self.pair.nearest.clone()),
            Choice::White => Some(Color("#FFFFFF".to_owned())),
            Choice::Black => Some(Color("#000000".to_owned())),
            Choice::Picked => normalize_hex(&self.picked).map(Color),
        }
    }
}

/// Window state, held in `UiState`.
#[derive(Debug, Clone, Default)]
pub struct ContrastFixState {
    pub open: bool,
    pub rows: Vec<PairRow>,
    /// The course revision the rows were measured at.
    revision: Option<u64>,
}

/// Whether the last accessibility check found text this window can recolour. The theme's own
/// colours, which have no slide, are changed in Theme colours.
#[must_use]
pub fn has_pairs(editor: &Editor) -> bool {
    editor
        .ui
        .audit_findings
        .iter()
        .any(|finding| finding.check == "contrast" && finding.slide.is_some())
}

/// Measure the course and open the window.
pub fn open(editor: &mut Editor) {
    editor.flush_pending_edits();
    editor.ui.contrast_fix.open = true;
    editor.ui.contrast_fix.revision = None;
}

/// Close the window on Escape before the canvas can act on it.
pub fn consume_escape(editor: &mut Editor, ctx: &egui::Context) {
    if editor.ui.contrast_fix.open
        && !egui::Popup::is_any_open(ctx)
        && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
    {
        editor.ui.contrast_fix = ContrastFixState::default();
    }
}

/// Measure again when the course changed. A pair that is still there keeps its choice.
fn refresh(editor: &mut Editor) {
    let revision = editor.session.revision;
    let state = &mut editor.ui.contrast_fix;
    if state.revision == Some(revision) {
        return;
    }
    state.revision = Some(revision);
    let old = std::mem::take(&mut state.rows);
    state.rows = editor
        .session
        .course
        .contrast_pairs()
        .into_iter()
        .map(|pair| {
            let known = old
                .iter()
                .find(|r| r.pair.text == pair.text && r.pair.background == pair.background);
            PairRow {
                choice: known.map_or(Choice::Nearest, |r| r.choice),
                picked: known.map_or_else(|| pair.nearest.0.clone(), |r| r.picked.clone()),
                pair,
            }
        })
        .collect();
}

/// Draw the window when it is open.
pub fn show_contrast_fix_window(editor: &mut Editor, ctx: &egui::Context) {
    if !editor.ui.contrast_fix.open {
        return;
    }
    refresh(editor);
    let mut open = true;
    let mut clicked = None;
    Dialog::new(
        tl!("Hard-to-read colours"),
        Id::unique(("coursecraft_dialog", "contrast_fix")),
    )
    .open(&mut open)
    .width(crate::dialog::DIALOG_LARGE)
    .show_with_footer(ctx, |dialog| {
        dialog.body(|ui| {
            let p = palette(ui.ctx());
            if editor.ui.contrast_fix.rows.is_empty() {
                ui.label(tl!("Every text on a known background is readable."));
                return;
            }
            ui.label(
                RichText::new(tl!(
                    "Text over a picture, a gradient or a control, and text that starts hidden, is not listed and never changes: check it by eye."
                ))
                .color(p.text_secondary),
            );
            ui.add_space(SPACE_MD);
            let course = &editor.session.course;
            for (i, row) in editor.ui.contrast_fix.rows.iter_mut().enumerate() {
                ui.push_id(("contrast_pair", i), |ui| pair_row(ui, course, row));
            }
        });
        let changes = editor
            .ui
            .contrast_fix
            .rows
            .iter()
            .any(|row| row.new_color().is_some());
        clicked = dialog.actions(if editor.ui.contrast_fix.rows.is_empty() {
            Actions::close()
        } else {
            Actions::new().cancel(tl!("Cancel")).primary_enabled(
                tl!("Apply"),
                changes,
                tl!("Every colour is kept: there is nothing to apply"),
            )
        });
    });
    if clicked == Some(Action::Primary) {
        apply(editor);
    }
    if !open || clicked.is_some() {
        editor.ui.contrast_fix = ContrastFixState::default();
    }
}

fn pair_row(ui: &mut Ui, course: &coursecraft_course::Course, row: &mut PairRow) {
    let p = palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.set_min_height(CONTROL_PRIMARY);
        sample(ui, &row.pair.text, &row.pair.background);
        ui.label(ratio_text(row.pair.ratio))
            .on_hover_text(crate::i18n::translate_with(
                "At least {minimum} is needed",
                &[("minimum", &ratio_text(row.pair.minimum))],
            ));
        let places = crate::i18n::trn_count(row.pair.places.len(), "{n} place", "{n} places");
        ui.label(RichText::new(places).color(p.text_secondary))
            .on_hover_text(place_names(course, &row.pair));
        egui::ComboBox::from_id_salt("choice")
            .width(190.0)
            .selected_text(tl!(row.choice.name()))
            .show_ui(ui, |ui| {
                for choice in Choice::ALL {
                    ui.selectable_value(&mut row.choice, choice, tl!(choice.name()));
                }
            });
        if row.choice == Choice::Picked {
            crate::properties::color_swatch_picker(
                ui,
                &mut row.picked,
                "picked",
                CONTROL_TOOLBAR,
                RADIUS_SM as u8,
            );
        }
        if let Some(new) = row.new_color() {
            sample(ui, &new, &row.pair.background);
            if let Some(ratio) = ratio_of(&new, &row.pair.background) {
                let color = if ratio + 1e-4 < row.pair.minimum {
                    p.danger
                } else {
                    p.text_secondary
                };
                ui.label(RichText::new(ratio_text(ratio)).color(color));
            }
        }
    });
}

/// Letters in `text` on `background`, as they look on the slide.
fn sample(ui: &mut Ui, text: &Color, background: &Color) {
    let p = palette(ui.ctx());
    let (rect, response) =
        ui.allocate_exact_size(vec2(SAMPLE_WIDTH, CONTROL_TOOLBAR), Sense::hover());
    let paint = |c: &Color, or: egui::Color32| coursecraft_render::parse_color(c).unwrap_or(or);
    ui.painter().rect(
        rect,
        RADIUS_SM,
        paint(background, p.panel),
        egui::Stroke::new(1.0, p.border),
        egui::StrokeKind::Inside,
    );
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        tl!("Text"),
        egui::TextStyle::Button.resolve(ui.style()),
        paint(text, p.text),
    );
    response.on_hover_text(crate::i18n::translate_with(
        "{text} on {background}",
        &[
            ("text", &crate::i18n::ltr(&text.0)),
            ("background", &crate::i18n::ltr(&background.0)),
        ],
    ));
}

fn ratio_of(text: &Color, background: &Color) -> Option<f64> {
    let background: Rgba = parse_color(background)?;
    Some(contrast_ratio(
        parse_color(text)?.over(background),
        background,
    ))
}

/// "4.5:1", rounded down so a ratio that fails never reads as one that passes.
fn ratio_text(ratio: f64) -> String {
    crate::i18n::ltr(&format!("{:.1}:1", ((ratio + 1e-4) * 10.0).floor() / 10.0))
}

/// The slides of a pair, at most ten.
fn place_names(course: &coursecraft_course::Course, pair: &ContrastPair) -> String {
    const SHOWN: usize = 10;
    let mut names: Vec<String> = Vec::new();
    for place in &pair.places {
        let name = crate::triggers::slide_title_or_id(course, &place.slide);
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if names.len() > SHOWN {
        names.truncate(SHOWN);
        names.push("…".to_owned());
    }
    names.join("\n")
}

fn apply(editor: &mut Editor) {
    let fixes: Vec<_> = editor
        .ui
        .contrast_fix
        .rows
        .iter()
        .filter_map(|row| {
            let color = row.new_color()?;
            Some(json!({
                "text": row.pair.text,
                "background": row.pair.background,
                "color": color,
            }))
        })
        .collect();
    if fixes.is_empty() {
        return;
    }
    if let Some(done) = editor.run("course.fix_contrast", json!({ "fixes": fixes })) {
        editor.set_status(outcome(&done));
    }
}

/// What `course.fix_contrast` did, and what is left for the author to look at.
fn outcome(done: &serde_json::Value) -> String {
    let count = |field: &str| {
        done.get(field)
            .and_then(serde_json::Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0)
    };
    let length = |list: &serde_json::Value| list.as_array().map_or(0, Vec::len);
    let left: usize = done
        .get("left")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pair| pair.get("places"))
        .map(length)
        .sum();
    let mut parts = vec![crate::i18n::trn_count(
        count("changed"),
        "Changed the colour of {n} text.",
        "Changed the colour of {n} texts.",
    )];
    if left > 0 {
        parts.push(crate::i18n::trn_count(
            left,
            "{n} is still hard to read.",
            "{n} are still hard to read.",
        ));
    }
    let skipped = done.get("skipped").map_or(0, length);
    if skipped > 0 {
        parts.push(crate::i18n::trn_count(
            skipped,
            "{n} kept its colour, because the new one is hard to read in another state or on another slide.",
            "{n} kept their colour, because the new one is hard to read in another state or on another slide.",
        ));
    }
    let unknown = count("unknown");
    if unknown > 0 {
        parts.push(crate::i18n::trn_count(
            unknown,
            "{n} has a background that cannot be measured: check it by eye.",
            "{n} have a background that cannot be measured: check them by eye.",
        ));
    }
    if count("unchecked") > 0 {
        parts.push(
            tl!("Text in tables, markers, checkboxes, choice buttons, text entries, timers and progress meters is not checked.")
                .to_owned(),
        );
    }
    parts.join(" ")
}
