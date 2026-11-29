//! Variables bottom panel: table of variables, inline value editing, add and delete.

use coursecraft_course::{Course, Value, ValueKind};
use egui::{DragValue, RichText, ScrollArea, TextEdit, Ui};
use serde_json::Value as Json;
use std::collections::HashMap;

/// Human-readable name for a ValueKind.
#[must_use]
pub fn value_kind_name(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Bool => "Boolean",
        ValueKind::Number => "Number",
        ValueKind::Text => "Text",
    }
}

pub const ALL_VALUE_KINDS: [ValueKind; 3] = [ValueKind::Bool, ValueKind::Number, ValueKind::Text];

/// Interaction and edit state for the Variables panel.
#[derive(Debug, Clone, PartialEq)]
pub struct VariablesState {
    pub last_synced_revision: u64,

    // Add variable form
    pub new_name: String,
    pub new_kind: ValueKind,
    pub new_val_bool: bool,
    pub new_val_num: f64,
    pub new_val_text: String,

    // In-place edit buffers
    pub edit_num: HashMap<String, f64>,
    pub edit_text: HashMap<String, String>,
}

impl Default for VariablesState {
    fn default() -> Self {
        Self {
            last_synced_revision: u64::MAX,
            new_name: String::new(),
            new_kind: ValueKind::Number,
            new_val_bool: false,
            new_val_num: 0.0,
            new_val_text: String::new(),
            edit_num: HashMap::new(),
            edit_text: HashMap::new(),
        }
    }
}

impl VariablesState {
    /// Resync edit buffers with course variables on revision change.
    pub fn sync(&mut self, course: &Course, revision: u64) {
        if self.last_synced_revision == revision {
            return;
        }
        self.last_synced_revision = revision;

        for v in &course.variables {
            match &v.value {
                Value::Number(n) => {
                    self.edit_num.insert(v.name.clone(), *n);
                }
                Value::Text(t) => {
                    self.edit_text.insert(v.name.clone(), t.clone());
                }
                Value::Bool(_) => {}
            }
        }
    }
}

/// Render the Variables bottom panel.
pub fn show_variables_tab(
    editor: &mut crate::Editor,
    ui: &mut Ui,
    actions: &mut Vec<(&'static str, Json)>,
) {
    editor
        .ui
        .variables
        .sync(&editor.session.course, editor.session.revision);

    let vars = editor.session.course.variables.clone();

    // 1. Add Variable bar (header button hidden when empty so there is only one primary action)
    let p = coursecraft_render::palette(ui.ctx());
    ui.horizontal(|ui| {
        ui.label(coursecraft_render::caption("Add variable").color(p.text_secondary));

        let name_resp = ui.add(
            TextEdit::singleline(&mut editor.ui.variables.new_name)
                .hint_text("Name")
                .desired_width(120.0),
        );

        crate::widgets::styled_combo(ui, "var_new_type_combo", crate::widgets::COMBO_MIN_WIDTH)
            .selected_text(value_kind_name(editor.ui.variables.new_kind))
            .show_ui(ui, |ui| {
                for kind in ALL_VALUE_KINDS {
                    ui.selectable_value(
                        &mut editor.ui.variables.new_kind,
                        kind,
                        value_kind_name(kind),
                    );
                }
            });

        match editor.ui.variables.new_kind {
            ValueKind::Bool => {
                ui.checkbox(&mut editor.ui.variables.new_val_bool, "Initial: true/false");
            }
            ValueKind::Number => {
                ui.add(
                    DragValue::new(&mut editor.ui.variables.new_val_num)
                        .speed(1.0)
                        .prefix("Value "),
                );
            }
            ValueKind::Text => {
                ui.add(
                    TextEdit::singleline(&mut editor.ui.variables.new_val_text)
                        .hint_text("Initial text")
                        .desired_width(140.0),
                );
            }
        }

        let trimmed_name = editor.ui.variables.new_name.trim();
        let name_error = variable_name_error(trimmed_name, &vars);
        let name_valid = name_error.is_none();
        let enter_pressed = ui.input(|i| i.key_pressed(egui::Key::Enter))
            && (name_resp.has_focus() || name_resp.lost_focus());
        let mut add_clicked = false;
        if !vars.is_empty() {
            let add_btn = egui::Button::new(coursecraft_render::body("+ Add").color(p.accent_text))
                .fill(egui::Color32::TRANSPARENT);
            add_clicked = ui
                .add_enabled(name_valid, add_btn)
                .on_disabled_hover_text(
                    name_error.unwrap_or_else(|| tl!("Enter a unique variable name")),
                )
                .clicked();
        }
        if name_valid && (add_clicked || enter_pressed) {
            let name = editor.ui.variables.new_name.trim().to_owned();
            let val = match editor.ui.variables.new_kind {
                ValueKind::Bool => Value::Bool(editor.ui.variables.new_val_bool),
                ValueKind::Number => Value::Number(editor.ui.variables.new_val_num),
                ValueKind::Text => Value::Text(editor.ui.variables.new_val_text.clone()),
            };

            actions.push((
                "variable.add",
                serde_json::json!({
                    "name": name,
                    "value": val,
                }),
            ));
            editor.ui.variables.new_name.clear();
            editor.ui.variables.new_val_text.clear();
            editor.ui.variables.new_val_num = 0.0;
            editor.ui.variables.new_val_bool = false;
        }
    });

    if let Some(err) = variable_name_error(editor.ui.variables.new_name.trim(), &vars)
        .filter(|_| !editor.ui.variables.new_name.trim().is_empty())
    {
        ui.colored_label(p.danger, err);
    }

    ui.separator();

    // 2. Variables table
    ScrollArea::vertical()
        .id_salt("variables_table_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if vars.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(20.0);
                    ui.label(
                        RichText::new(
                            "No variables yet. Variables remember choices and scores across slides.",
                        )
                        .color(p.text_secondary)
                        .size(coursecraft_render::SIZE_BODY),
                    );
                    ui.add_space(12.0);
                    let trimmed = editor.ui.variables.new_name.trim();
                    let empty_add_err = if trimmed.is_empty() {
                        None
                    } else {
                        variable_name_error(trimmed, &vars)
                    };
                    let can_empty_add = empty_add_err.is_none();
                    let empty_add_clicked = ui
                        .add_enabled_ui(can_empty_add, |ui| {
                            crate::primary_button(ui, "+ Add variable")
                        })
                        .inner
                        .on_disabled_hover_text(
                            empty_add_err.unwrap_or_else(|| tl!("Enter a unique variable name")),
                        )
                        .clicked();
                    if can_empty_add && empty_add_clicked {
                        let name = if trimmed.is_empty() {
                            "var1".to_owned()
                        } else {
                            trimmed.to_owned()
                        };
                        let val = match editor.ui.variables.new_kind {
                            ValueKind::Bool => Value::Bool(editor.ui.variables.new_val_bool),
                            ValueKind::Number => Value::Number(editor.ui.variables.new_val_num),
                            ValueKind::Text => {
                                Value::Text(editor.ui.variables.new_val_text.clone())
                            }
                        };
                        actions.push((
                            "variable.add",
                            serde_json::json!({
                                "name": name,
                                "value": val,
                            }),
                        ));
                        editor.ui.variables.new_name.clear();
                        editor.ui.variables.new_val_text.clear();
                        editor.ui.variables.new_val_num = 0.0;
                        editor.ui.variables.new_val_bool = false;
                    }
                });
                return;
            }

            egui::Grid::new("variables_grid")
                .striped(true)
                .min_col_width(80.0)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    ui.label(RichText::new("Name").strong());
                    ui.label(RichText::new("Type").strong());
                    ui.label(RichText::new("Initial value").strong());
                    ui.label(RichText::new("Actions").strong());
                    ui.end_row();

                    for var in &vars {
                        ui.allocate_ui_with_layout(
                            egui::vec2(180.0, coursecraft_render::CONTROL_COMPACT),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.set_max_width(180.0);
                                let lbl = ui.add(egui::Label::new(&var.name).truncate());
                                if var.name.len() > 24 {
                                    lbl.on_hover_text(&var.name);
                                }
                            },
                        );
                        ui.label(value_kind_name(var.value.kind()));

                        match &var.value {
                            Value::Bool(b) => {
                                let mut val = *b;
                                if ui.checkbox(&mut val, "").changed() && val != *b {
                                    actions.push((
                                        "variable.set_value",
                                        serde_json::json!({
                                            "name": var.name,
                                            "value": val,
                                        }),
                                    ));
                                }
                            }
                            Value::Number(orig_n) => {
                                let entry = editor
                                    .ui
                                    .variables
                                    .edit_num
                                    .entry(var.name.clone())
                                    .or_insert(*orig_n);
                                let r = ui.add(DragValue::new(entry).speed(1.0));
                                let enter =
                                    r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (r.drag_stopped() || r.lost_focus() || enter)
                                    && entry.is_finite()
                                    && *entry != *orig_n
                                {
                                    actions.push((
                                        "variable.set_value",
                                        serde_json::json!({
                                            "name": var.name,
                                            "value": *entry,
                                        }),
                                    ));
                                }
                            }
                            Value::Text(orig_t) => {
                                let entry = editor
                                    .ui
                                    .variables
                                    .edit_text
                                    .entry(var.name.clone())
                                    .or_insert_with(|| orig_t.clone());
                                let r = ui.add(TextEdit::singleline(entry).desired_width(180.0));
                                let enter =
                                    r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (r.lost_focus() || enter) && entry != orig_t {
                                    actions.push((
                                        "variable.set_value",
                                        serde_json::json!({
                                            "name": var.name,
                                            "value": entry.as_str(),
                                        }),
                                    ));
                                }
                            }
                        }

                        if crate::destructive_action_button(ui, "Delete")
                            .on_hover_text("Delete variable")
                            .clicked()
                        {
                            actions.push((
                                "variable.delete",
                                serde_json::json!({
                                    "name": var.name,
                                }),
                            ));
                        }

                        ui.end_row();
                    }
                });
        });
}

fn variable_name_error(
    trimmed: &str,
    vars: &[coursecraft_course::VariableDef],
) -> Option<&'static str> {
    if trimmed.is_empty() {
        return Some(tl!("Enter a unique variable name"));
    }
    if trimmed.len() > 128 {
        return Some(tl!("Variable name must be 128 characters or fewer"));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Some(tl!("Use only letters, numbers, '_' or '-'"));
    }
    if coursecraft_course::builtin_variable_kind(trimmed).is_some() {
        return Some(tl!("That name is reserved for a built-in variable"));
    }
    if vars.iter().any(|v| v.name == trimmed) {
        return Some(tl!("Enter a unique variable name"));
    }
    None
}
