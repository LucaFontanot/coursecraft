//! Hands an importer's report to the Import report window: which area each note belongs to,
//! which slide and object it leads to, and what to do instead where that is known. The words
//! stay the importer's own.

use coursecraft_pptx::SkipKind;
use coursecraft_ui_egui::Editor;
use coursecraft_ui_egui::import_report::{ImportAdvice, ImportArea, ImportRow};

/// The report of a Storyline project.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn show_story(editor: &mut Editor, mut report: coursecraft_story::ImportReport) {
    let translated = |text: &str| {
        text.replace(
            coursecraft_story::EXPERIMENTAL_QUESTION_NOTE,
            coursecraft_ui_egui::tl!(
                "Check the correct answer: this question type is experimental."
            ),
        )
    };
    let start = coursecraft_story::EXPERIMENTAL_NOTE;
    let full = format!("{start}\n\n{}", translated(&report.summary_text()));
    let rows = std::mem::take(&mut report.notes)
        .into_iter()
        .map(|note| {
            let (area, advice) = story_kind(note.kind);
            ImportRow {
                area,
                text: translated(&note.to_string()),
                // The importer names slides in the order it numbers them.
                slide: note.slide.map(|n| format!("slide{n}")),
                object: note.object,
                advice,
            }
        })
        .collect();
    // With its notes taken out the summary is the counts and the fonts.
    let intro = format!("{start}\n\n{}", report.summary_text());
    editor.set_import_rows(full, intro, rows);
}

#[cfg(not(target_arch = "wasm32"))]
fn story_kind(kind: coursecraft_story::NoteKind) -> (ImportArea, Option<ImportAdvice>) {
    use coursecraft_story::NoteKind;
    match kind {
        NoteKind::Object => (ImportArea::Objects, Some(ImportAdvice::DrawAgain)),
        NoteKind::Media => (ImportArea::Media, Some(ImportAdvice::InsertMedia)),
        NoteKind::Trigger => (ImportArea::Triggers, Some(ImportAdvice::MakeTrigger)),
        NoteKind::Condition => (ImportArea::Triggers, Some(ImportAdvice::CheckConditions)),
        NoteKind::Question => (ImportArea::Questions, Some(ImportAdvice::MakeQuestion)),
        NoteKind::Bank => (ImportArea::Questions, Some(ImportAdvice::MakeBank)),
        NoteKind::MotionPath => (ImportArea::Animations, Some(ImportAdvice::AddMotionPath)),
        NoteKind::Animation => (ImportArea::Animations, Some(ImportAdvice::CheckAnimation)),
        NoteKind::Experimental => (ImportArea::Questions, Some(ImportAdvice::CheckAnswer)),
        NoteKind::Repaired => (ImportArea::Slides, None),
        NoteKind::Setting => (ImportArea::Settings, None),
    }
}

/// The report of a SCORM package (a CourseCraft, Rise, Storyline or QTI one as well).
pub(crate) fn show_scorm(editor: &mut Editor, mut report: coursecraft_scorm_import::ImportReport) {
    let full = report.summary_text();
    let ids: Vec<String> = editor
        .session
        .course
        .slides()
        .map(|slide| slide.id.clone())
        .collect();
    let rows = std::mem::take(&mut report.notes)
        .into_iter()
        .map(|note| ImportRow {
            area: if note.slide.is_some() {
                ImportArea::Slides
            } else {
                ImportArea::Course
            },
            text: note.to_string(),
            slide: note.slide.and_then(|n| ids.get(n.checked_sub(1)?).cloned()),
            object: None,
            advice: None,
        })
        .collect();
    editor.set_import_rows(full, report.summary_text(), rows);
}

/// The report of a PowerPoint presentation.
pub(crate) fn show_pptx(editor: &mut Editor, mut report: coursecraft_pptx::ImportReport) {
    let full = report.summary_window_text();
    let rows = std::mem::take(&mut report.items)
        .into_iter()
        .map(|item| {
            let (area, advice) = pptx_kind(item.kind);
            let id = format!("slide{}", item.slide);
            ImportRow {
                area,
                text: format!("Slide {}: {}", item.slide, item.note),
                // A hidden slide is not in the course, so its row leads nowhere.
                slide: editor
                    .session
                    .course
                    .slide(&id)
                    .map(|slide| slide.id.clone()),
                object: None,
                advice,
            }
        })
        .collect();
    editor.set_import_rows(full, report.summary_window_text(), rows);
}

fn pptx_kind(kind: SkipKind) -> (ImportArea, Option<ImportAdvice>) {
    match kind {
        SkipKind::Chart | SkipKind::SmartArt | SkipKind::OleObject => {
            (ImportArea::Objects, Some(ImportAdvice::SaveAsPicture))
        }
        SkipKind::Table => (ImportArea::Objects, Some(ImportAdvice::InsertTable)),
        SkipKind::Connector
        | SkipKind::CustomGeometry
        | SkipKind::EmptyPlaceholder
        | SkipKind::InvalidGeometry
        | SkipKind::SimplifiedChart => (ImportArea::Objects, None),
        SkipKind::Media => (ImportArea::Media, None),
        SkipKind::UndecodablePicture => (ImportArea::Media, Some(ImportAdvice::SaveAsPngOrJpeg)),
        SkipKind::MetafilePart | SkipKind::ExternalTarget => (ImportArea::Media, None),
        SkipKind::Animation => (ImportArea::Animations, Some(ImportAdvice::CheckAnimation)),
        SkipKind::Transition => (ImportArea::Animations, Some(ImportAdvice::ChooseTransition)),
        SkipKind::HiddenSlide => (ImportArea::Slides, Some(ImportAdvice::UnhideSlide)),
        SkipKind::UnsupportedFill
        | SkipKind::RotationOrFlip
        | SkipKind::ShapeAdjustment
        | SkipKind::SchemeColor
        | SkipKind::BulletSymbol
        | SkipKind::Picture3dEffect
        | SkipKind::TextDirection => (ImportArea::Look, None),
    }
}
