//! The Properties rows for an object's blend mode and backdrop blur.

use coursecraft_course::{Backdrop, BlendMode, MAX_BACKDROP_BLUR, Object};
use egui::Ui;
use serde_json::{Value as Json, json};

use super::inspector_row;

fn mode_label(mode: BlendMode) -> &'static str {
    match mode {
        BlendMode::Normal => tl!("Normal"),
        BlendMode::Multiply => tl!("Multiply"),
        BlendMode::Screen => tl!("Screen"),
        BlendMode::Overlay => tl!("Overlay"),
        BlendMode::Darken => tl!("Darken"),
        BlendMode::Lighten => tl!("Lighten"),
        BlendMode::SoftLight => tl!("Soft light"),
        BlendMode::Difference => tl!("Difference"),
    }
}

/// Blend mode for every object that takes one; Backdrop blur for those with a body.
pub(super) fn show_backdrop_rows(
    ui: &mut Ui,
    slide_id: &str,
    obj: &Object,
    actions: &mut Vec<(&'static str, Json)>,
) {
    if !Backdrop::blends(&obj.kind) {
        return;
    }
    let current = obj.backdrop.unwrap_or_default();
    let command = |next: Backdrop| {
        let value = if next.is_none() {
            Json::Null
        } else {
            json!(next)
        };
        (
            "object.set_backdrop",
            json!({ "slide": slide_id, "object": obj.id, "backdrop": value }),
        )
    };
    inspector_row(ui, "Blend mode", |ui| {
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, "prop_blend_mode", width)
            .selected_text(mode_label(current.blend))
            .show_ui(ui, |ui| {
                for blend in BlendMode::ALL {
                    let chosen = blend == current.blend;
                    if ui.selectable_label(chosen, mode_label(blend)).clicked() && !chosen {
                        actions.push(command(Backdrop { blend, ..current }));
                    }
                }
            });
    });
    if !Backdrop::blurs(&obj.kind) {
        return;
    }
    inspector_row(ui, "Backdrop blur", |ui| {
        let id = egui::Id::unique(("backdrop_blur", obj.id.as_str()));
        if let Some(cmd) = crate::drag_preview::live_committed_number(
            ui,
            id,
            current.blur,
            0.0..=MAX_BACKDROP_BLUR,
            " px",
            slide_id,
            |blur| command(Backdrop { blur, ..current }),
        ) {
            actions.push(cmd);
        }
    });
}
