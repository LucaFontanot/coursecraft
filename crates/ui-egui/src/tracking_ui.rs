//! LMS completion tracking controls of the Publish window.

use coursecraft_course::{
    Course, QuizSettings, QuizTracking, SlidesViewedTracking, TrackingRule, TrackingSettings,
};
use coursecraft_render::{SIZE_SMALL, SPACE_SM, palette};
use egui::RichText;

use crate::Editor;

/// Whether one met option is enough or all of them are needed. Offered once two
/// options are on; with one there is nothing to combine.
fn show_rule(ui: &mut egui::Ui, tracking: &mut TrackingSettings) {
    if tracking.enabled_options() < 2 {
        return;
    }
    ui.add_space(SPACE_SM);
    ui.label(tl!("Complete the course when"));
    let any = tracking.rule == TrackingRule::Any;
    if crate::widgets::radio(ui, any, tl!("Any selected option is met")).clicked() {
        tracking.rule = TrackingRule::Any;
    }
    if crate::widgets::radio(ui, !any, tl!("All selected options are met")).clicked() {
        tracking.rule = TrackingRule::All;
    }
}

/// The "A variable is true" option and its variable picker.
fn show_variable(
    ui: &mut egui::Ui,
    tracking: &mut TrackingSettings,
    variables: &[String],
    id_prefix: &str,
) {
    let mut enabled = tracking.variable.is_some();
    let can_enable = enabled || !variables.is_empty();
    let resp = ui
        .add_enabled_ui(can_enable, |ui| {
            crate::widgets::checkbox(ui, &mut enabled, tl!("A variable is true"))
        })
        .inner
        .on_disabled_hover_text(tl!("This course has no true/false variable."));
    if resp.changed() {
        tracking.variable = if enabled {
            // The author's own variable before a built-in one.
            variables
                .iter()
                .find(|name| coursecraft_course::builtin_variable_kind(name).is_none())
                .or_else(|| variables.first())
                .cloned()
        } else {
            None
        };
    }
    let Some(current) = tracking.variable.clone() else {
        return;
    };
    ui.indent((id_prefix, "variable"), |ui| {
        ui.horizontal(|ui| {
            ui.label(tl!("Variable"));
            crate::widgets::styled_combo(
                ui,
                (id_prefix, "tracking_variable"),
                crate::widgets::COMBO_MIN_WIDTH,
            )
            .selected_text(current.as_str())
            .show_ui(ui, |ui| {
                for name in variables {
                    if ui
                        .selectable_label(*name == current, name.as_str())
                        .clicked()
                    {
                        tracking.variable = Some(name.clone());
                    }
                }
            });
        });
    });
}

/// Draw the LMS completion tracking controls (Slides viewed, Quiz result, a variable, how they
/// combine, and the active triggers note).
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
    let results_slides: Vec<(String, String)> = editor
        .session
        .course
        .results_slides()
        .map(|s| (s.id.clone(), s.title.clone()))
        .collect();
    let has_graded = editor.session.course.has_graded_questions();
    let default_quiz_slide = default_quiz_slide(&editor.session.course);

    let bool_variables = crate::course_settings::bool_variable_names(&editor.session.course);

    let mut next_tracking = tracking.clone();
    let p = palette(ui.ctx());

    let resp = ui
        .add_enabled_ui(enabled, |ui| {
            ui.label(
                RichText::new(if tracking.rule == TrackingRule::All {
                    tl!("Report completion to the LMS when all selected options are met.")
                } else {
                    tl!("Report completion to the LMS when any selected option is met.")
                })
                .size(SIZE_SMALL)
                .color(p.text_secondary),
            );

            // Slides viewed
            let mut slides_enabled = next_tracking.slides_viewed.is_some();
            if crate::widgets::checkbox(ui, &mut slides_enabled, tl!("Slides viewed"))
                .changed()
            {
                next_tracking.slides_viewed = if slides_enabled {
                    Some(SlidesViewedTracking::All)
                } else {
                    None
                };
            }
            if let Some(sv) = next_tracking.slides_viewed {
                ui.indent((id_prefix, "slides_viewed"), |ui| {
                    let is_all = matches!(sv, SlidesViewedTracking::All);
                    let all_label = craft_i18n::fmt(
                        tl!("All slides ({total})"),
                        &[("total", &total.to_string())],
                    );
                    if crate::widgets::radio(ui, is_all, all_label).clicked() {
                        next_tracking.slides_viewed = Some(SlidesViewedTracking::All);
                    }

                    let total_u32 = u32::try_from(total).unwrap_or(u32::MAX);
                    let default_count = total_u32.max(1);
                    let count = match sv {
                        SlidesViewedTracking::AtLeast { count } => count.max(1),
                        SlidesViewedTracking::All => default_count,
                    };
                    let is_at_least = matches!(sv, SlidesViewedTracking::AtLeast { .. });
                    ui.horizontal(|ui| {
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
                            next_tracking.slides_viewed = Some(SlidesViewedTracking::AtLeast {
                                count: count.max(1),
                            });
                        }
                        ui.label(tl!("slides"));
                    });

                    if let Some(SlidesViewedTracking::AtLeast { count }) =
                        next_tracking.slides_viewed
                        && count > total_u32
                        && total > 0
                    {
                        let msg = craft_i18n::fmt(
                            tl!("Exceeds course slide count ({total}); completes when all slides are viewed."),
                            &[("total", &total.to_string())],
                        );
                        ui.label(RichText::new(msg).size(SIZE_SMALL).color(p.warning));
                    }
                });
            }

            // Quiz result
            let mut quiz_enabled = next_tracking.quiz.is_some();
            if crate::widgets::checkbox(ui, &mut quiz_enabled, tl!("Quiz result")).changed() {
                next_tracking.quiz = if quiz_enabled {
                    Some(QuizTracking {
                        slide: default_quiz_slide.clone(),
                    })
                } else {
                    None
                };
            }
            if let Some(ref mut qt) = next_tracking.quiz {
                ui.indent((id_prefix, "quiz"), |ui| {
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

                    ui.horizontal(|ui| {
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
                    });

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
                        ui.label(RichText::new(msg).size(SIZE_SMALL).color(p.text_secondary));
                    } else {
                        ui.label(
                            RichText::new(tl!("No passing score is set in Course Info, Quiz."))
                                .size(SIZE_SMALL)
                                .color(p.warning),
                        );
                    }

                    if qt.slide.is_none() && !has_graded && results_slides.is_empty() {
                        ui.label(
                            RichText::new(tl!(
                                "This course has no graded questions or results slide."
                            ))
                            .size(SIZE_SMALL)
                            .color(p.warning),
                        );
                    }

                    if !slide_in_play_order {
                        ui.label(
                            RichText::new(tl!("Selected results slide no longer exists."))
                                .size(SIZE_SMALL)
                                .color(p.warning),
                        );
                    }
                });
            }

            show_variable(ui, &mut next_tracking, &bool_variables, id_prefix);
            show_rule(ui, &mut next_tracking);

            // Completion triggers (always active)
            ui.add_space(SPACE_SM);
            ui.horizontal(|ui| {
                ui.label(RichText::new("✓").size(SIZE_SMALL).color(p.text_secondary));
                ui.label(
                    RichText::new(tl!("Completion triggers are always active"))
                        .size(SIZE_SMALL)
                        .color(p.text_secondary),
                )
                .on_hover_text(tl!(
                    "Complete course and Submit results triggers always report to the LMS."
                ));
            });
        })
        .response;

    if !enabled {
        resp.on_disabled_hover_text(tl!("Wait for publishing to finish"));
    }

    if next_tracking != tracking {
        let mut params = serde_json::json!({
            "slides_viewed": next_tracking.slides_viewed,
            "quiz": next_tracking.quiz,
        });
        if next_tracking.variable != tracking.variable {
            params["variable"] = serde_json::json!(next_tracking.variable);
        }
        if next_tracking.rule != tracking.rule {
            params["rule"] = serde_json::json!(next_tracking.rule);
        }
        editor.run("course.set_tracking", params);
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
