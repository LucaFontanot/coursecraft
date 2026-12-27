//! File ▸ Export ▸ Video (MP4)…, PDF/Word for review, and the status bar's
//! export progress.

use crate::dialog::{Action, Actions, Dialog, Form};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use coursecraft_render::{SIZE_BODY, SPACE_MD, SPACE_SM, palette, small};

use crate::{Editor, EditorRequest};

/// The review document format chosen in File ▸ Export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ReviewFormat {
    /// PDF for review.
    #[default]
    Pdf,
    /// Word for review.
    Word,
}

impl ReviewFormat {
    /// File extension, without the dot.
    #[must_use]
    pub fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Word => "docx",
        }
    }

    /// Name shown in the dialog title and the save filter.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Pdf => "PDF",
            Self::Word => "Word",
        }
    }
}

/// How an exported video carries captions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VideoCaptions {
    /// No captions.
    #[default]
    None,
    /// A .srt file beside the video.
    File,
    /// Drawn into the picture.
    Burned,
}

/// The checkboxes in the Export for Review dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReviewOptionsView {
    /// Add a page for every slide layer.
    pub include_layers: bool,
    /// Include the slide notes.
    pub include_notes: bool,
    /// Include the slide's text.
    pub include_text: bool,
    /// Append the question-bank slides.
    pub include_banks: bool,
    /// List triggers as sentences.
    pub include_triggers: bool,
    /// List question answers and feedback.
    pub include_answers: bool,
    /// List alternative texts.
    pub include_alt_text: bool,
    /// List what audio and video say.
    pub include_narration: bool,
}

impl Default for ReviewOptionsView {
    fn default() -> Self {
        Self {
            include_layers: false,
            include_notes: true,
            include_text: true,
            include_banks: true,
            include_triggers: false,
            include_answers: false,
            include_alt_text: false,
            include_narration: false,
        }
    }
}

/// A running MP4 export shown in the status bar.
#[derive(Debug, Clone)]
pub struct ExportJobView {
    /// Zero-based index of the slide being drawn.
    pub slide_index: usize,
    /// Number of slides in the play order.
    pub slide_total: usize,
    /// Frames written so far.
    pub frames: u64,
    /// Set by the Cancel button; the export callback returns `!cancel`.
    pub cancel: Arc<AtomicBool>,
}

impl Editor {
    /// Open File ▸ Export ▸ Video (MP4)….
    pub fn open_export_dialog(&mut self) {
        self.ui.show_export_video = true;
    }

    /// Open File ▸ Export ▸ PDF/Word for review….
    pub fn open_export_review(&mut self, format: ReviewFormat) {
        self.ui.review_format = format;
        self.ui.show_export_review = true;
    }

    /// Show a finished export in the status bar.
    pub fn set_export_report(&mut self, message: impl Into<String>) {
        self.ui.export_job = None;
        self.ui.export_status = Some(message.into());
    }
}

fn captions_label(choice: VideoCaptions) -> &'static str {
    match choice {
        VideoCaptions::None => crate::tl!("None"),
        VideoCaptions::File => crate::tl!("Separate file (.srt)"),
        VideoCaptions::Burned => crate::tl!("In the picture"),
    }
}

/// Draw the Video (MP4) size, frame rate, and note controls.
pub(crate) fn show_video_export_settings(editor: &mut Editor, ui: &mut egui::Ui, enabled: bool) {
    let p = palette(ui.ctx());
    ui.add_enabled_ui(enabled, |ui| {
        let form = Form::new(
            ui,
            &[
                crate::tl!("Size"),
                crate::tl!("Frame rate"),
                crate::tl!("Captions"),
            ],
        );
        form.row(ui, crate::tl!("Size"), |ui, _| {
            ui.spacing_mut().item_spacing.x = coursecraft_render::SPACE_XL;
            for (label, width) in [("720p", 1280u32), ("1080p", 1920u32)] {
                if crate::widgets::radio(ui, editor.ui.export_width == width, label).clicked() {
                    editor.ui.export_width = width;
                }
            }
        });
        form.row(ui, crate::tl!("Frame rate"), |ui, _| {
            crate::widgets::styled_combo(ui, "export-video-fps", crate::widgets::COMBO_MIN_WIDTH)
                .selected_text(format!("{} fps", editor.ui.export_fps))
                .show_ui(ui, |ui| {
                    for fps in [24u32, 30u32] {
                        ui.selectable_value(&mut editor.ui.export_fps, fps, format!("{fps} fps"));
                    }
                });
        });

        form.row(ui, crate::tl!("Captions"), |ui, _| {
            crate::widgets::styled_combo(
                ui,
                "export-video-captions",
                crate::widgets::COMBO_MIN_WIDTH,
            )
            .selected_text(captions_label(editor.ui.export_captions))
            .show_ui(ui, |ui| {
                for choice in [
                    VideoCaptions::None,
                    VideoCaptions::File,
                    VideoCaptions::Burned,
                ] {
                    ui.selectable_value(
                        &mut editor.ui.export_captions,
                        choice,
                        captions_label(choice),
                    );
                }
            });
        });
        if editor.ui.export_captions == VideoCaptions::File {
            ui.label(
                small(crate::tl!(
                    "The .srt file is written beside the video. You are asked before one already there is replaced."
                ))
                .color(p.text_secondary),
            );
        }

        ui.label(
            small(crate::tl!(
                "The export follows the linear path. Questions are shown unanswered."
            ))
            .color(p.text_secondary),
        );
    })
    .response
    .on_disabled_hover_text(crate::tl!("Wait for publishing to finish"));
}

/// Draw the Word / PDF review document checkboxes and note.
pub(crate) fn show_review_export_settings(
    editor: &mut Editor,
    ui: &mut egui::Ui,
    format: ReviewFormat,
    enabled: bool,
) {
    let p = palette(ui.ctx());
    let label = format.label();
    ui.add_enabled_ui(enabled, |ui| {
        ui.label(
            small(craft_i18n::fmt(
                crate::tl!("{format} document for reviewers"),
                &[("format", label)],
            ))
            .size(SIZE_BODY)
            .color(p.text_secondary),
        );
        ui.add_space(SPACE_SM);
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_layers,
            crate::tl!("Layers"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_notes,
            crate::tl!("Notes"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_text,
            crate::tl!("Slide text"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_banks,
            crate::tl!("Bank slides"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_triggers,
            crate::tl!("Triggers"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_answers,
            crate::tl!("Answers and feedback"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_alt_text,
            crate::tl!("Alternative text"),
        );
        crate::widgets::checkbox(
            ui,
            &mut editor.ui.review_options.include_narration,
            crate::tl!("Narration"),
        );
        ui.add_space(SPACE_MD);

        ui.label(
            small(crate::tl!(
                "The document follows the linear path. Questions are pictured unanswered."
            ))
            .color(p.text_secondary),
        );
    })
    .response
    .on_disabled_hover_text(crate::tl!("Wait for publishing to finish"));
}

/// Draw the Export Video dialog when it is open.
pub fn show_export_dialog(
    editor: &mut Editor,
    ctx: &egui::Context,
    requests: &mut Vec<EditorRequest>,
) {
    if !editor.ui.show_export_video {
        return;
    }

    let mut open = true;
    let mut close_after = false;
    let desktop = editor.file_ops_available && !cfg!(target_arch = "wasm32");

    Dialog::new(
        crate::tl!("Export video"),
        egui::Id::unique(("coursecraft_dialog", "Export video")),
    )
    .width(crate::dialog::DIALOG_MEDIUM)
    .open(&mut open)
    .show_with_footer(ctx, |dialog| {
        let p = palette(ctx);
        dialog.body(|ui| {
            show_video_export_settings(editor, ui, true);
            ui.add_space(SPACE_MD);

            if !desktop {
                ui.label(small(crate::tl!("Available in the desktop app")).color(p.text_secondary));
                ui.add_space(SPACE_SM);
            }
        });
        // Same primary button in both builds: disabled (not shrunk) in the browser.
        let actions = Actions::new().cancel(crate::tl!("Cancel")).primary_enabled(
            crate::tl!("Export…"),
            desktop,
            crate::tl!("Available in the desktop app"),
        );
        let action = dialog.actions(actions);
        if action == Some(Action::Primary) {
            requests.push(EditorRequest::ExportMp4 {
                width: editor.ui.export_width,
                fps: editor.ui.export_fps,
                captions: editor.ui.export_captions,
                scope: coursecraft_course::PublishScope::EntireCourse,
            });
        }
        close_after = action.is_some();
    });

    if close_after || !open {
        editor.ui.show_export_video = false;
    }
}

/// Draw the Export for Review dialog when it is open.
pub fn show_export_review_dialog(
    editor: &mut Editor,
    ctx: &egui::Context,
    requests: &mut Vec<EditorRequest>,
) {
    if !editor.ui.show_export_review {
        return;
    }

    let mut open = true;
    let mut close_after = false;
    let desktop = editor.file_ops_available && !cfg!(target_arch = "wasm32");
    Dialog::new(
        crate::tl!("Export for review"),
        egui::Id::unique(("coursecraft_dialog", "Export for review")),
    )
    .width(crate::dialog::DIALOG_MEDIUM)
    .open(&mut open)
    .show_with_footer(ctx, |dialog| {
        let p = palette(ctx);
        dialog.body(|ui| {
            show_review_export_settings(editor, ui, editor.ui.review_format, true);
            ui.add_space(SPACE_MD);

            if !desktop {
                ui.label(small(crate::tl!("Available in the desktop app")).color(p.text_secondary));
                ui.add_space(SPACE_SM);
            }
        });
        // Same primary button in both builds: disabled (not shrunk) in the browser.
        let actions = Actions::new().cancel(crate::tl!("Cancel")).primary_enabled(
            crate::tl!("Export…"),
            desktop,
            crate::tl!("Available in the desktop app"),
        );
        let action = dialog.actions(actions);
        if action == Some(Action::Primary) {
            requests.push(EditorRequest::ExportReview {
                format: editor.ui.review_format,
                options: editor.ui.review_options,
                scope: coursecraft_course::PublishScope::EntireCourse,
            });
        }
        close_after = action.is_some();
    });

    if close_after || !open {
        editor.ui.show_export_review = false;
    }
}

/// Show the running export and its Cancel button in the status bar, or the
/// finished one. What it says is cut before its buttons would go under the
/// globe at the end of the bar.
pub fn show_export_status(editor: &mut Editor, ui: &mut egui::Ui) {
    const BAR: f32 = 120.0;
    let p = palette(ui.ctx());
    let gap = ui.spacing().item_spacing.x;
    let room = ui.available_width() - export_status_room(editor, ui);
    let says = |ui: &mut egui::Ui, text: String, room: f32| {
        // Less than this shows no word.
        if room < 24.0 {
            return;
        }
        ui.scope(|ui| {
            ui.set_max_width(room);
            ui.add(egui::Label::new(small(&text).color(p.text_secondary)).truncate())
                .on_hover_text(text);
        });
    };
    if let Some(job) = editor.ui.export_job.clone() {
        ui.separator();
        let total = job.slide_total.max(1);
        let current = job.slide_index.saturating_add(1).min(total);
        let text = format!("Exporting video: slide {current} of {total}");
        says(ui, text, room - BAR - gap);
        let fraction = current as f32 / total as f32;
        let bar = BAR.min(room - gap);
        if bar >= 24.0 {
            ui.add(egui::ProgressBar::new(fraction).desired_width(bar));
        }
        if ui.button(crate::tl!("Cancel")).clicked() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    } else if let Some(message) = editor.ui.export_status.clone() {
        ui.separator();
        says(ui, message, room - gap);
        if ui.button(crate::tl!("Show in folder")).clicked() {
            editor.request(EditorRequest::ShowExported);
        }
        if crate::widgets::icon_button(ui, coursecraft_render::Icon::X, crate::tl!("Dismiss"))
            .clicked()
        {
            editor.ui.export_status = None;
        }
    }
}

/// The room the separator and the buttons of [`show_export_status`] need, with
/// the globe after them; none while it shows nothing.
pub(crate) fn export_status_room(editor: &Editor, ui: &egui::Ui) -> f32 {
    let gap = ui.spacing().item_spacing.x;
    let buttons = if editor.ui.export_job.is_some() {
        button_width(ui, crate::tl!("Cancel"))
    } else if editor.ui.export_status.is_some() {
        button_width(ui, crate::tl!("Show in folder")) + gap + coursecraft_render::CONTROL_COMPACT
    } else {
        return 0.0;
    };
    SEPARATOR + gap + buttons + gap + crate::languages::globe_room(&editor.session.course)
}

/// The room egui gives a separator.
pub(crate) const SEPARATOR: f32 = 6.0;

/// How wide a plain button with this text is.
fn button_width(ui: &egui::Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let words = ui
        .painter()
        .layout_no_wrap(text.to_owned(), font, egui::Color32::PLACEHOLDER);
    words.size().x + ui.spacing().button_padding.x * 2.0
}
