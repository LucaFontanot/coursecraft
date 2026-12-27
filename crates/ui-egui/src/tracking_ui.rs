//! LMS completion tracking controls of the Publish window.

use coursecraft_course::{
    BUILTINS, BuiltinGroup, CmpOp, Condition, Course, QuizSettings, QuizTracking,
    SlidesViewedTracking, TrackingMode, Value, ValueKind, ValueSource,
};
use coursecraft_render::{SIZE_SMALL, SPACE_MD, SPACE_SM, palette};
use egui::{RichText, TextEdit, Ui};

use crate::Editor;

/// Per-window remembered rule settings so toggling a rule off and on again
/// (or switching between slide-viewed modes) keeps the author's last values.
#[derive(Clone, Default)]
struct RememberedTracking {
    course_epoch: u64,
    slides_viewed: Option<SlidesViewedTracking>,
    last_at_least: Option<u32>,
    last_percent: Option<u8>,
    quiz: Option<QuizTracking>,
    variable: Option<Condition>,
}

fn slides_needed_for_percent(total: usize, percent: u8) -> usize {
    if total == 0 {
        return 0;
    }
    let pct = u128::from(percent.clamp(1, 100));
    let needed = (total as u128).saturating_mul(pct).div_ceil(100);
    usize::try_from(needed).unwrap_or(total).clamp(1, total)
}

fn course_has_complete_course_trigger(course: &Course) -> bool {
    course.slides().any(|slide| {
        slide
            .triggers
            .iter()
            .chain(slide.layers.iter().flat_map(|layer| layer.triggers.iter()))
            .chain(course.kept_master_triggers(slide))
            .any(|t| {
                !t.disabled && matches!(t.action, coursecraft_course::Action::CompleteCourse { .. })
            })
    })
}

fn resolve_course_var_kind(var_name: &str, course: &Course) -> ValueKind {
    coursecraft_course::builtin_variable_kind(var_name)
        .or_else(|| course.variable(var_name).map(|v| v.value.kind()))
        .unwrap_or(ValueKind::Number)
}

fn default_value_for_kind(kind: ValueKind) -> Value {
    match kind {
        ValueKind::Bool => Value::Bool(true),
        ValueKind::Number => Value::Number(0.0),
        ValueKind::Text => Value::Text(String::new()),
    }
}

fn default_course_condition(course: &Course) -> Condition {
    if let Some(var) = course.variables.first() {
        let kind = var.value.kind();
        let (op, value) = match kind {
            ValueKind::Bool => (CmpOp::Eq, Value::Bool(true)),
            ValueKind::Number => (CmpOp::Ge, Value::Number(1.0)),
            ValueKind::Text => (CmpOp::Eq, Value::Text(String::new())),
        };
        Condition::Compare {
            variable: var.name.clone(),
            op,
            value: ValueSource::Constant(value),
        }
    } else {
        Condition::Compare {
            variable: "Course.Progress".to_owned(),
            op: CmpOp::Ge,
            value: ValueSource::Constant(Value::Number(100.0)),
        }
    }
}

fn is_course_builtin_group(group: BuiltinGroup) -> bool {
    matches!(
        group,
        BuiltinGroup::Course | BuiltinGroup::Quiz | BuiltinGroup::Learner | BuiltinGroup::Player
    )
}

fn course_variable_choices(ui: &mut Ui, selected: &mut String, course: &Course) {
    for v in &course.variables {
        ui.selectable_value(selected, v.name.clone(), &v.name);
    }
    let p = palette(ui.ctx());
    for group in BuiltinGroup::ALL {
        if !is_course_builtin_group(group) {
            continue;
        }
        let mut members = BUILTINS.iter().filter(|b| b.group() == group).peekable();
        if members.peek().is_none() {
            continue;
        }
        ui.separator();
        ui.label(coursecraft_render::caption(tl!(group.label())).color(p.text_secondary));
        for b in members {
            ui.selectable_value(selected, b.name().to_owned(), b.name())
                .on_hover_text(tl!(b.description()));
        }
    }
}

fn describe_value_source_plain(src: &ValueSource) -> String {
    match src {
        ValueSource::Constant(Value::Bool(true)) => tl!("True").to_owned(),
        ValueSource::Constant(Value::Bool(false)) => tl!("False").to_owned(),
        ValueSource::Constant(Value::Number(n)) => format!("{n}"),
        ValueSource::Constant(Value::Text(s)) => format!("\"{s}\""),
        ValueSource::Variable { variable } => variable.clone(),
        ValueSource::Random { .. } => {
            tl!("a random number (not allowed in a condition)").to_owned()
        }
    }
}

/// Slide-free condition summary for compound or unsupported conditions stored via CLI/JSON.
#[must_use]
pub fn describe_course_condition(cond: &Condition) -> String {
    match cond {
        Condition::Compare {
            variable,
            op,
            value,
        } => crate::i18n::translate_with(
            crate::triggers::compare_template(*op),
            &[
                ("variable", variable),
                ("value", &describe_value_source_plain(value)),
            ],
        ),
        Condition::ObjectState { object, state, is } => {
            let state_name = crate::states::state_label(state);
            let template = if *is {
                "{object} is {state}"
            } else {
                "{object} is not {state}"
            };
            crate::i18n::translate_with(template, &[("object", object), ("state", &state_name)])
        }
        Condition::ObjectVisited { object, is } => {
            let template = if *is {
                "{object} has been visited"
            } else {
                "{object} has not been visited"
            };
            crate::i18n::translate_with(template, &[("object", object)])
        }
        Condition::All(list) => {
            if list.is_empty() {
                tl!("all()").to_owned()
            } else {
                list.iter()
                    .map(describe_course_condition)
                    .collect::<Vec<_>>()
                    .join(tc!("condition join", " and "))
            }
        }
        Condition::Any(list) => {
            if list.is_empty() {
                tl!("any()").to_owned()
            } else {
                list.iter()
                    .map(describe_course_condition)
                    .collect::<Vec<_>>()
                    .join(tc!("condition join", " or "))
            }
        }
        Condition::Not(inner) => crate::i18n::translate_with(
            "not ({condition})",
            &[("condition", &describe_course_condition(inner))],
        ),
    }
}

fn small_label(ui: &mut Ui, text: impl Into<String>, color: egui::Color32) -> egui::Response {
    let lh = coursecraft_render::ui_line_height(ui.ctx(), SIZE_SMALL);
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .size(SIZE_SMALL)
                .color(color)
                .line_height(lh),
        )
        .wrap(),
    )
}

fn show_course_condition_editor(
    cond: &mut Condition,
    ui: &mut Ui,
    course: &Course,
    id_prefix: &str,
) {
    let p = palette(ui.ctx());
    match cond {
        Condition::Compare {
            variable,
            op,
            value,
        } => {
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), coursecraft_render::CONTROL_COMPACT),
                crate::i18n::row_layout(),
                |ui| {
                    crate::widgets::styled_combo(
                        ui,
                        (id_prefix, "var_picker"),
                        crate::widgets::COMBO_MIN_WIDTH,
                    )
                    .selected_text(variable.as_str())
                    .show_ui(ui, |ui| {
                        course_variable_choices(ui, variable, course);
                    });

                    let var_kind = resolve_course_var_kind(variable, course);
                    let ops = crate::triggers::cmp_ops_for(var_kind);
                    if let ValueSource::Constant(const_val) = value
                        && const_val.kind() != var_kind
                    {
                        *const_val = default_value_for_kind(var_kind);
                    }
                    if !ops.contains(op) {
                        *op = CmpOp::Eq;
                    }

                    crate::widgets::styled_combo(ui, (id_prefix, "var_op"), 80.0)
                        .selected_text(crate::triggers::cmp_op_label(*op))
                        .show_ui(ui, |ui| {
                            for &o in ops {
                                ui.selectable_value(op, o, crate::triggers::cmp_op_label(o));
                            }
                        });
                    if *op == CmpOp::IsEmpty {
                        return;
                    }

                    let mut is_var = matches!(value, ValueSource::Variable { .. });
                    let prev_is_var = is_var;
                    crate::widgets::styled_combo(
                        ui,
                        (id_prefix, "var_source"),
                        crate::widgets::COMBO_MIN_WIDTH,
                    )
                    .selected_text(if is_var {
                        tl!("Another variable")
                    } else {
                        tl!("A value")
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut is_var, false, tl!("A value"));
                        ui.selectable_value(&mut is_var, true, tl!("Another variable"));
                    });
                    if is_var != prev_is_var {
                        if is_var {
                            let first_rhs = crate::variables::default_variable(course);
                            *value = ValueSource::Variable {
                                variable: first_rhs,
                            };
                        } else {
                            *value = ValueSource::Constant(default_value_for_kind(var_kind));
                        }
                    }

                    match value {
                        ValueSource::Variable { variable: rhs_var } => {
                            crate::widgets::styled_combo(
                                ui,
                                (id_prefix, "var_rhs"),
                                crate::widgets::COMBO_MIN_WIDTH,
                            )
                            .selected_text(rhs_var.as_str())
                            .show_ui(ui, |ui| {
                                course_variable_choices(ui, rhs_var, course);
                            });
                        }
                        ValueSource::Constant(const_val) => match var_kind {
                            ValueKind::Bool => {
                                let mut b = matches!(const_val, Value::Bool(true));
                                let label = if b { tl!("True") } else { tl!("False") };
                                if crate::widgets::checkbox(ui, &mut b, label).changed() {
                                    *const_val = Value::Bool(b);
                                }
                            }
                            ValueKind::Number => {
                                let n = match const_val {
                                    Value::Number(nv) => *nv,
                                    _ => 0.0,
                                };
                                let (_, committed) = crate::grid_panel::committed_drag(
                                    ui,
                                    ui.make_persistent_id((id_prefix, "var_num")),
                                    n,
                                    |d| d.speed(1.0),
                                );
                                if let Some(val) = committed {
                                    *const_val = Value::Number(val);
                                }
                            }
                            ValueKind::Text => {
                                let mut t = match const_val {
                                    Value::Text(tv) => tv.clone(),
                                    _ => String::new(),
                                };
                                let w = ui.available_width().clamp(80.0, 180.0);
                                let align = crate::i18n::start_align2(egui::Align::Center);
                                if crate::widgets::text_field(
                                    ui,
                                    TextEdit::singleline(&mut t).align(align).desired_width(w),
                                )
                                .changed()
                                {
                                    *const_val = Value::Text(t);
                                }
                            }
                        },
                        ValueSource::Random { .. } => {
                            small_label(
                                ui,
                                tl!("a random number (not allowed in a condition)"),
                                p.warning,
                            );
                        }
                    }
                },
            );
        }
        other => {
            small_label(ui, describe_course_condition(other), p.text_secondary);
            let replace = ui.button(tl!("Replace with single condition")).clicked();
            if replace {
                *other = default_course_condition(course);
            }
        }
    }
}

/// RTL-aware indented block with a subtle hairline along the reading-start edge.
fn indented(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let rtl = crate::i18n::is_rtl();
    let p = palette(ui.ctx());
    let margin = egui::Margin {
        left: if rtl { 0 } else { 16 },
        right: if rtl { 16 } else { 0 },
        top: 0,
        bottom: 0,
    };
    let resp = egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        crate::i18n::column(ui, add_contents);
    });
    let rect = resp.response.rect;
    let line_x = if rtl {
        rect.right() - 4.0
    } else {
        rect.left() + 4.0
    };
    ui.painter().vline(
        line_x,
        egui::Rangef::new(rect.top() + 2.0, rect.bottom() - 2.0),
        egui::Stroke::new(1.0, p.border),
    );
}

/// Draw the LMS completion tracking controls (mode, Slides viewed, Quiz result,
/// Variable condition, and active triggers note).
///
/// Dispatches `course.set_tracking` immediately on any change so each edit is a single undo step.
pub fn show_tracking_controls(
    editor: &mut Editor,
    ui: &mut egui::Ui,
    enabled: bool,
    id_prefix: &str,
) {
    let tracking = editor.session.course.tracking.clone();
    let total = editor.session.course.play_slide_count();
    let total_u32 = u32::try_from(total).unwrap_or(u32::MAX);
    let results_slides: Vec<(String, String)> = editor
        .session
        .course
        .results_slides()
        .map(|s| (s.id.clone(), s.title.clone()))
        .collect();
    let has_graded = editor.session.course.has_graded_questions();
    let default_quiz_slide = default_quiz_slide(&editor.session.course);
    let has_complete_trigger = course_has_complete_course_trigger(&editor.session.course);

    let course_epoch = editor.course_epoch();
    let mem_id = ui.make_persistent_id((id_prefix, "remembered_tracking"));
    let mut mem = ui
        .ctx()
        .data(|d| d.get_temp::<RememberedTracking>(mem_id))
        .filter(|m| m.course_epoch == course_epoch)
        .unwrap_or_else(|| RememberedTracking {
            course_epoch,
            ..RememberedTracking::default()
        });
    // Keep the last enabled settings so toggling off and back on restores them.
    if let Some(sv) = tracking.slides_viewed {
        mem.slides_viewed = Some(sv);
        match sv {
            SlidesViewedTracking::AtLeast { count } => mem.last_at_least = Some(count.max(1)),
            SlidesViewedTracking::Percent { percent } => {
                mem.last_percent = Some(percent.clamp(1, 100));
            }
            SlidesViewedTracking::All => {}
        }
    }
    if let Some(ref qt) = tracking.quiz {
        mem.quiz = Some(qt.clone());
    }
    if let Some(ref qt) = mem.quiz
        && let Some(ref sid) = qt.slide
        && !editor.session.course.slides().any(|s| s.id == *sid)
    {
        mem.quiz = None;
    }
    if let Some(ref vc) = tracking.variable {
        mem.variable = Some(vc.clone());
    }

    let mut next_tracking = tracking.clone();
    let p = palette(ui.ctx());

    let resp = ui
        .add_enabled_ui(enabled, |ui| {
            crate::i18n::column(ui, |ui| {
            // Mode selector first: two radio buttons in plain words.
            // Place them side-by-side when both fit; otherwise stack cleanly so
            // long translations never clip or trigger egui main_wrap overlap.
            let any_lbl = tl!("When any rule is met");
            let all_lbl = tl!("When all rules are met");
            let body_font = egui::TextStyle::Body.resolve(ui.style());
            let radio_chrome = ui.spacing().icon_width + ui.spacing().icon_spacing + 6.0;
            let needed_w = ui.painter().layout_no_wrap(any_lbl.to_owned(), body_font.clone(), p.text).size().x
                + ui.painter().layout_no_wrap(all_lbl.to_owned(), body_font, p.text).size().x
                + radio_chrome * 2.0
                + SPACE_SM
                + ui.spacing().item_spacing.x * 2.0;
            if needed_w <= ui.available_width() {
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), coursecraft_render::CONTROL_COMPACT),
                    crate::i18n::row_layout(),
                    |ui| {
                        if crate::widgets::radio(
                            ui,
                            next_tracking.mode == TrackingMode::Any,
                            any_lbl,
                        )
                        .clicked()
                        {
                            next_tracking.mode = TrackingMode::Any;
                        }
                        ui.add_space(SPACE_SM);
                        if crate::widgets::radio(
                            ui,
                            next_tracking.mode == TrackingMode::All,
                            all_lbl,
                        )
                        .clicked()
                        {
                            next_tracking.mode = TrackingMode::All;
                        }
                    },
                );
            } else {
                crate::i18n::column(ui, |ui| {
                    if crate::widgets::radio(
                        ui,
                        next_tracking.mode == TrackingMode::Any,
                        any_lbl,
                    )
                    .clicked()
                    {
                        next_tracking.mode = TrackingMode::Any;
                    }
                    if crate::widgets::radio(
                        ui,
                        next_tracking.mode == TrackingMode::All,
                        all_lbl,
                    )
                    .clicked()
                    {
                        next_tracking.mode = TrackingMode::All;
                    }
                });
            }

            // At most one short line of help directly below.
            match next_tracking.mode {
                TrackingMode::Any => {
                    small_label(
                        ui,
                        tl!("Report completion to the LMS when any selected option is met."),
                        p.text_secondary,
                    );
                }
                TrackingMode::All if has_complete_trigger => {
                    small_label(
                        ui,
                        tl!("An explicit Complete course trigger still reports immediately and overrides these rules."),
                        p.warning,
                    );
                }
                TrackingMode::All => {
                    small_label(
                        ui,
                        tl!("Report completion to the LMS only when every selected option is met."),
                        p.text_secondary,
                    );
                }
            }

            ui.add_space(SPACE_MD);

            // Slides viewed
            let mut slides_enabled = next_tracking.slides_viewed.is_some();
            if crate::widgets::checkbox(ui, &mut slides_enabled, tl!("Slides viewed")).changed() {
                next_tracking.slides_viewed = if slides_enabled {
                    Some(mem.slides_viewed.unwrap_or(SlidesViewedTracking::All))
                } else {
                    None
                };
            }
            if let Some(sv) = next_tracking.slides_viewed {
                indented(ui, |ui| {
                    let is_all = matches!(sv, SlidesViewedTracking::All);
                    let all_label = craft_i18n::fmt(
                        tl!("All slides ({total})"),
                        &[("total", &total.to_string())],
                    );
                    if crate::widgets::radio(ui, is_all, all_label).clicked() {
                        next_tracking.slides_viewed = Some(SlidesViewedTracking::All);
                    }

                    // Percentage radio (kept before At least N so existing count lookup stays last).
                    let default_percent = mem.last_percent.unwrap_or(100).clamp(1, 100);
                    let percent = match sv {
                        SlidesViewedTracking::Percent { percent } => percent.clamp(1, 100),
                        SlidesViewedTracking::All | SlidesViewedTracking::AtLeast { .. } => {
                            default_percent
                        }
                    };
                    let is_percent = matches!(sv, SlidesViewedTracking::Percent { .. });
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), coursecraft_render::CONTROL_COMPACT),
                        crate::i18n::row_layout(),
                        |ui| {
                            if crate::widgets::radio(ui, is_percent, tl!("At least")).clicked() {
                                next_tracking.slides_viewed =
                                    Some(SlidesViewedTracking::Percent { percent });
                            }
                            let (_, committed) = crate::grid_panel::committed_drag(
                                ui,
                                ui.make_persistent_id((id_prefix, "slides_viewed_percent")),
                                percent,
                                |d| d.range(1..=100).speed(0.5),
                            );
                            if let Some(pct) = committed {
                                let clamped = pct.clamp(1, 100);
                                mem.last_percent = Some(clamped);
                                next_tracking.slides_viewed =
                                    Some(SlidesViewedTracking::Percent { percent: clamped });
                            }
                            ui.label(tl!("% of slides"));
                            if is_percent && total > 0 {
                                let needed = slides_needed_for_percent(total, percent);
                                let msg = craft_i18n::fmt(
                                    tl!("({needed} of {total} slides)"),
                                    &[
                                        ("needed", &needed.to_string()),
                                        ("total", &total.to_string()),
                                    ],
                                );
                                ui.label(
                                    RichText::new(msg).size(SIZE_SMALL).color(p.text_secondary),
                                );
                            }
                        },
                    );

                    // At least N slides radio
                    let default_count = mem.last_at_least.unwrap_or(total_u32.max(1)).max(1);
                    let count = match sv {
                        SlidesViewedTracking::AtLeast { count } => count.max(1),
                        SlidesViewedTracking::All | SlidesViewedTracking::Percent { .. } => {
                            default_count
                        }
                    };
                    let is_at_least = matches!(sv, SlidesViewedTracking::AtLeast { .. });
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), coursecraft_render::CONTROL_COMPACT),
                        crate::i18n::row_layout(),
                        |ui| {
                            if crate::widgets::radio(ui, is_at_least, tl!("At least")).clicked() {
                                next_tracking.slides_viewed =
                                    Some(SlidesViewedTracking::AtLeast { count });
                            }
                            let max_val = total_u32.max(count).max(1);
                            // One drag or one typed number is one undo step.
                            let (_, committed) = crate::grid_panel::committed_drag(
                                ui,
                                ui.make_persistent_id((id_prefix, "slides_viewed_count")),
                                count,
                                |d| d.range(1..=max_val).speed(0.2),
                            );
                            if let Some(count) = committed {
                                let clamped = count.max(1);
                                mem.last_at_least = Some(clamped);
                                next_tracking.slides_viewed =
                                    Some(SlidesViewedTracking::AtLeast { count: clamped });
                            }
                            ui.label(tl!("slides"));
                        },
                    );

                    if let Some(SlidesViewedTracking::AtLeast { count }) =
                        next_tracking.slides_viewed
                        && count > total_u32
                        && total > 0
                    {
                        let msg = craft_i18n::fmt(
                            tl!("Exceeds course slide count ({total}); completes when all slides are viewed."),
                            &[("total", &total.to_string())],
                        );
                        small_label(ui, msg, p.warning);
                    }
                });
            }

            ui.add_space(SPACE_MD);

            // Quiz result
            let mut quiz_enabled = next_tracking.quiz.is_some();
            if crate::widgets::checkbox(ui, &mut quiz_enabled, tl!("Quiz result")).changed() {
                next_tracking.quiz = if quiz_enabled {
                    Some(mem.quiz.clone().unwrap_or_else(|| {
                        QuizTracking { slide: default_quiz_slide.clone() }
                    }))
                } else {
                    None
                };
            }
            if let Some(ref mut qt) = next_tracking.quiz {
                indented(ui, |ui| {
                    let current_slide = qt.slide.clone();
                    let current_play_slide = current_slide
                        .as_deref()
                        .and_then(|id| editor.session.course.slides().find(|s| s.id == id));
                    let slide_in_play_order =
                        current_slide.is_none() || current_play_slide.is_some();
                    let selected_label = match &current_slide {
                        None => tl!("Course quiz (all graded questions)").to_owned(),
                        Some(id) => current_play_slide
                            .map(|slide| {
                                if slide.title.trim().is_empty() {
                                    id.clone()
                                } else {
                                    slide.title.clone()
                                }
                            })
                            .unwrap_or_else(|| {
                                craft_i18n::fmt(tl!("Missing slide ({id})"), &[("id", id)])
                            }),
                    };

                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), coursecraft_render::CONTROL_COMPACT),
                        crate::i18n::row_layout(),
                        |ui| {
                            ui.label(tl!("Results slide"));
                            crate::widgets::styled_combo(
                                ui,
                                (id_prefix, "quiz_slide"),
                                crate::widgets::COMBO_MIN_WIDTH,
                            )
                            .selected_text(selected_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        current_slide.is_none(),
                                        tl!("Course quiz (all graded questions)"),
                                    )
                                    .clicked()
                                {
                                    qt.slide = None;
                                }
                                for (sid, title) in &results_slides {
                                    let label = if title.trim().is_empty() {
                                        sid.as_str()
                                    } else {
                                        title.as_str()
                                    };
                                    if ui
                                        .selectable_label(
                                            current_slide.as_deref() == Some(sid.as_str()),
                                            label,
                                        )
                                        .clicked()
                                    {
                                        qt.slide = Some(sid.clone());
                                    }
                                }
                            });
                        },
                    );

                    if let Some(settings) = passing_settings(&editor.session.course, qt) {
                        let msg = match settings.passing_points {
                            Some(points) => craft_i18n::fmt(
                                tl!("Passing score is {points} points in Course Info, Quiz."),
                                &[("points", &points.to_string())],
                            ),
                            None => craft_i18n::fmt(
                                tl!("Passing score is {percent}% in Course Info, Quiz."),
                                &[("percent", &settings.passing_percent.to_string())],
                            ),
                        };
                        small_label(ui, msg, p.text_secondary);
                    } else {
                        small_label(
                            ui,
                            tl!("No passing score is set in Course Info, Quiz."),
                            p.warning,
                        );
                    }

                    if qt.slide.is_none() && !has_graded && results_slides.is_empty() {
                        small_label(
                            ui,
                            tl!("This course has no graded questions or results slide."),
                            p.warning,
                        );
                    }

                    if !slide_in_play_order {
                        small_label(
                            ui,
                            tl!("Selected results slide no longer exists."),
                            p.warning,
                        );
                    }

                    if next_tracking.mode == TrackingMode::All
                        && (next_tracking.slides_viewed.is_some()
                            || next_tracking.variable.is_some())
                    {
                        small_label(
                            ui,
                            tl!("Quiz score reports right away; pass or fail waits until all rules are met."),
                            p.text_secondary,
                        );
                    }
                });
            }

            ui.add_space(SPACE_MD);

            // Variable condition
            let mut var_enabled = next_tracking.variable.is_some();
            if crate::widgets::checkbox(ui, &mut var_enabled, tl!("Variable condition")).changed()
            {
                next_tracking.variable = if var_enabled {
                    Some(
                        mem.variable
                            .clone()
                            .unwrap_or_else(|| default_course_condition(&editor.session.course)),
                    )
                } else {
                    None
                };
            }
            if let Some(ref mut cond) = next_tracking.variable {
                indented(ui, |ui| {
                    show_course_condition_editor(cond, ui, &editor.session.course, id_prefix);
                });
            }

            // Completion triggers (always active)
            ui.add_space(SPACE_SM);
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 18.0),
                crate::i18n::row_layout(),
                |ui| {
                    ui.label(RichText::new("✓").size(SIZE_SMALL).color(p.text_secondary));
                    small_label(
                        ui,
                        tl!("Completion triggers are always active"),
                        p.text_secondary,
                    )
                    .on_hover_text(tl!(
                        "Complete course and Submit results triggers always report to the LMS."
                    ));
                },
            );
            });
        })
        .response;

    // Persist any updated remembered settings for this window.
    if let Some(sv) = next_tracking.slides_viewed {
        mem.slides_viewed = Some(sv);
        match sv {
            SlidesViewedTracking::AtLeast { count } => mem.last_at_least = Some(count.max(1)),
            SlidesViewedTracking::Percent { percent } => {
                mem.last_percent = Some(percent.clamp(1, 100));
            }
            SlidesViewedTracking::All => {}
        }
    }
    if let Some(ref qt) = next_tracking.quiz {
        mem.quiz = Some(qt.clone());
    }
    if let Some(ref vc) = next_tracking.variable {
        mem.variable = Some(vc.clone());
    }
    ui.ctx().data_mut(|d| d.insert_temp(mem_id, mem));

    if !enabled {
        resp.on_disabled_hover_text(tl!("Wait for publishing to finish"));
    }

    if next_tracking != tracking {
        editor.run(
            "course.set_tracking",
            serde_json::json!({
                "mode": next_tracking.mode,
                "slides_viewed": next_tracking.slides_viewed,
                "quiz": next_tracking.quiz,
                "variable": next_tracking.variable,
            }),
        );
    }
}

/// The results slide to start with when the quiz result is turned on: the one that already
/// reports (see [`Course::reporting_quiz_set`]), so turning it on changes no quiz.
fn default_quiz_slide(course: &Course) -> Option<String> {
    match course.reporting_quiz_set() {
        Some(quiz) => Some(quiz.slide.clone()),
        None => course
            .results_slides()
            .find(|slide| course.quiz_set_of_results_slide(&slide.id).is_none())
            .map(|slide| slide.id.clone()),
    }
}

/// The passing score of the quiz that `tracking` reports.
fn passing_settings(course: &Course, tracking: &QuizTracking) -> Option<QuizSettings> {
    let own = tracking
        .slide
        .as_deref()
        .and_then(|id| course.quiz_set_of_results_slide(id));
    match own {
        Some(quiz) => Some(quiz.settings),
        None => course.quiz,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn course(quizzes: &serde_json::Value) -> Course {
        let results = |id: &str| {
            json!({ "id": id, "title": id, "objects": [],
                "triggers": [{ "when": { "event": "timeline_starts" },
                    "action": { "action": "submit_results" } }] })
        };
        serde_json::from_value(json!({
            "schema_version": 1, "id": "c", "title": "C",
            "quiz": { "passing_percent": 70 }, "quizzes": quizzes,
            "scenes": [{ "id": "sc", "title": "Sc", "slides": [
                { "id": "q1", "title": "Q", "objects": [],
                  "question": { "kind": "multiple_choice", "prompt": "P", "points": 10,
                    "choices": [{ "id": "a", "text": "A", "correct": true },
                                { "id": "b", "text": "B" }] } },
                results("r1"), results("r2")] }]
        }))
        .expect("course")
    }

    fn quiz(id: &str, slide: &str, passing: u8) -> serde_json::Value {
        json!({ "id": id, "title": id, "slide": slide, "questions": ["q1"],
            "settings": { "passing_percent": passing } })
    }

    #[test]
    fn the_first_choice_is_the_quiz_that_reports_already() {
        let one_quiz = course(&json!([]));
        assert_eq!(default_quiz_slide(&one_quiz).as_deref(), Some("r1"));
        // r2 belongs to no quiz, so the course-wide one reports.
        let mixed = course(&json!([quiz("a", "r1", 40)]));
        assert_eq!(default_quiz_slide(&mixed).as_deref(), Some("r2"));
        // Both have a quiz of their own: the last reports.
        let own = course(&json!([quiz("a", "r1", 40), quiz("b", "r2", 60)]));
        assert_eq!(default_quiz_slide(&own).as_deref(), Some("r2"));
    }

    #[test]
    fn the_passing_score_shown_is_that_of_the_reporting_quiz() {
        let mixed = course(&json!([quiz("a", "r1", 40)]));
        let shown = |slide: Option<&str>| {
            let slide = slide.map(str::to_owned);
            passing_settings(&mixed, &QuizTracking { slide }).map(|quiz| quiz.passing_percent)
        };
        assert_eq!(shown(Some("r1")), Some(40));
        assert_eq!(shown(Some("r2")), Some(70));
        assert_eq!(shown(None), Some(70));
    }
}
