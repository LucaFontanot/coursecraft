//! The rows of a motion path card that say how it runs: what starting it again does, how many
//! times it repeats, and whether a duration or a speed times it.

use coursecraft_course::{MAX_MOTION_REPEAT, MOTION_SPEED_RANGE, MotionPath, MotionPathRestart};
use egui::{Ui, vec2};
use serde_json::{Value as Json, json};

use super::{configure_duration_drag, inspector_row, secs_to_clamped_ms};
use crate::tl;

/// **When started again**; returns the `object.update_motion_path` values to run.
pub(super) fn restart_row(ui: &mut Ui, path: &MotionPath) -> Option<Json> {
    let label = |restart: MotionPathRestart| match restart {
        MotionPathRestart::Stay => tl!("Stay at the end"),
        MotionPathRestart::StartOver => tl!("Start over"),
        MotionPathRestart::Continue => tl!("Move on from there"),
    };
    let mut out = None;
    inspector_row(ui, "When started again", |ui| {
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, format!("mp_restart_{}", path.id), width)
            .selected_text(label(path.restart))
            .show_ui(ui, |ui| {
                for choice in [
                    MotionPathRestart::Stay,
                    MotionPathRestart::StartOver,
                    MotionPathRestart::Continue,
                ] {
                    // A path in slide coordinates names the same places every time.
                    let can = choice != MotionPathRestart::Continue || path.relative;
                    let item = egui::Button::selectable(path.restart == choice, label(choice));
                    let picked = ui
                        .add_enabled(can, item)
                        .on_disabled_hover_text(tl!(
                            "Only a relative path can move on: turn Relative on"
                        ))
                        .clicked();
                    if picked {
                        ui.close();
                        if choice != path.restart {
                            out = Some(json!({ "restart": choice }));
                        }
                    }
                }
            });
    });
    out
}

/// **Repeat** and **Timed by**; returns the `object.update_motion_path` values to run.
pub(super) fn run_rows(ui: &mut Ui, path: &MotionPath) -> Option<Json> {
    let mut out = None;
    inspector_row(ui, "Repeat", |ui| {
        let id = ui.make_persistent_id(("mp_repeat", path.id.as_str()));
        let (_, committed) = crate::grid_panel::committed_drag(ui, id, path.repeat, |d| {
            d.speed(0.1).range(1..=MAX_MOTION_REPEAT).suffix("×")
        });
        if let Some(repeat) = committed {
            out = Some(json!({ "repeat": repeat }));
        }
    });
    inspector_row(ui, "Timed by", |ui| {
        let by_speed = path.speed_px_s.is_some();
        let label = |speed: bool| if speed { tl!("Speed") } else { tl!("Duration") };
        let width = ui.available_width().max(30.0);
        crate::widgets::styled_combo(ui, format!("mp_timed_{}", path.id), width)
            .selected_text(label(by_speed))
            .show_ui(ui, |ui| {
                for speed in [false, true] {
                    let picked = ui
                        .selectable_label(by_speed == speed, label(speed))
                        .clicked();
                    if picked && by_speed != speed {
                        out = Some(timing_switch(path, speed));
                    }
                }
            });
    });
    out
}

/// The label of the row holding [`time_field`].
pub(super) fn time_label(path: &MotionPath) -> &'static str {
    if path.speed_px_s.is_some() {
        "Speed"
    } else {
        "Duration"
    }
}

/// The duration or speed field, whichever times the path; returns the
/// `object.update_motion_path` values to run.
pub(super) fn time_field(ui: &mut Ui, path: &MotionPath) -> Option<Json> {
    let size = vec2(64.0, coursecraft_render::CONTROL_COMPACT);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        if let Some(speed) = path.speed_px_s {
            let id = ui.make_persistent_id(("mp_speed", path.id.as_str()));
            let (min, max) = MOTION_SPEED_RANGE;
            let (field, committed) = crate::grid_panel::committed_drag(ui, id, speed, |d| {
                d.speed(2.0)
                    .range(min..=max)
                    .max_decimals(0)
                    .suffix(" px/s")
            });
            let seconds = format!("{:.2}", f64::from(path.leg_ms()) / 1000.0);
            field.on_hover_text(craft_i18n::fmt(
                tl!("One way takes {seconds} s"),
                &[("seconds", &seconds)],
            ));
            committed.map(|speed| json!({ "speed_px_s": speed }))
        } else {
            let id = ui.make_persistent_id(("mp_duration", path.id.as_str()));
            let seconds = f64::from(path.duration_ms) / 1000.0;
            let (_, committed) = crate::grid_panel::committed_drag(ui, id, seconds, |d| {
                configure_duration_drag(d, &(1..=60_000), 0.05)
            });
            committed.map(|s| json!({ "duration_ms": secs_to_clamped_ms(s, 1..=60_000) }))
        }
    })
    .inner
}

/// The values that time `path` by speed or by duration and keep it about as fast as it is.
fn timing_switch(path: &MotionPath, by_speed: bool) -> Json {
    if by_speed {
        let (min, max) = MOTION_SPEED_RANGE;
        let seconds = path.leg_ms().max(1) as f32 / 1000.0;
        let speed = (path.length() / seconds).round();
        let speed = if speed.is_finite() {
            speed.clamp(min, max)
        } else {
            max
        };
        json!({ "speed_px_s": speed })
    } else {
        json!({ "speed_px_s": null, "duration_ms": path.leg_ms().clamp(1, 60_000) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(extra: Json) -> MotionPath {
        let mut value = json!({
            "id": "p", "relative": true, "duration_ms": 2000,
            "points": [{ "x": 0, "y": 0 }, { "x": 300, "y": 400 }]
        });
        for (key, v) in extra.as_object().expect("object") {
            value[key] = v.clone();
        }
        serde_json::from_value(value).expect("path")
    }

    #[test]
    fn switching_the_timing_keeps_the_pace() {
        assert_eq!(
            timing_switch(&path(json!({})), true),
            json!({ "speed_px_s": 250.0 })
        );
        assert_eq!(
            timing_switch(&path(json!({ "speed_px_s": 100.0 })), false),
            json!({ "speed_px_s": null, "duration_ms": 5000 })
        );
        // A path of no length still gets a speed the command takes.
        let still = path(json!({ "points": [{ "x": 0, "y": 0 }, { "x": 0, "y": 0 }] }));
        assert_eq!(timing_switch(&still, true), json!({ "speed_px_s": 1.0 }));
    }
}
