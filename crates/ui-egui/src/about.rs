//! Help › About CourseCraft: name, version, licence, credits and Copy System Info.

use crate::dialog::{Action, Actions, Dialog};
use crate::{Editor, EditorRequest};

/// Draw the About window while it is open.
pub(crate) fn show_about_window(
    editor: &mut Editor,
    ctx: &egui::Context,
    requests: &mut Vec<EditorRequest>,
) {
    if !editor.ui.show_about {
        return;
    }
    let system_info = crate::ribbon::system_info_available(editor);
    let mut open = true;
    let clicked = Dialog::new(
        crate::tl!("About CourseCraft"),
        egui::Id::unique(("coursecraft_dialog", "About CourseCraft")),
    )
    .open(&mut open)
    .width(crate::dialog::DIALOG_SMALL)
    .show_with_footer(ctx, |dialog| {
        dialog.body(|ui| {
            ui.heading("CourseCraft");
            ui.label(crate::i18n::translate_with(
                "Version {version}",
                &[("version", env!("CARGO_PKG_VERSION"))],
            ));
            ui.label(crate::i18n::translate_with(
                "Licence: {licence}",
                &[("licence", env!("CARGO_PKG_LICENSE"))],
            ));
            ui.hyperlink_to(
                crate::tl!("Credits and source code"),
                crate::project_links::CREDITS_URL,
            );
        });
        let (enabled, reason) = match system_info {
            Ok(()) => (true, ""),
            Err(reason) => (false, crate::tl!(reason)),
        };
        dialog.actions(Actions::close().other_enabled(
            crate::tl!("Copy System Info"),
            enabled,
            reason,
        ))
    })
    .and_then(|response| response.inner)
    .flatten();
    match clicked {
        Some(Action::Other(_)) => requests.push(EditorRequest::CopySystemInfo),
        Some(_) => open = false,
        None => {}
    }
    editor.ui.show_about = open;
}
