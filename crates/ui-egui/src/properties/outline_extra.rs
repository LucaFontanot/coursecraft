//! The Properties rows for an outline's line ends and gradient.

use coursecraft_course::{FillStyle, LineCap, Outline};
use egui::{DragValue, Ui};

use super::shape_text::{default_gradient_stops, show_gradient_stops};
use super::{add_drag_left, inspector_row};
use crate::drag_preview::{DragPhase, track_drag_value};

/// The parts of an outline its colour, width, dash and corner rows do not hold. They travel
/// with every outline the panel writes, so changing the width keeps the gradient.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OutlineExtra {
    pub cap: LineCap,
    pub gradient: Option<FillStyle>,
}

impl OutlineExtra {
    pub(super) fn of(outline: &Outline) -> Self {
        Self {
            cap: outline.cap,
            gradient: outline.gradient.clone(),
        }
    }
}

/// What the rows did this frame.
#[derive(Default)]
pub(super) struct OutlineExtraRows {
    /// A change to store.
    pub(super) changed: bool,
    /// A drag in progress, to preview.
    pub(super) preview: Option<egui::Id>,
}

/// Line ends, and the line's gradient with its angle or centre and stops.
pub(super) fn show_outline_extra(
    ui: &mut Ui,
    id: &str,
    solid: &str,
    extra: &mut OutlineExtra,
) -> OutlineExtraRows {
    let mut out = OutlineExtraRows::default();
    inspector_row(ui, "Line ends", |ui| {
        let label = |cap| match cap {
            LineCap::Flat => tl!("Flat"),
            LineCap::Round => tl!("Round"),
            LineCap::Square => tl!("Square"),
        };
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, format!("{id}_cap"), width)
            .selected_text(label(extra.cap))
            .show_ui(ui, |ui| {
                for cap in [LineCap::Flat, LineCap::Round, LineCap::Square] {
                    out.changed |= ui
                        .selectable_value(&mut extra.cap, cap, label(cap))
                        .changed();
                }
            });
    });
    inspector_row(ui, "Line fill", |ui| {
        let shown = match &extra.gradient {
            Some(FillStyle::Linear { .. }) => 1,
            Some(FillStyle::Radial { .. }) => 2,
            _ => 0,
        };
        let labels = [tl!("Solid"), tl!("Linear gradient"), tl!("Radial gradient")];
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, format!("{id}_gradient"), width)
            .selected_text(labels[shown])
            .show_ui(ui, |ui| {
                for (index, label) in labels.into_iter().enumerate() {
                    if ui.selectable_label(index == shown, label).clicked() && index != shown {
                        extra.gradient = gradient_of(index, extra.gradient.take(), solid);
                        out.changed = true;
                    }
                }
            });
    });
    let mut live = false;
    let mut typed = false;
    let mut add_rect = None;
    ui.push_id((id, "outline_gradient"), |ui| {
        let stops = match &mut extra.gradient {
            Some(FillStyle::Linear { angle, stops }) => {
                drag_row(ui, "Angle", angle, 1.0, 1.0, "°", 0.0..=360.0, &mut out);
                stops
            }
            Some(FillStyle::Radial { center, stops }) => {
                let [x, y] = center;
                drag_row(ui, "Centre X", x, 100.0, 1.0, " %", 0.0..=100.0, &mut out);
                drag_row(ui, "Centre Y", y, 100.0, 1.0, " %", 0.0..=100.0, &mut out);
                stops
            }
            _ => return,
        };
        show_gradient_stops(
            ui,
            stops,
            &mut out.changed,
            &mut live,
            &mut typed,
            &mut out.preview,
            &mut add_rect,
        );
        if out.changed {
            stops.sort_by(|a, b| a.position.total_cmp(&b.position));
        }
    });
    if out.changed
        && let Some(FillStyle::Linear { angle, .. }) = &mut extra.gradient
    {
        // 360 degrees is 0: the file keeps angles below a full turn.
        *angle = angle.rem_euclid(360.0);
    }
    out
}

/// The gradient for the picked kind, keeping the stops of the one before.
fn gradient_of(kind: usize, before: Option<FillStyle>, solid: &str) -> Option<FillStyle> {
    let stops = match before {
        Some(FillStyle::Linear { stops, .. } | FillStyle::Radial { stops, .. }) => stops,
        _ => default_gradient_stops(solid),
    };
    match kind {
        1 => Some(FillStyle::Linear { angle: 0.0, stops }),
        2 => Some(FillStyle::Radial {
            center: [0.5, 0.5],
            stops,
        }),
        _ => None,
    }
}

/// One dragged number, shown as `value * shown_per_unit`.
#[allow(clippy::too_many_arguments)]
pub(super) fn drag_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f32,
    shown_per_unit: f32,
    speed: f64,
    suffix: &str,
    range: std::ops::RangeInclusive<f32>,
    out: &mut OutlineExtraRows,
) {
    inspector_row(ui, label, |ui| {
        let width = ui.available_width().max(30.0);
        let before = *value * shown_per_unit;
        let mut shown = before;
        let response = add_drag_left(
            ui,
            [width, coursecraft_render::CONTROL_COMPACT],
            DragValue::new(&mut shown)
                .speed(speed)
                .range(range)
                .max_decimals(0)
                .suffix(suffix),
        );
        let phase = track_drag_value(ui, &response, &mut shown, before);
        if !shown.is_finite() {
            return;
        }
        match phase {
            DragPhase::Preview => {
                *value = shown / shown_per_unit;
                out.preview = Some(response.id);
            }
            DragPhase::Commit => {
                *value = shown / shown_per_unit;
                out.changed = true;
            }
            DragPhase::Cancelled => *value = shown / shown_per_unit,
            DragPhase::Idle => {}
        }
    });
}
