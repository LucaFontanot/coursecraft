//! M112 s9b: 26-language layout verification and screenshot capture for all new M112 surfaces.
//!
//! Surfaces covered at 1280x800 (Light) and 1024x640 (Dark):
//! 1. Publish window: completion rules (any/all, slides viewed count & percent, quiz, variable
//!    condition, hints/warnings).
//! 2. Preview: LMS panel rule checklist (waiting, held, met) and Why? Next-locked line.
//! 3. Properties › Chart: column chart (prefix, suffix, invalid Min, too-long number) and pie
//!    chart (slice colours).
//! 4. Chart data grid: normal, invalid cells, too-long label, paste box open, 1 and 12 series.
//! 5. Ribbon: Insert › Chart menu and Chart Tools › Design at 1024 and 1280 wide.
//! 6. Slide properties: "When videos are watched" with both notices.

use crate::dock::Panel;
use crate::i18n_layout_tests::{
    PaintedText, check_frame_texts, collect_modal_texts, collect_texts, render_with_texts,
};
use crate::test_harness::{TestHarness, WidgetNode, extract_widget_nodes};
use coursecraft_course::{ChartKind, Course, SlidesViewedTracking};
use coursecraft_engine::Session;
use coursecraft_engine::pretend_lms::{LmsTestStandard, PretendLmsSession};
use coursecraft_logic::{
    BlockReason, Input, NextLockedReason, Player, Trace, TraceEntry, TraceOutcome,
};
use coursecraft_render::ThemeMode;
use egui::{Pos2, Rect, pos2, vec2};

const SIZES_AND_THEMES: &[((f32, f32), ThemeMode)] = &[
    ((1280.0, 800.0), ThemeMode::Light),
    ((1024.0, 640.0), ThemeMode::Dark),
];

fn all_locales() -> Vec<&'static str> {
    let mut locales: Vec<&'static str> = crate::i18n::OFFERED.to_vec();
    assert_eq!(locales.len(), 26, "expected 26 offered languages");
    locales.push("en");
    locales
}

fn is_rtl_locale(locale: &str) -> bool {
    matches!(locale, "ar" | "ur")
}

fn make_completion_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m112-s9-completion",
        "title": "Completion Sample",
        "slide_size": { "w": 1280, "h": 720 },
        "quiz": { "passing_percent": 70 },
        "variables": [
            { "name": "Confirmed", "value": false }
        ],
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "percent", "percent": 75 },
            "quiz": {},
            "variable": {
                "compare": { "variable": "Confirmed", "op": "eq", "value": true }
            }
        },
        "scenes": [
            {
                "id": "sc-1",
                "title": "Main",
                "slides": [
                    {
                        "id": "s-q",
                        "title": "Quiz",
                        "duration_ms": 5000,
                        "question": {
                            "kind": "multiple_choice",
                            "prompt": "Pick one",
                            "points": 10,
                            "choices": [
                                { "id": "a", "text": "Right", "correct": true },
                                { "id": "b", "text": "Wrong", "correct": false }
                            ]
                        },
                        "objects": [
                            {
                                "id": "btn-submit",
                                "name": "Submit",
                                "kind": { "type": "button", "label": "Submit" },
                                "frame": { "x": 100, "y": 100, "w": 140, "h": 48 }
                            },
                            {
                                "id": "btn-confirm",
                                "name": "Confirm",
                                "kind": { "type": "button", "label": "Confirm" },
                                "frame": { "x": 260, "y": 100, "w": 140, "h": 48 }
                            }
                        ],
                        "triggers": [
                            {
                                "when": { "event": "click", "object": "btn-submit" },
                                "action": { "action": "submit_question" }
                            },
                            {
                                "when": { "event": "click", "object": "btn-confirm" },
                                "action": { "action": "set_variable", "variable": "Confirmed", "value": true }
                            },
                            {
                                "when": { "event": "click", "object": "btn-confirm" },
                                "action": { "action": "complete_course", "status": "completed" }
                            }
                        ]
                    },
                    {
                        "id": "s-2",
                        "title": "Middle",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    },
                    {
                        "id": "s-3",
                        "title": "Final",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    }
                ]
            }
        ]
    }"##;
    Course::from_json(json).expect("valid completion course")
}

fn make_chart_course(chart_kind: ChartKind, series_count: usize) -> (Course, String) {
    let mut s = Session::blank("Chart Sample");
    let sid = s.course.scenes[0].slides[0].id.clone();
    let cats = vec!["Q1", "Q2", "Q3", "Q4"];
    let series: Vec<serde_json::Value> = (0..series_count)
        .map(|i| {
            serde_json::json!({
                "name": format!("Series {}", i + 1),
                "color": "#2F6FEB",
                "values": [12.0 + i as f64, 18.5 + i as f64, null, 1234567890.25]
            })
        })
        .collect();
    let kind_str = match chart_kind {
        ChartKind::Column => "column",
        ChartKind::ColumnStacked => "column_stacked",
        ChartKind::Bar => "bar",
        ChartKind::BarStacked => "bar_stacked",
        ChartKind::Line => "line",
        ChartKind::Pie => "pie",
        ChartKind::Doughnut => "doughnut",
    };
    let obj_id = "chart_1".to_owned();
    s.execute(
        "object.add",
        &serde_json::json!({
            "slide": sid,
            "id": obj_id,
            "name": "Sales Chart",
            "kind": {
                "type": "chart",
                "chart_kind": kind_str,
                "title": "Quarterly Sales",
                "categories": cats,
                "series": series,
                "show_values": true,
                "prefix": "₹",
                "suffix": " kg"
            },
            "frame": { "x": 120.0, "y": 100.0, "w": 640.0, "h": 420.0 }
        }),
    )
    .expect("add chart");
    (s.course, obj_id)
}

fn make_video_guard_slide_course() -> (Course, String) {
    let mut s = Session::blank("Video Guard Sample");
    let sid = s.course.scenes[0].slides[0].id.clone();
    s.execute(
        "object.add",
        &serde_json::json!({
            "slide": sid,
            "name": "Web Clip",
            "kind": {
                "type": "web",
                "source": { "type": "url", "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ" }
            },
            "frame": { "x": 60.0, "y": 60.0, "w": 360.0, "h": 200.0 }
        }),
    )
    .expect("add youtube web object");
    s.execute(
        "slide.set_player_overrides",
        &serde_json::json!({
            "slide": sid,
            "next_requires": { "kind": "videos_watched" }
        }),
    )
    .expect("set videos_watched");
    (s.course, sid)
}

fn new_harness(course: Course, size: (f32, f32), mode: ThemeMode, locale: &str) -> TestHarness {
    let mut h = TestHarness::new_with_theme(course, size, mode);
    h.ctx.enable_accesskit();
    coursecraft_render::install_fonts(&h.ctx);
    coursecraft_render::apply_style(&h.ctx, mode);
    let _ = coursecraft_render::install_ui_locale_font(&h.ctx, locale);
    h.editor.set_layout_prefs(&crate::dock::LayoutPrefs {
        ribbon: true,
        docked: true,
        ..crate::dock::LayoutPrefs::default()
    });
    h.editor.ui.ribbon.visible = true;
    h.editor.ui.show_welcome = false;
    h.editor.ui.has_loaded_course = true;
    h.editor.set_language(locale);
    craft_ui::direction::apply(&h.ctx, crate::i18n::direction());
    h.idle_frame();
    h
}

fn check_buttons_in_screen(
    tag: &str,
    screen: Rect,
    widgets: &[WidgetNode],
    failures: &mut Vec<String>,
) {
    for w in widgets {
        if w.role != egui::Role::Button || !w.bounds.is_positive() {
            continue;
        }
        if w.bounds.max.y > screen.max.y + 40.0 || w.bounds.min.y < screen.min.y - 40.0 {
            continue;
        }
        if w.bounds.min.x < screen.min.x - 2.0 || w.bounds.max.x > screen.max.x + 2.0 {
            failures.push(format!(
                "{tag}: button {:?} ({:?}) leaves window x {screen:?}",
                w.label, w.bounds
            ));
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn check_texts_no_clip_overlap(
    tag: &str,
    texts: &[PaintedText],
    widgets: &[WidgetNode],
    screen: Rect,
    ribbon_rect: Rect,
    status_top: f32,
    skip_canvas: Option<Rect>,
    include_vertical_chrome: bool,
    failures: &mut Vec<String>,
) {
    for issue in check_frame_texts(
        texts,
        widgets,
        screen,
        ribbon_rect,
        status_top,
        skip_canvas,
        include_vertical_chrome,
    ) {
        if matches!(
            issue.kind,
            "clip-x" | "clip-y" | "overlap" | "line-touch" | "justified" | "wrap-align"
        ) {
            failures.push(format!("{tag} [{}] {}", issue.kind, issue.detail));
        }
    }
}

fn render_standalone_panel(
    size: (f32, f32),
    mode: ThemeMode,
    locale: &str,
    id: &str,
    draw: impl FnOnce(&mut egui::Ui),
) -> (Vec<PaintedText>, Vec<WidgetNode>) {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    coursecraft_render::install_fonts(&ctx);
    coursecraft_render::apply_style(&ctx, mode);
    let _ = coursecraft_render::install_ui_locale_font(&ctx, locale);
    crate::i18n::set_current(
        crate::i18n::I18N
            .from_code(locale)
            .unwrap_or(crate::i18n::Lang::EN),
    );
    craft_ui::direction::apply(&ctx, crate::i18n::direction());
    let screen = Rect::from_min_size(Pos2::ZERO, vec2(size.0, size.1));
    // Warm up one empty frame so font definitions exist before measuring extra line height.
    let warmup = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |_ui| {},
    );
    warmup.drop_without_applying_deltas();
    let samples = crate::i18n::sample_strings_for_metrics(locale);
    let extra = coursecraft_render::measure_ui_line_height_extra(&ctx, &samples);
    let _ = coursecraft_render::set_ui_line_height_extra(&ctx, extra);
    let warmup2 = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(screen),
            ..Default::default()
        },
        |_ui| {},
    );
    warmup2.drop_without_applying_deltas();
    let raw = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut texts = Vec::new();
    let mut draw = Some(draw);
    let output = ctx.run_ui(raw, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.push_id(id, |ui| {
                if let Some(f) = draw.take() {
                    f(ui);
                }
            });
        });
    });
    let widgets = extract_widget_nodes(output.platform_output.accesskit_update.as_ref());
    collect_texts(&output.shapes, &mut texts);
    output.drop_without_applying_deltas();
    (texts, widgets)
}

#[test]
fn m112_s9_new_texts_are_in_all_26_catalogs() {
    let required = [
        "Column chart",
        "Stacked column chart",
        "Bar chart",
        "Stacked bar chart",
        "Line chart",
        "Pie chart",
        "Doughnut chart",
        "Edit data…",
        "When all rules are met",
        "When videos are watched",
        "Paste from spreadsheet",
        "Completion rules",
        "Quiz result: waiting",
    ];
    let catalog_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../locales");
    let mut problems = Vec::new();

    for &code in crate::i18n::OFFERED {
        let path = catalog_root.join(code).join("coursecraft.tsv");
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()));
        let mut map = std::collections::HashMap::new();
        for line in content.lines() {
            if line.starts_with('#') || line.trim().is_empty() {
                continue;
            }
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 3 && parts[0].is_empty() {
                map.insert(parts[1], parts[2]);
            }
        }
        for key in required {
            match map.get(key) {
                None => problems.push(format!("{code}: missing {key:?}")),
                Some(val) if val.trim().is_empty() => {
                    problems.push(format!("{code}: empty translation for {key:?}"));
                }
                Some(val) if val.trim() == key => {
                    // Indonesian genuinely uses "Edit data…" as standard wording.
                    if !(code == "id" && key == "Edit data…") {
                        problems.push(format!("{code}: untranslated (same as English) {key:?}"));
                    }
                }
                Some(_) => {}
            }
        }
    }
    assert!(
        problems.is_empty(),
        "m112_s9_new_texts_are_in_all_26_catalogs found {} issue(s):\n{}",
        problems.len(),
        problems.join("\n")
    );
}

#[test]
fn m112_s9_new_windows_fit_in_26_languages_publish() {
    let mut failures = Vec::new();
    for locale in all_locales() {
        let rtl = is_rtl_locale(locale);
        for &(size, mode) in SIZES_AND_THEMES {
            let tag = format!("{locale}-{}x{}/publish", size.0 as u32, size.1 as u32);
            // Variant A: ALL mode, percent slides, quiz, variable, CompleteCourse warning
            let mut h = new_harness(make_completion_course(), size, mode, locale);
            h.editor.open_publish_dialog();
            h.idle_frame();
            h.idle_frame();
            let raw = h.next_raw_input(Vec::new());
            let out = h.ctx.run_ui(raw, |ui| {
                let _ = h.editor.show(ui);
            });
            let mut mtexts = Vec::new();
            collect_modal_texts(&out.shapes, h.screen_rect, &mut mtexts);
            let widgets = extract_widget_nodes(out.platform_output.accesskit_update.as_ref());
            out.drop_without_applying_deltas();
            check_buttons_in_screen(&tag, h.screen_rect, &widgets, &mut failures);
            check_texts_no_clip_overlap(
                &tag,
                &mtexts,
                &widgets,
                h.screen_rect,
                Rect::NOTHING,
                f32::INFINITY,
                None,
                false,
                &mut failures,
            );
            // Standalone tracking_ui at Publish body width (560px) to catch rows below fold.
            for (variant, sv, tracking_mode) in [
                (
                    "all-pct",
                    SlidesViewedTracking::Percent { percent: 75 },
                    "all",
                ),
                (
                    "any-count-warn",
                    SlidesViewedTracking::AtLeast { count: 99 },
                    "any",
                ),
            ] {
                let mut course = make_completion_course();
                course.tracking.slides_viewed = Some(sv);
                course.tracking.mode = if tracking_mode == "all" {
                    coursecraft_course::TrackingMode::All
                } else {
                    coursecraft_course::TrackingMode::Any
                };
                let mut ed = crate::Editor::new(course);
                ed.set_language(locale);
                let (ptexts, pwidgets) =
                    render_standalone_panel((520.0, 560.0), mode, locale, variant, |ui| {
                        crate::tracking_ui::show_tracking_controls(&mut ed, ui, true, variant);
                    });
                let vtag = format!("{tag}/{variant}");
                let pscreen = Rect::from_min_size(Pos2::ZERO, vec2(520.0, 560.0));
                check_buttons_in_screen(&vtag, pscreen, &pwidgets, &mut failures);
                check_texts_no_clip_overlap(
                    &vtag,
                    &ptexts,
                    &pwidgets,
                    pscreen,
                    Rect::NOTHING,
                    f32::INFINITY,
                    None,
                    false,
                    &mut failures,
                );
                if rtl && variant == "all-pct" {
                    let any_lbl = crate::i18n::strip_rlm(crate::tl!("When any rule is met"));
                    let all_lbl = crate::i18n::strip_rlm(crate::tl!("When all rules are met"));
                    if let (Some(any_t), Some(all_t)) = (
                        ptexts
                            .iter()
                            .find(|t| crate::i18n::strip_rlm(&t.text) == any_lbl),
                        ptexts
                            .iter()
                            .find(|t| crate::i18n::strip_rlm(&t.text) == all_lbl),
                    ) && any_t.rect.center().x <= all_t.rect.center().x
                        && (any_t.rect.center().y - all_t.rect.center().y).abs() < 10.0
                    {
                        failures.push(format!(
                            "{vtag}: RTL mode radios not mirrored (any={:?}, all={:?})",
                            any_t.rect, all_t.rect
                        ));
                    }
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(
        failures.is_empty(),
        "publish completion rules sweep found {} issue(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn m112_s9_new_windows_fit_in_26_languages_preview() {
    let course = make_completion_course();
    let slide_id = course.scenes[0].slides[0].id.clone();

    // Waiting
    let mut lms_wait = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut p_wait = Player::new(&course).expect("player");
    let fx = p_wait.handle(&Input::Start);
    lms_wait.on_effects(&course, &p_wait, &fx, 0);

    // Held
    let mut lms_held = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut p_held = Player::new(&course).expect("player");
    let fx = p_held.handle(&Input::Start);
    lms_held.on_effects(&course, &p_held, &fx, 0);
    let fx = p_held.handle(&Input::SelectChoice {
        choice: "a".to_owned(),
    });
    lms_held.on_effects(&course, &p_held, &fx, 50);
    let fx = p_held.handle(&Input::Click {
        object: "btn-submit".to_owned(),
    });
    lms_held.on_effects(&course, &p_held, &fx, 100);

    // Met (release held quiz)
    let mut lms_met = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut p_met = Player::new(&course).expect("player");
    let fx = p_met.handle(&Input::Start);
    lms_met.on_effects(&course, &p_met, &fx, 0);
    let fx = p_met.handle(&Input::SelectChoice {
        choice: "a".to_owned(),
    });
    lms_met.on_effects(&course, &p_met, &fx, 50);
    let fx = p_met.handle(&Input::Click {
        object: "btn-submit".to_owned(),
    });
    lms_met.on_effects(&course, &p_met, &fx, 100);
    let fx = p_met.handle(&Input::Click {
        object: "btn-confirm".to_owned(),
    });
    lms_met.on_effects(&course, &p_met, &fx, 150);
    let fx = p_met.handle(&Input::Next);
    lms_met.on_effects(&course, &p_met, &fx, 200);
    let fx = p_met.handle(&Input::Next);
    lms_met.on_effects(&course, &p_met, &fx, 250);

    let mut trace = Trace::new();
    trace.entries.push(TraceEntry {
        input: Input::Next,
        slide_id,
        outcome: TraceOutcome::InputBlocked {
            reason: BlockReason::NextLocked,
            target: None,
        },
    });

    let mut failures = Vec::new();
    for locale in all_locales() {
        let rtl = is_rtl_locale(locale);
        for &(_size, mode) in SIZES_AND_THEMES {
            let panel_size = (280.0_f32, 600.0_f32);
            let pscreen = Rect::from_min_size(Pos2::ZERO, vec2(panel_size.0, panel_size.1));
            for (state_tag, sess) in [
                ("waiting", &lms_wait),
                ("held", &lms_held),
                ("met", &lms_met),
            ] {
                let tag = format!("{locale}/preview-lms:{state_tag}/{mode:?}");
                let snap = sess.snapshot(&course);
                let mut show_raw = false;
                let (texts, widgets) =
                    render_standalone_panel(panel_size, mode, locale, state_tag, |ui| {
                        let _ = crate::preview_lms::show_lms_panel(
                            ui,
                            &course,
                            &snap,
                            sess.peak_suspend_len(),
                            &mut show_raw,
                            None,
                        );
                    });
                check_buttons_in_screen(&tag, pscreen, &widgets, &mut failures);
                check_texts_no_clip_overlap(
                    &tag,
                    &texts,
                    &widgets,
                    pscreen,
                    Rect::NOTHING,
                    f32::INFINITY,
                    None,
                    false,
                    &mut failures,
                );
                if rtl {
                    let lms_hdr = crate::i18n::strip_rlm(crate::tl!("LMS"));
                    if let Some(ht) = texts
                        .iter()
                        .find(|t| crate::i18n::strip_rlm(&t.text) == lms_hdr)
                        && ht.rect.center().x < pscreen.center().x
                    {
                        failures.push(format!(
                            "{tag}: RTL LMS header {:?} not on right side",
                            ht.rect
                        ));
                    }
                }
            }

            // Why? panel with video-guard Next locked message
            let mut entries = Vec::new();
            crate::i18n::set_current(
                crate::i18n::I18N
                    .from_code(locale)
                    .unwrap_or(crate::i18n::Lang::EN),
            );
            crate::preview_why::record_trace_with_reason(
                &course,
                &trace,
                Some(NextLockedReason::VideosWatched),
                &mut entries,
            );
            let wtag = format!("{locale}/preview-why/{mode:?}");
            let mut clear_why = false;
            let mut link = None;
            let (wtexts, wwidgets) =
                render_standalone_panel(panel_size, mode, locale, "why_panel", |ui| {
                    crate::preview_why::show_why_panel(ui, &entries, &mut clear_why, &mut link);
                });
            check_buttons_in_screen(&wtag, pscreen, &wwidgets, &mut failures);
            check_texts_no_clip_overlap(
                &wtag,
                &wtexts,
                &wwidgets,
                pscreen,
                Rect::NOTHING,
                f32::INFINITY,
                None,
                false,
                &mut failures,
            );
            if rtl {
                let clear_lbl = crate::i18n::strip_rlm(crate::tl!("Clear"));
                if let Some(btn) = wwidgets.iter().find(|w| {
                    w.role == egui::Role::Button
                        && w.label
                            .as_deref()
                            .is_some_and(|l| crate::i18n::strip_rlm(l) == clear_lbl)
                }) && btn.bounds.center().x > pscreen.center().x
                {
                    failures.push(format!(
                        "{wtag}: RTL Why Clear button {:?} not on left side",
                        btn.bounds
                    ));
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(
        failures.is_empty(),
        "preview LMS/Why sweep found {} issue(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn m112_s9_new_windows_fit_in_26_languages_chart_props() {
    let mut failures = Vec::new();
    for locale in all_locales() {
        let rtl = is_rtl_locale(locale);
        for &(size, mode) in SIZES_AND_THEMES {
            for (kind, tag_kind) in [(ChartKind::Column, "column"), (ChartKind::Pie, "pie")] {
                let (course, chart_id) = make_chart_course(kind, 2);
                let mut h = new_harness(course, size, mode, locale);
                h.editor.selection.object = Some(chart_id.clone());
                crate::panels::open_at(
                    &mut h.editor,
                    Panel::Properties,
                    Some(crate::panels::Section::ObjectChart),
                );
                h.idle_frame();

                // Inject an invalid Min draft on the column chart to surface the validation error.
                if kind == ChartKind::Column {
                    let slide_id = h.editor.selection.slide.clone();
                    let min_id =
                        egui::Id::unique(("chart_min_field", slide_id.as_str(), chart_id.as_str()));
                    h.ctx.memory_mut(|m| m.request_focus(min_id));
                    let raw_type =
                        h.next_raw_input(vec![egui::Event::Text("not-a-number".to_owned())]);
                    let out = h.ctx.run_ui(raw_type, |ui| {
                        let _ = h.editor.show(ui);
                    });
                    out.drop_without_applying_deltas();
                }

                let (texts, widgets) = render_with_texts(&mut h, locale);
                let prop_rect = h
                    .editor
                    .ui
                    .dock
                    .rects
                    .iter()
                    .find(|(p, _)| *p == Panel::Properties)
                    .map(|(_, r)| *r)
                    .expect("Properties rect");
                let tag = format!(
                    "{locale}-{}x{}/props-chart:{tag_kind}",
                    size.0 as u32, size.1 as u32
                );
                let ptexts: Vec<PaintedText> = texts
                    .into_iter()
                    .filter(|t| prop_rect.intersects(t.rect))
                    .collect();
                check_texts_no_clip_overlap(
                    &tag,
                    &ptexts,
                    &widgets,
                    h.screen_rect,
                    Rect::NOTHING,
                    f32::INFINITY,
                    None,
                    false,
                    &mut failures,
                );
                for t in &ptexts {
                    if t.rect.min.x < prop_rect.min.x - 2.0 || t.rect.max.x > prop_rect.max.x + 2.0
                    {
                        failures.push(format!(
                            "{tag}: text {:?} ({:?}) outside Properties panel {prop_rect:?}",
                            t.text, t.rect
                        ));
                    }
                }
                if rtl {
                    let chart_type_lbl = crate::i18n::strip_rlm(crate::tl!("Chart type"));
                    if let Some(lt) = ptexts
                        .iter()
                        .find(|t| crate::i18n::strip_rlm(&t.text) == chart_type_lbl)
                        && lt.rect.center().x < prop_rect.center().x
                    {
                        failures.push(format!(
                            "{tag}: RTL label {chart_type_lbl:?} ({:?}) not on right half of Properties {prop_rect:?}",
                            lt.rect
                        ));
                    }
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(
        failures.is_empty(),
        "properties chart sweep found {} issue(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn m112_s9_new_windows_fit_in_26_languages_chart_grid() {
    let mut failures = Vec::new();
    for locale in all_locales() {
        let rtl = is_rtl_locale(locale);
        for &(size, mode) in SIZES_AND_THEMES {
            for (variant, series_count, paste_open, bad_cell, long_label) in [
                ("1s-normal", 1, false, false, false),
                ("12s-normal", 12, false, false, false),
                ("2s-paste-bad-long", 2, true, true, true),
            ] {
                let (course, chart_id) = make_chart_course(ChartKind::Column, series_count);
                let mut h = new_harness(course, size, mode, locale);
                let sid = h.editor.selection.slide.clone();
                crate::chart_data::open(&mut h.editor, &sid, &chart_id);
                if let Some(grid) = h.editor.ui.chart_data.as_mut() {
                    grid.paste_box_open = paste_open;
                    if bad_cell {
                        grid.series[0].cells[0] = "not_a_num".to_owned();
                    }
                    if long_label {
                        grid.categories[0] =
                            "L".repeat(coursecraft_course::CHART_MAX_LABEL_BYTES + 20);
                    }
                }
                h.idle_frame();
                let raw = h.next_raw_input(Vec::new());
                let out = h.ctx.run_ui(raw, |ui| {
                    let _ = h.editor.show(ui);
                });
                let mut mtexts = Vec::new();
                collect_modal_texts(&out.shapes, h.screen_rect, &mut mtexts);
                let widgets = extract_widget_nodes(out.platform_output.accesskit_update.as_ref());
                out.drop_without_applying_deltas();
                let tag = format!(
                    "{locale}-{}x{}/chart-grid:{variant}",
                    size.0 as u32, size.1 as u32
                );
                // On 12-series horizontal scroll, series column action buttons live inside the
                // scrollable grid area; still check every other button (toolbar, footer) is on screen.
                if variant == "12s-normal" {
                    let move_prev = crate::i18n::strip_rlm(crate::tl!("Move series earlier"));
                    let move_next = crate::i18n::strip_rlm(crate::tl!("Move series later"));
                    let del_ser = crate::i18n::strip_rlm(crate::tl!("Delete series"));
                    let non_scroll: Vec<WidgetNode> = widgets
                        .iter()
                        .filter(|w| {
                            let lbl = w.label.as_deref().map(crate::i18n::strip_rlm);
                            !matches!(lbl.as_deref(), Some(l) if l == move_prev || l == move_next || l == del_ser)
                        })
                        .cloned()
                        .collect();
                    check_buttons_in_screen(&tag, h.screen_rect, &non_scroll, &mut failures);
                } else {
                    check_buttons_in_screen(&tag, h.screen_rect, &widgets, &mut failures);
                }
                check_texts_no_clip_overlap(
                    &tag,
                    &mtexts,
                    &widgets,
                    h.screen_rect,
                    Rect::NOTHING,
                    f32::INFINITY,
                    None,
                    false,
                    &mut failures,
                );
                if rtl && variant == "1s-normal" {
                    let cat_hdr = crate::i18n::strip_rlm(crate::tl!("Category"));
                    let del_tip = crate::i18n::strip_rlm(crate::tl!("Delete category"));
                    if let (Some(ch), Some(btn)) = (
                        mtexts
                            .iter()
                            .find(|t| crate::i18n::strip_rlm(&t.text) == cat_hdr),
                        widgets.iter().find(|w| {
                            w.role == egui::Role::Button
                                && w.label
                                    .as_deref()
                                    .is_some_and(|l| crate::i18n::strip_rlm(l) == del_tip)
                        }),
                    ) && btn.bounds.center().x <= ch.rect.center().x
                    {
                        failures.push(format!(
                            "{tag}: RTL row buttons ({:?}) not right of Category ({:?})",
                            btn.bounds, ch.rect
                        ));
                    }
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(
        failures.is_empty(),
        "chart data grid sweep found {} issue(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn m112_s9_new_windows_fit_in_26_languages_ribbon() {
    let insert_chart_item = crate::ribbon::spec::TABS
        .iter()
        .find(|t| t.id == "insert")
        .and_then(|t| {
            t.groups
                .iter()
                .flat_map(|g| g.items)
                .find(|i| i.id == "insert.chart")
        })
        .expect("insert.chart item");

    let mut failures = Vec::new();
    for locale in all_locales() {
        for &(size, mode) in SIZES_AND_THEMES {
            let (course, chart_id) = make_chart_course(ChartKind::Column, 2);
            let mut h = new_harness(course, size, mode, locale);
            h.editor.selection.object = Some(chart_id);
            h.editor.ui.ribbon.tab = "chart_design";
            h.idle_frame();
            let (texts, widgets) = render_with_texts(&mut h, locale);
            let ribbon_rect = h.editor.ui.ribbon.rect;
            let status_top = size.1 - crate::status::status_bar_height(&h.ctx);
            let canvas_rect = h
                .editor
                .ui
                .dock
                .rects
                .iter()
                .find(|(p, _)| *p == Panel::Canvas)
                .map(|(_, r)| *r);
            let tag = format!(
                "{locale}-{}x{}/ribbon:chart_design",
                size.0 as u32, size.1 as u32
            );
            check_texts_no_clip_overlap(
                &tag,
                &texts,
                &widgets,
                h.screen_rect,
                ribbon_rect,
                status_top,
                canvas_rect,
                true,
                &mut failures,
            );
            check_buttons_in_screen(&tag, h.screen_rect, &widgets, &mut failures);

            // Insert › Chart popup menu
            let raw = h.next_raw_input(Vec::new());
            let mut reqs = Vec::new();
            let out = h.ctx.run_ui(raw, |ui| {
                egui::Area::new(egui::Id::unique(("m112_s9_insert_chart_menu", locale)))
                    .fixed_pos(pos2(20.0, 20.0))
                    .show(ui.ctx(), |ui| {
                        ui.set_max_width(420.0);
                        egui::Frame::menu(&ui.ctx().global_style()).show(ui, |ui| {
                            crate::ribbon::menu(
                                &mut h.editor,
                                ui,
                                insert_chart_item,
                                None,
                                &mut reqs,
                            );
                        });
                    });
            });
            let mut mtexts = Vec::new();
            collect_texts(&out.shapes, &mut mtexts);
            let mwidgets = extract_widget_nodes(out.platform_output.accesskit_update.as_ref());
            out.drop_without_applying_deltas();
            let mtag = format!(
                "{locale}-{}x{}/menu:insert.chart",
                size.0 as u32, size.1 as u32
            );
            check_buttons_in_screen(&mtag, h.screen_rect, &mwidgets, &mut failures);
            check_texts_no_clip_overlap(
                &mtag,
                &mtexts,
                &mwidgets,
                h.screen_rect,
                Rect::NOTHING,
                f32::INFINITY,
                None,
                false,
                &mut failures,
            );
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(
        failures.is_empty(),
        "ribbon chart sweep found {} issue(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
fn m112_s9_new_windows_fit_in_26_languages_slide_props() {
    let mut failures = Vec::new();
    for locale in all_locales() {
        for &(size, mode) in SIZES_AND_THEMES {
            let (course, sid) = make_video_guard_slide_course();
            let mut h = new_harness(course, size, mode, locale);
            h.editor.selection.slide = sid;
            h.editor.selection.object = None;
            h.editor.ui.properties_tab = crate::properties::PropertiesTab::Slide;
            h.idle_frame();
            let (texts, widgets) = render_with_texts(&mut h, locale);
            let prop_rect = h
                .editor
                .ui
                .dock
                .rects
                .iter()
                .find(|(p, _)| *p == Panel::Properties)
                .map(|(_, r)| *r)
                .expect("Properties rect");
            let ptexts: Vec<PaintedText> = texts
                .into_iter()
                .filter(|t| prop_rect.intersects(t.rect))
                .collect();
            let tag = format!(
                "{locale}-{}x{}/slide-props:videos_watched",
                size.0 as u32, size.1 as u32
            );
            check_texts_no_clip_overlap(
                &tag,
                &ptexts,
                &widgets,
                h.screen_rect,
                Rect::NOTHING,
                f32::INFINITY,
                None,
                false,
                &mut failures,
            );
            for t in &ptexts {
                if t.rect.min.x < prop_rect.min.x - 2.0 || t.rect.max.x > prop_rect.max.x + 2.0 {
                    failures.push(format!(
                        "{tag}: text {:?} ({:?}) outside Properties panel {prop_rect:?}",
                        t.text, t.rect
                    ));
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(
        failures.is_empty(),
        "slide properties video guard sweep found {} issue(s):\n{}",
        failures.len(),
        failures
            .iter()
            .take(40)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

#[test]
#[ignore = "writes review PNGs for surfaces 1, 3 and 4 in de, hi, ta, ar and ja to target/m112-s9-pictures"]
fn m112_s9_write_review_pictures() {
    use coursecraft_render::offscreen::{encode_png, render_ui};

    let out_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/m112-s9-pictures");
    std::fs::create_dir_all(&out_dir).expect("create target/m112-s9-pictures");

    let save = |name: &str,
                size: (u32, u32),
                mode: ThemeMode,
                locale: &str,
                editor: &mut crate::Editor| {
        editor.set_language(locale);
        let img = render_ui(
            size.0,
            size.1,
            1.0,
            |ctx| {
                coursecraft_render::install_fonts(ctx);
                coursecraft_render::apply_style(ctx, mode);
                let _ = coursecraft_render::install_ui_locale_font(ctx, locale);
                craft_ui::direction::apply(ctx, crate::i18n::direction());
            },
            |ctx| {
                let mut root = egui::Ui::new(
                    ctx.clone(),
                    egui::Id::unique(("m112_s9_pic", name)),
                    egui::UiBuilder::new()
                        .max_rect(Rect::from_min_size(
                            Pos2::ZERO,
                            vec2(size.0 as f32, size.1 as f32),
                        ))
                        .layer_id(egui::LayerId::background()),
                );
                let _ = editor.show(&mut root);
            },
        )
        .unwrap_or_else(|e| panic!("render {name}: {e}"));
        std::fs::write(
            out_dir.join(format!("{name}.png")),
            encode_png(&img).expect("encode png"),
        )
        .expect("write png");
    };

    for locale in ["de", "hi", "ta", "ar", "ja"] {
        // Surface 1: Publish window (completion rules)
        let mut ed = crate::Editor::new(make_completion_course());
        ed.set_layout_prefs(&crate::dock::LayoutPrefs {
            ribbon: true,
            docked: true,
            ..crate::dock::LayoutPrefs::default()
        });
        ed.ui.show_welcome = false;
        ed.ui.has_loaded_course = true;
        ed.open_publish_dialog();
        save(
            &format!("s1-publish-{locale}"),
            (1280, 800),
            ThemeMode::Light,
            locale,
            &mut ed,
        );

        // Surface 3: Properties › Chart (column)
        let (course, chart_id) = make_chart_course(ChartKind::Column, 2);
        let mut ed = crate::Editor::new(course);
        ed.set_layout_prefs(&crate::dock::LayoutPrefs {
            ribbon: true,
            docked: true,
            ..crate::dock::LayoutPrefs::default()
        });
        ed.ui.show_welcome = false;
        ed.ui.has_loaded_course = true;
        ed.selection.object = Some(chart_id);
        crate::panels::open_at(
            &mut ed,
            Panel::Properties,
            Some(crate::panels::Section::ObjectChart),
        );
        save(
            &format!("s3-props-column-{locale}"),
            (1280, 800),
            ThemeMode::Light,
            locale,
            &mut ed,
        );

        // Surface 4: Chart data grid (with paste box, invalid cell, too-long label)
        let (course, chart_id) = make_chart_course(ChartKind::Column, 2);
        let mut ed = crate::Editor::new(course);
        ed.set_layout_prefs(&crate::dock::LayoutPrefs {
            ribbon: true,
            docked: true,
            ..crate::dock::LayoutPrefs::default()
        });
        ed.ui.show_welcome = false;
        ed.ui.has_loaded_course = true;
        let sid = ed.selection.slide.clone();
        crate::chart_data::open(&mut ed, &sid, &chart_id);
        if let Some(grid) = ed.ui.chart_data.as_mut() {
            grid.paste_box_open = true;
            grid.series[0].cells[0] = "not_a_num".to_owned();
            grid.categories[0] = "L".repeat(coursecraft_course::CHART_MAX_LABEL_BYTES + 20);
        }
        save(
            &format!("s4-grid-{locale}"),
            (1024, 640),
            ThemeMode::Dark,
            locale,
            &mut ed,
        );
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

#[test]
fn m112_f5_g2_chart_data_grid_keeps_four_rows_with_paste_open() {
    for locale in ["en", "ar", "hi"] {
        let (course, chart_id) = make_chart_course(ChartKind::Column, 2);
        let mut h = new_harness(course, (1024.0, 640.0), ThemeMode::Dark, locale);
        let sid = h.editor.selection.slide.clone();
        crate::chart_data::open(&mut h.editor, &sid, &chart_id);
        if let Some(grid) = h.editor.ui.chart_data.as_mut() {
            grid.paste_box_open = true;
            // Ensure at least 6 data rows exist so we can measure 4 visible rows.
            let theme = h.editor.session.course.theme.clone();
            while grid.categories.len() < 6 {
                grid.add_category(&theme);
            }
        }
        h.idle_frame();
        let raw = h.next_raw_input(Vec::new());
        let out = h.ctx.run_ui(raw, |ui| {
            let _ = h.editor.show(ui);
        });
        let widgets = extract_widget_nodes(out.platform_output.accesskit_update.as_ref());
        out.drop_without_applying_deltas();
        let move_up_label = crate::i18n::strip_rlm(crate::tl!("Move category up"));
        // Locate the visible dialog footer ("Apply") to find the bottom of the grid viewport.
        let apply_label = crate::i18n::strip_rlm(crate::tl!("Apply"));
        let apply_top = widgets
            .iter()
            .find(|w| w.label.as_deref().map(crate::i18n::strip_rlm) == Some(apply_label.clone()))
            .map_or(640.0, |w| w.bounds.top());
        let row_rects: Vec<_> = widgets
            .iter()
            .filter(|w| {
                w.label.as_deref().map(crate::i18n::strip_rlm) == Some(move_up_label.clone())
            })
            .map(|w| (w.bounds.top(), w.bounds.bottom()))
            .collect();
        let visible_rows = row_rects
            .iter()
            .filter(|&&(t, b)| b <= apply_top && t >= 0.0 && b > t)
            .count();
        assert!(
            visible_rows >= 4,
            "{locale}: expected at least 4 visible rows above footer (apply_top={apply_top}) at 1024x640 with paste box open, got {visible_rows}"
        );
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
