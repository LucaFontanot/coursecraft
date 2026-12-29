//! The Properties rows for an object's further shadows.

use coursecraft_course::{Color, MAX_SHADOWS_PER_OBJECT, Shadow, ShadowLayer};
use egui::{DragValue, Ui};

use super::shape_text::{alpha_to_percent, apply_color_alpha, set_color_alpha_percent};
use super::{add_drag_left, inspector_row, inspector_row_literal, is_committed, show_color_field};
use crate::drag_preview::{DragPhase, track_drag_value};

/// What the rows did this frame.
#[derive(Default)]
pub(super) struct ShadowRows {
    /// A change to store.
    pub(super) changed: bool,
    /// A drag in progress, to preview.
    pub(super) preview: Option<egui::Id>,
}

/// The shadow **Add Shadow** adds under the ones already there: a wide, soft one below.
fn next_layer() -> ShadowLayer {
    ShadowLayer {
        color: Color("#00000040".into()),
        offset_x: 0.0,
        offset_y: 12.0,
        blur: 24.0,
        inner: false,
    }
}

/// The Inside box. With a reason why it draws nothing it can only be cleared.
pub(super) fn inside_checkbox(ui: &mut Ui, inner: &mut bool, no_inner: Option<&str>) -> bool {
    let enabled = no_inner.is_none() || *inner;
    let response =
        crate::widgets::checkbox_enabled(ui, enabled, inner, "", no_inner.unwrap_or_default());
    let changed = response.changed();
    if let Some(reason) = no_inner
        && enabled
    {
        response.on_hover_text(reason);
    }
    changed
}

/// The rows of every shadow after the first, and the button that adds one.
pub(super) fn show_more_shadows(
    ui: &mut Ui,
    shadow: &mut Shadow,
    no_inner: Option<&str>,
) -> ShadowRows {
    let mut out = ShadowRows::default();
    let mut remove = None;
    for (index, layer) in shadow.more.iter_mut().enumerate() {
        ui.push_id(("more_shadow", index), |ui| {
            let title = craft_i18n::fmt(tl!("Shadow {n}"), &[("n", &(index + 2).to_string())]);
            inspector_row_literal(ui, &title, |ui| {
                if crate::widgets::icon_button_danger(
                    ui,
                    coursecraft_render::Icon::Trash,
                    true,
                    tl!("Remove Shadow"),
                )
                .clicked()
                {
                    remove = Some(index);
                }
            });
            show_layer(ui, layer, no_inner, &mut out);
        });
    }
    if let Some(index) = remove
        && index < shadow.more.len()
    {
        shadow.more.remove(index);
        out.changed = true;
    }
    if shadow.more.len() + 1 < MAX_SHADOWS_PER_OBJECT {
        inspector_row(ui, "", |ui| {
            if ui.button(tl!("Add Shadow")).clicked() {
                shadow.more.push(next_layer());
                out.changed = true;
            }
        });
    }
    out
}

fn show_layer(ui: &mut Ui, layer: &mut ShadowLayer, no_inner: Option<&str>, out: &mut ShadowRows) {
    let alpha = coursecraft_render::parse_color(&layer.color).map_or(255, |c| c.a());
    inspector_row(ui, "Inside", |ui| {
        out.changed |= inside_checkbox(ui, &mut layer.inner, no_inner);
    });
    inspector_row(ui, "Colour", |ui| {
        let (response, valid) =
            show_color_field(ui, "", &mut layer.color.0, "prop_more_shadow_color");
        if is_committed(&response, ui) && valid {
            // The picker sets the colour alone: the opacity has its own row.
            apply_color_alpha(&mut layer.color, alpha);
            out.changed = true;
        }
    });
    inspector_row(ui, "Opacity", |ui| {
        let width = ui.available_width().max(30.0);
        let before = alpha_to_percent(alpha);
        let mut percent = before;
        let response = add_drag_left(
            ui,
            [width, coursecraft_render::CONTROL_COMPACT],
            DragValue::new(&mut percent)
                .speed(1.0)
                .range(0.0..=100.0)
                .fixed_decimals(0)
                .suffix(" %"),
        );
        match track_drag_value(ui, &response, &mut percent, before) {
            DragPhase::Preview if percent.is_finite() => {
                set_color_alpha_percent(&mut layer.color, percent);
                out.preview = Some(response.id);
            }
            DragPhase::Commit if percent.is_finite() => {
                set_color_alpha_percent(&mut layer.color, percent);
                out.changed = true;
            }
            DragPhase::Cancelled => {
                set_color_alpha_percent(&mut layer.color, percent);
            }
            _ => {}
        }
    });
    for (label, value, range) in [
        ("Offset X", &mut layer.offset_x, -200.0..=200.0),
        ("Offset Y", &mut layer.offset_y, -200.0..=200.0),
        ("Blur", &mut layer.blur, 0.0..=100.0),
    ] {
        inspector_row(ui, label, |ui| {
            let width = ui.available_width().max(30.0);
            let before = *value;
            let response = add_drag_left(
                ui,
                [width, coursecraft_render::CONTROL_COMPACT],
                DragValue::new(value).speed(0.5).range(range).suffix(" px"),
            );
            match track_drag_value(ui, &response, value, before) {
                DragPhase::Preview if value.is_finite() => out.preview = Some(response.id),
                DragPhase::Commit if value.is_finite() => out.changed = true,
                _ => {}
            }
        });
    }
}
