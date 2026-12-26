//! Properties › Slide › Background: the layers over the background.

use coursecraft_course::{
    BackgroundLayer, Color, FillStyle, MAX_BACKGROUND_LAYERS, PictureFillMode,
};
use egui::Ui;
use serde_json::{Value as Json, json};

use super::outline_extra::{OutlineExtraRows, drag_row};
use super::shape_text::{default_gradient_stops, show_gradient_stops};
use super::{inspector_row, is_committed, show_color_field};

/// The layer **Add Layer** adds: a light veil, which reads over any picture.
fn next_layer() -> BackgroundLayer {
    BackgroundLayer {
        color: Color("#FFFFFF".into()),
        fill_style: None,
        opacity: 0.5,
    }
}

/// A row button that moves or removes a layer.
#[derive(Clone, Copy)]
enum Change {
    Up(usize),
    Down(usize),
    Remove(usize),
}

/// Apply `change`; `false` when it names no layer.
fn apply(layers: &mut Vec<BackgroundLayer>, change: Change) -> bool {
    match change {
        Change::Up(i) if i + 1 < layers.len() => layers.swap(i, i + 1),
        Change::Down(i) if i > 0 && i < layers.len() => layers.swap(i, i - 1),
        Change::Remove(i) if i < layers.len() => {
            layers.remove(i);
        }
        _ => return false,
    }
    true
}

/// The rows of every layer, topmost first, and the button that adds one.
pub(super) fn show_background_layers(
    ui: &mut Ui,
    layers: &mut Vec<BackgroundLayer>,
    slide_id: &str,
    media_names: &[String],
) -> Vec<(&'static str, Json)> {
    let mut out = OutlineExtraRows::default();
    let count = layers.len();
    if count < MAX_BACKGROUND_LAYERS {
        inspector_row(ui, "", |ui| {
            if ui
                .button(tl!("Add Layer"))
                .on_hover_text(tl!(
                    "A colour, gradient or picture over the background and under every object"
                ))
                .clicked()
            {
                layers.push(next_layer());
                out.changed = true;
            }
        });
    }
    let mut change = None;
    for (index, layer) in layers.iter_mut().enumerate().take(count).rev() {
        ui.push_id(("background_layer", index), |ui| {
            let title = craft_i18n::fmt(tl!("Layer {n}"), &[("n", &(index + 1).to_string())]);
            inspector_row(ui, &title, |ui| {
                if let Some(picked) = order_buttons(ui, index, count) {
                    change = Some(picked);
                }
            });
            show_layer(ui, layer, media_names, &mut out);
        });
    }
    if let Some(change) = change {
        out.changed |= apply(layers, change);
    }
    let command = || {
        (
            "slide.set_background",
            json!({ "slide": slide_id, "layers": layers }),
        )
    };
    if out.changed {
        return vec![command()];
    }
    if let Some(widget) = out.preview {
        crate::drag_preview::submit_preview(ui.ctx(), widget, slide_id, vec![command()]);
    }
    Vec::new()
}

fn order_buttons(ui: &mut Ui, index: usize, count: usize) -> Option<Change> {
    let mut picked = None;
    if crate::widgets::icon_button_enabled_reason(
        ui,
        coursecraft_render::Icon::ArrowUp,
        index + 1 < count,
        tl!("Move layer up"),
        tl!("Already the top layer"),
    )
    .clicked()
    {
        picked = Some(Change::Up(index));
    }
    if crate::widgets::icon_button_enabled_reason(
        ui,
        coursecraft_render::Icon::ArrowDown,
        index > 0,
        tl!("Move layer down"),
        tl!("Already the bottom layer"),
    )
    .clicked()
    {
        picked = Some(Change::Down(index));
    }
    if crate::widgets::icon_button_danger(
        ui,
        coursecraft_render::Icon::Trash,
        true,
        tl!("Remove layer"),
    )
    .clicked()
    {
        picked = Some(Change::Remove(index));
    }
    picked
}

/// Which entry of the Fill type list a layer is, or `None` for a pattern (imported only).
fn kind_of(layer: &BackgroundLayer) -> Option<usize> {
    match &layer.fill_style {
        None => Some(0),
        Some(FillStyle::Linear { .. }) => Some(1),
        Some(FillStyle::Radial { .. }) => Some(2),
        Some(FillStyle::Picture { .. }) => Some(3),
        Some(FillStyle::Pattern { .. }) => None,
    }
}

/// The fill for the picked entry, keeping the stops of the gradient before it.
fn fill_of(kind: usize, layer: &BackgroundLayer, picture: Option<&String>) -> Option<FillStyle> {
    let stops = || match &layer.fill_style {
        Some(FillStyle::Linear { stops, .. } | FillStyle::Radial { stops, .. }) => stops.clone(),
        _ => default_gradient_stops(&layer.color.0),
    };
    match kind {
        1 => Some(FillStyle::Linear {
            angle: 0.0,
            stops: stops(),
        }),
        2 => Some(FillStyle::Radial {
            center: [0.5, 0.5],
            stops: stops(),
        }),
        3 => picture.map(|src| FillStyle::Picture {
            src: src.clone(),
            mode: PictureFillMode::Fill,
            tile_scale: [1.0, 1.0],
        }),
        _ => None,
    }
}

fn show_layer(
    ui: &mut Ui,
    layer: &mut BackgroundLayer,
    media_names: &[String],
    out: &mut OutlineExtraRows,
) {
    let pictures: Vec<&String> = media_names
        .iter()
        .filter(|name| coursecraft_course::is_image_src(name))
        .collect();
    let current = kind_of(layer);
    inspector_row(ui, "Fill type", |ui| {
        let labels = [
            tl!("Solid"),
            tl!("Linear gradient"),
            tl!("Radial gradient"),
            tl!("Picture"),
        ];
        let shown = current
            .and_then(|kind| labels.get(kind).copied())
            .unwrap_or(tl!("Pattern"));
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, "background_layer_fill", width)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (kind, label) in labels.into_iter().enumerate() {
                    // A picture layer needs a picture the course already has.
                    let usable = kind != 3 || !pictures.is_empty();
                    let response = ui
                        .add_enabled_ui(usable, |ui| {
                            ui.selectable_label(current == Some(kind), label)
                        })
                        .inner
                        .on_disabled_hover_text(tl!("Add a picture to the course first"));
                    if response.clicked() && current != Some(kind) {
                        layer.fill_style = fill_of(kind, layer, pictures.first().copied());
                        out.changed = true;
                    }
                }
            });
    });
    match &mut layer.fill_style {
        None => {
            inspector_row(ui, "Colour", |ui| {
                let (response, valid) =
                    show_color_field(ui, "", &mut layer.color.0, "prop_background_layer_color");
                if is_committed(&response, ui) && valid {
                    out.changed = true;
                }
            });
        }
        Some(FillStyle::Linear { angle, stops }) => {
            drag_row(ui, tl!("Angle"), angle, 1.0, 1.0, "°", 0.0..=360.0, out);
            show_stops(ui, stops, out);
            if out.changed {
                // 360 degrees is 0: the file keeps angles below a full turn.
                *angle = angle.rem_euclid(360.0);
            }
        }
        Some(FillStyle::Radial { center, stops }) => {
            let [x, y] = center;
            drag_row(ui, tl!("Centre X"), x, 100.0, 1.0, " %", 0.0..=100.0, out);
            drag_row(ui, tl!("Centre Y"), y, 100.0, 1.0, " %", 0.0..=100.0, out);
            show_stops(ui, stops, out);
        }
        Some(FillStyle::Picture { src, mode, .. }) => {
            show_picture(ui, src, mode, &pictures, out);
        }
        Some(FillStyle::Pattern { .. }) => {}
    }
    drag_row(
        ui,
        tl!("Opacity"),
        &mut layer.opacity,
        100.0,
        1.0,
        " %",
        0.0..=100.0,
        out,
    );
}

fn show_stops(
    ui: &mut Ui,
    stops: &mut Vec<coursecraft_course::GradientStop>,
    out: &mut OutlineExtraRows,
) {
    let (mut live, mut typed, mut add_rect) = (false, false, None);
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
}

fn show_picture(
    ui: &mut Ui,
    src: &mut String,
    mode: &mut PictureFillMode,
    pictures: &[&String],
    out: &mut OutlineExtraRows,
) {
    inspector_row(ui, "Image", |ui| {
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, "background_layer_picture", width)
            .selected_text(src.clone())
            .show_ui(ui, |ui| {
                for name in pictures {
                    let current = *src == **name;
                    if ui.selectable_label(current, name.as_str()).clicked() && !current {
                        src.clone_from(name);
                        out.changed = true;
                    }
                }
            });
    });
    inspector_row(ui, "Picture fit", |ui| {
        let label = |mode| match mode {
            PictureFillMode::Stretch => tl!("Stretch"),
            PictureFillMode::Fill => tl!("Fill"),
            PictureFillMode::Tile => tl!("Tile"),
        };
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, "background_layer_fit", width)
            .selected_text(label(*mode))
            .show_ui(ui, |ui| {
                for value in [
                    PictureFillMode::Stretch,
                    PictureFillMode::Fill,
                    PictureFillMode::Tile,
                ] {
                    out.changed |= ui.selectable_value(mode, value, label(value)).changed();
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layers() -> Vec<BackgroundLayer> {
        ["#111111", "#222222", "#333333"]
            .into_iter()
            .map(|hex| BackgroundLayer {
                color: Color(hex.into()),
                ..next_layer()
            })
            .collect()
    }

    fn colours(layers: &[BackgroundLayer]) -> Vec<&str> {
        layers.iter().map(|l| l.color.0.as_str()).collect()
    }

    #[test]
    fn layers_move_and_go_by_their_row_buttons() {
        let mut list = layers();
        assert!(apply(&mut list, Change::Up(0)));
        assert_eq!(colours(&list), ["#222222", "#111111", "#333333"]);
        assert!(apply(&mut list, Change::Down(2)));
        assert_eq!(colours(&list), ["#222222", "#333333", "#111111"]);
        assert!(apply(&mut list, Change::Remove(1)));
        assert_eq!(colours(&list), ["#222222", "#111111"]);
        for change in [Change::Up(1), Change::Down(0), Change::Remove(2)] {
            assert!(!apply(&mut list, change));
        }
    }

    #[test]
    fn a_gradient_keeps_its_stops_when_its_kind_changes() {
        let mut layer = next_layer();
        layer.fill_style = fill_of(1, &layer, None);
        let Some(FillStyle::Linear { stops, .. }) = layer.fill_style.clone() else {
            panic!("a linear gradient");
        };
        let Some(FillStyle::Radial { stops: kept, .. }) = fill_of(2, &layer, None) else {
            panic!("a radial gradient");
        };
        assert_eq!(stops, kept);
        assert_eq!(fill_of(0, &layer, None), None);
        assert_eq!(fill_of(3, &layer, None), None, "no picture in the course");
    }
}
