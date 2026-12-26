//! The Properties rows for an outline's line ends and gradient.

use coursecraft_course::{Color, FillStyle, LineCap, Object, Outline};
use egui::{DragValue, Ui};
use serde_json::Value as Json;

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

    /// The extras to store with the colour `picked` over an outline of colour `before`: a new
    /// plain colour replaces a gradient, which would hide it.
    pub(super) fn with_colour(&self, picked: &str, before: Option<&Color>) -> Self {
        let mut extra = self.clone();
        if before.is_none_or(|before| before.0 != picked.trim()) {
            extra.gradient = None;
        }
        extra
    }
}

/// The one thing an edit for several objects changes in their outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutlineEdit {
    /// Turned on, or off.
    Shown(bool),
    Colour,
    Width,
    Dash,
}

/// The outline an object gets from an edit for several ones. `own` is what it has and `shown`
/// what the panel shows, both as JSON or null. Only the edited part comes from the panel, so
/// each object keeps its own gradient, line ends and the rest.
fn edited_outline(own: &Json, shown: &Json, edit: OutlineEdit) -> Json {
    let keys: &[&str] = match edit {
        OutlineEdit::Shown(false) => return Json::Null,
        OutlineEdit::Shown(true) if own.is_null() => return shown.clone(),
        OutlineEdit::Shown(true) => &[],
        OutlineEdit::Colour => &["color"],
        OutlineEdit::Width => &["width"],
        OutlineEdit::Dash => &["dash", "dash_pattern"],
    };
    let mut out = own.clone();
    let Some(fields) = out.as_object_mut() else {
        // An object without an outline has nothing to change.
        return Json::Null;
    };
    if edit == OutlineEdit::Colour && fields.get("color") != shown.get("color") {
        fields.remove("gradient");
    }
    for &key in keys {
        match shown.get(key) {
            Some(value) => fields.insert(key.to_owned(), value.clone()),
            None => fields.remove(key),
        };
    }
    out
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
                drag_row(
                    ui,
                    tl!("Angle"),
                    angle,
                    1.0,
                    1.0,
                    "°",
                    0.0..=360.0,
                    &mut out,
                );
                stops
            }
            Some(FillStyle::Radial { center, stops }) => {
                let [x, y] = center;
                drag_row(
                    ui,
                    tl!("Centre X"),
                    x,
                    100.0,
                    1.0,
                    " %",
                    0.0..=100.0,
                    &mut out,
                );
                drag_row(
                    ui,
                    tl!("Centre Y"),
                    y,
                    100.0,
                    1.0,
                    " %",
                    0.0..=100.0,
                    &mut out,
                );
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

/// The commands that make `edit` to every one of `objects` that it changes.
pub(super) fn outline_edit_commands(
    slide_id: &str,
    objects: &[Object],
    shown: &Json,
    edit: OutlineEdit,
) -> Vec<(&'static str, Json)> {
    objects
        .iter()
        .filter_map(|object| {
            let mut kind = serde_json::to_value(&object.kind).ok()?;
            let own = kind.get("outline").cloned().unwrap_or(Json::Null);
            let next = edited_outline(&own, shown, edit);
            if next == own {
                return None;
            }
            kind["outline"] = next;
            Some((
                "object.update",
                serde_json::json!({ "slide": slide_id, "object": object.id, "kind": kind }),
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_edit_for_several_objects_changes_one_thing_of_each() {
        let gradient = json!({ "type": "linear", "angle": 0.0, "stops": [] });
        let own = json!({
            "color": "#111111", "width": 2.0, "dash": "dash", "dash_pattern": [4.0, 2.0],
            "cap": "round", "join": "bevel", "gradient": gradient,
        });
        let shown = json!({ "color": "#222222", "width": 5.0, "dash": "dot" });

        let wider = edited_outline(&own, &shown, OutlineEdit::Width);
        let mut expected = own.clone();
        expected["width"] = json!(5.0);
        assert_eq!(wider, expected);

        let dotted = edited_outline(&own, &shown, OutlineEdit::Dash);
        assert_eq!(dotted["dash"], "dot");
        assert!(dotted.get("dash_pattern").is_none());
        assert_eq!(
            (&dotted["width"], &dotted["gradient"]),
            (&json!(2.0), &gradient)
        );

        let coloured = edited_outline(&own, &shown, OutlineEdit::Colour);
        assert_eq!(
            (&coloured["color"], &coloured["cap"]),
            (&json!("#222222"), &json!("round"))
        );
        assert!(coloured.get("gradient").is_none(), "the new colour shows");
        let same = json!({ "color": "#111111", "width": 5.0, "dash": "dot" });
        assert_eq!(edited_outline(&own, &same, OutlineEdit::Colour), own);

        assert_eq!(edited_outline(&own, &shown, OutlineEdit::Shown(true)), own);
        assert_eq!(
            edited_outline(&Json::Null, &shown, OutlineEdit::Shown(true)),
            shown
        );
        assert!(edited_outline(&own, &shown, OutlineEdit::Shown(false)).is_null());
        assert!(edited_outline(&Json::Null, &shown, OutlineEdit::Width).is_null());
    }

    #[test]
    fn only_the_objects_an_edit_changes_get_a_command() {
        let object = |id: &str, outline: Json| -> Object {
            serde_json::from_value(json!({
                "id": id, "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
                "kind": {
                    "type": "shape", "shape": "rectangle", "fill": "#FFFFFF", "outline": outline
                }
            }))
            .expect("object")
        };
        let round = object(
            "round",
            json!({ "color": "#111111", "width": 2.0, "cap": "round" }),
        );
        let same = object("same", json!({ "color": "#333333", "width": 5.0 }));
        let bare = object("bare", Json::Null);
        let shown = json!({ "color": "#222222", "width": 5.0, "dash": "solid" });
        let commands =
            outline_edit_commands("one", &[round, same, bare], &shown, OutlineEdit::Width);
        assert_eq!(commands.len(), 1, "{commands:?}");
        let (id, params) = &commands[0];
        assert_eq!((*id, &params["object"]), ("object.update", &json!("round")));
        let outline = &params["kind"]["outline"];
        assert_eq!(
            (&outline["width"], &outline["cap"], &outline["color"]),
            (&json!(5.0), &json!("round"), &json!("#111111"))
        );
    }

    #[test]
    fn a_new_plain_colour_replaces_the_gradient() {
        let extra = OutlineExtra {
            cap: LineCap::Round,
            gradient: gradient_of(1, None, "#FF0000"),
        };
        let red = Color("#FF0000".into());
        assert_eq!(extra.with_colour(" #FF0000 ", Some(&red)), extra);
        let plain = extra.with_colour("#00FF00", Some(&red));
        assert_eq!((plain.cap, plain.gradient), (LineCap::Round, None));
    }
}
