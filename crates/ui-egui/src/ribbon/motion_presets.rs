//! Animations › Add Motion Path ▾: the ready-made path shapes and Draw Path.

use crate::{DrawTool, Editor, PropertiesTab};
use coursecraft_course::MotionPreset;
use egui::Ui;
use serde_json::{Value as Json, json};

/// Add a motion path to the selected object with `extra` parameters of
/// `object.add_motion_path`. The path plays by itself on the timeline, at the playhead (or when
/// the object appears), and Properties › Animations opens on it.
pub fn add(editor: &mut Editor, extra: Json) {
    let Some(object) = editor.selection.object.clone() else {
        return;
    };
    let slide = editor.selection.slide.clone();
    let playhead = editor.ui.timeline.playhead_ms;
    let start_ms = editor
        .session
        .course
        .slide(&slide)
        .and_then(|s| {
            let (o, layer) = s.object(&object)?;
            let duration_ms = layer
                .and_then(|id| s.layer(id))
                .map_or(s.duration_ms, |layer| layer.duration_ms);
            Some(crate::properties::path_start_at(
                playhead,
                &o.timing,
                duration_ms,
            ))
        })
        .unwrap_or(0);
    let mut params = json!({ "slide": slide, "object": object, "start_ms": start_ms });
    if let (Some(all), Json::Object(extra)) = (params.as_object_mut(), extra) {
        all.extend(extra);
    }
    editor.run("object.add_motion_path", params);
    crate::dock::request_properties_tab(editor, PropertiesTab::Animations);
}

/// The ▾ menu: one row per shape, then Draw Path.
pub fn menu(editor: &mut Editor, ui: &mut Ui) {
    for preset in MotionPreset::ALL {
        if ui.button(tl!(preset.label())).clicked() {
            add(editor, json!({ "preset": preset }));
            ui.close();
        }
    }
    ui.separator();
    if ui
        .button(tl!("Draw Path"))
        .on_hover_text(tl!(
            "Drag on the slide to draw the way the object goes. The line is smoothed into a few curves."
        ))
        .clicked()
    {
        crate::toolbar::insert_draw(editor, DrawTool::MotionPath);
        ui.close();
    }
}
