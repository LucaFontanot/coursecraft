//! Properties › Slide › General › More… of a master or layout: its text by list level
//! (`master.set_text_levels`).

use coursecraft_course::{LevelLook, ListKind, TEXT_LEVELS, TextLevel};
use egui::{DragValue, RichText, Ui};
use serde_json::{Value as Json, json};

use super::{color_swatch_picker, inspector_row, inspector_row_literal};
use crate::Editor;
use crate::text_units::TextUnit;

/// The bullets offered here; Bullets and Numbering has every other one for a text.
const BULLETS: [&str; 5] = ["•", "▪", "–", "✓", "★"];

/// Rows for one level at a time, chosen with the first.
pub(super) fn show(
    editor: &mut Editor,
    ui: &mut Ui,
    master_id: &str,
    actions: &mut Vec<(&'static str, Json)>,
) {
    let course = &editor.session.course;
    let Some(master) = course.master(master_id) else {
        return;
    };
    let mut levels = course.text_levels(master).to_vec();
    let place = std::iter::once(master)
        .chain(course.layouts_of(master_id))
        .chain(course.layout_parent(master))
        .flat_map(|m| &m.objects)
        .find(|object| coursecraft_course::has_levels(object));
    let Some(looks) = place.and_then(|place| coursecraft_course::level_looks(place, &levels))
    else {
        return;
    };
    levels.resize_with(TEXT_LEVELS, TextLevel::default);

    let chosen_id = egui::Id::unique(("text_level_chosen", master_id));
    let mut chosen: usize = ui.data(|d| d.get_temp(chosen_id)).unwrap_or(0);
    chosen = chosen.min(TEXT_LEVELS - 1);
    inspector_row(ui, "Text by list level", |ui| {
        crate::widgets::styled_combo(ui, "text_level_chosen", 110.0)
            .selected_text(level_name(chosen))
            .show_ui(ui, |ui| {
                for level in 0..TEXT_LEVELS {
                    ui.selectable_value(&mut chosen, level, level_name(level));
                }
            });
    });
    ui.data_mut(|d| d.insert_temp(chosen_id, chosen));
    let (Some(level), Some(look)) = (levels.get_mut(chosen), looks.get(chosen)) else {
        return;
    };

    let before = level.clone();
    font_row(editor, ui, level, look);
    let unit = editor.ui.prefs.text_unit;
    let salt = (master_id, chosen);
    number_row(
        ui,
        tl!("Font size"),
        (salt, "size"),
        (&mut level.size, look.size),
        1.0..=400.0,
        Some(unit),
    );
    color_row(
        ui,
        "Font colour",
        (salt, "color"),
        &mut level.color,
        &look.color.0,
    );
    bullet_row(ui, salt, level, look);
    let bullet_color = look.bullet_color.as_ref().unwrap_or(&look.color).0.clone();
    color_row(
        ui,
        "Bullet colour",
        (salt, "bullet_color"),
        &mut level.bullet_color,
        &bullet_color,
    );
    number_row(
        ui,
        tl!("Text starts at"),
        (salt, "margin"),
        (
            &mut level.margin_left,
            look.margin_left.unwrap_or(24.0 * chosen as f32),
        ),
        0.0..=2000.0,
        None,
    );
    number_row(
        ui,
        tl!("Marker position"),
        (salt, "indent"),
        (&mut level.indent, look.indent.unwrap_or(0.0)),
        -2000.0..=2000.0,
        None,
    );
    inspector_row(ui, "", |ui| {
        let p = coursecraft_render::palette(ui.ctx());
        ui.add(
            egui::Label::new(
                coursecraft_render::small(tl!(
                    "The text places of slides follow it until their text is changed."
                ))
                .color(p.text_secondary),
            )
            .wrap(),
        );
    });
    if *level != before {
        actions.push((
            "master.set_text_levels",
            json!({ "master": master_id, "levels": levels }),
        ));
    }
}

fn level_name(level: usize) -> String {
    tl!("Level {n}").replace("{n}", &(level + 1).to_string())
}

/// The button that takes a value off the level again.
fn automatic<T>(ui: &mut Ui, value: &mut Option<T>) {
    if value.is_some() && ui.button(tl!("Automatic")).clicked() {
        *value = None;
    }
}

fn font_row(editor: &mut Editor, ui: &mut Ui, level: &mut TextLevel, look: &LevelLook) {
    use crate::font_picker::FontPickerAction;
    let state = &mut editor.ui;
    let picked = inspector_row(ui, "Font", |ui| {
        let picked = crate::font_picker::show_font_picker(
            ui,
            "text_level",
            &crate::font_picker::displayed_font(&look.font),
            None,
            false,
            &state.properties_lists.font_families,
            &mut state.properties.recent_fonts,
            state.system_fonts.as_deref(),
            &mut state.properties.system_fonts_list_requested,
            &mut state.properties.system_font_search,
            &mut editor.pending_requests,
        );
        automatic(ui, &mut level.font);
        picked
    });
    match picked {
        Some(FontPickerAction::PickCourseOrRecent { family, .. }) => level.font = Some(family),
        Some(FontPickerAction::PickSystem { family, .. }) => {
            level.font = Some(family.clone());
            editor
                .pending_requests
                .push(crate::EditorRequest::AddSystemFont {
                    family,
                    apply: None,
                });
        }
        Some(FontPickerAction::AddFont) => state.properties.add_font_requested = true,
        None => {}
    }
}

/// A number that is written once, when the drag or the typing ends.
fn number_row(
    ui: &mut Ui,
    label: &str,
    salt: impl std::hash::Hash + std::fmt::Debug,
    (value, shown): (&mut Option<f32>, f32),
    range: std::ops::RangeInclusive<f32>,
    unit: Option<TextUnit>,
) {
    let id = egui::Id::unique(("text_level_number", salt));
    inspector_row_literal(ui, label, |ui| {
        let mut number: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(shown);
        let response = match unit {
            Some(unit) => unit.drag_px(ui, &mut number, 1.0, range.clone(), false),
            None => ui.add(
                DragValue::new(&mut number)
                    .speed(1.0)
                    .range(range.clone())
                    .suffix(" px"),
            ),
        };
        if response.dragged() || response.has_focus() {
            ui.data_mut(|d| d.insert_temp(id, number));
        } else {
            ui.data_mut(|d| d.remove::<f32>(id));
        }
        let done = response.drag_stopped() || response.lost_focus();
        if done && number.is_finite() && (number - shown).abs() > 0.01 {
            *value = Some(number.clamp(*range.start(), *range.end()));
        }
        automatic(ui, value);
    });
}

fn color_row(
    ui: &mut Ui,
    label: &str,
    salt: impl std::hash::Hash + std::fmt::Debug,
    value: &mut Option<coursecraft_course::Color>,
    shown: &str,
) {
    inspector_row(ui, label, |ui| {
        let mut hex = shown.to_owned();
        if color_swatch_picker(ui, &mut hex, ("text_level_color", salt), 20.0, 4) {
            *value = Some(coursecraft_course::Color(hex));
        }
        automatic(ui, value);
    });
}

fn bullet_row(ui: &mut Ui, salt: (&str, usize), level: &mut TextLevel, look: &LevelLook) {
    inspector_row(ui, "Bullet", |ui| {
        let shown = match look.list {
            ListKind::None => tl!("None").to_owned(),
            ListKind::Number => tl!("Numbered").to_owned(),
            ListKind::Bullet => look
                .bullet
                .clone()
                .unwrap_or_else(|| tl!("Bulleted").to_owned()),
        };
        let mut pick = None;
        crate::widgets::styled_combo(ui, ("text_level_bullet", salt), 110.0)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                let mut row = |label: &str, list: ListKind, bullet: Option<&str>| {
                    let now = look.list == list && look.bullet.as_deref() == bullet;
                    if ui.selectable_label(now, RichText::new(label)).clicked() {
                        pick = Some((list, bullet.map(str::to_owned)));
                    }
                };
                row(tl!("None"), ListKind::None, None);
                row(tl!("Bulleted"), ListKind::Bullet, None);
                for bullet in BULLETS {
                    row(bullet, ListKind::Bullet, Some(bullet));
                }
                row(tl!("Numbered"), ListKind::Number, None);
            });
        if let Some((list, bullet)) = pick {
            level.list = Some(list);
            level.bullet = bullet;
        }
        if level.list.is_some() && ui.button(tl!("Automatic")).clicked() {
            level.list = None;
            level.bullet = None;
        }
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use coursecraft_course::Course;

    use crate::panels::Section;
    use crate::test_harness::TestHarness;

    #[test]
    fn a_master_with_a_text_place_shows_its_levels() {
        let course = Course::from_json(
            r##"{"schema_version": 1, "id": "c", "title": "Course",
                "masters": [{"id": "m", "title": "Master", "objects": [
                    {"id": "body", "placeholder": "text",
                     "frame": {"x": 40, "y": 40, "w": 600, "h": 300},
                     "kind": {"type": "text", "text": "", "style": {"size": 20}}}]}],
                "scenes": [{"id": "sc", "title": "Scene", "slides": [
                    {"id": "s1", "title": "Slide", "master": "m"}]}]}"##,
        )
        .expect("course");
        let mut h = TestHarness::new(course);
        h.editor.enter_master_view();
        h.editor.selection.slide = "m".into();
        h.editor.ui.properties_tab = crate::properties::PropertiesTab::Slide;
        h.collapse_sections_except(&[Section::SlideGeneral]);
        h.editor
            .ui
            .panels
            .sections
            .set_more_open(Section::SlideGeneral, true);
        for _ in 0..4 {
            h.idle_frame();
        }
        assert!(h.scroll_right_panel_to("Text by list level").is_some());
        assert!(h.scroll_right_panel_to("Marker position").is_some());
    }
}
