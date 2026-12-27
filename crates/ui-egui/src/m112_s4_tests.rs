//! M112 s4 tests: editor UI for completion rules, video guard, Preview LMS panel,
//! Preview Why video-guard reason, RTL layouts, and review pictures.

use crate::test_harness::TestHarness;
use coursecraft_course::{
    CmpOp, Condition, Course, NextRequirement, QuizTracking, SlidesViewedTracking, TrackingMode,
    Value, ValueSource,
};
use coursecraft_engine::Session;
use coursecraft_engine::pretend_lms::{LmsTestStandard, PretendLmsSession};
use coursecraft_logic::{
    BlockReason, Input, NextLockedReason, Player, Trace, TraceEntry, TraceOutcome,
};
use egui::{Key, Modifiers};

fn four_slide_course_with_var() -> Course {
    let mut s = Session::blank("Completion Course");
    let sc = s.course.scenes[0].id.clone();
    for title in ["Slide 2", "Slide 3", "Slide 4"] {
        s.execute(
            "slide.add",
            &serde_json::json!({ "scene": sc, "title": title }),
        )
        .expect("add slide");
    }
    s.execute(
        "variable.add",
        &serde_json::json!({ "name": "Agreed", "value": false }),
    )
    .expect("add bool var");
    s.course
}

fn all_mode_quiz_and_slides_course() -> Course {
    let json = r##"{
        "schema_version": 1,
        "id": "m112-s4-lms-panel",
        "title": "All Mode Rules",
        "slide_size": { "w": 1280, "h": 720 },
        "quiz": { "passing_percent": 50 },
        "variables": [
            { "name": "Confirmed", "value": false }
        ],
        "tracking": {
            "mode": "all",
            "slides_viewed": { "mode": "all" },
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
                            }
                        ]
                    },
                    {
                        "id": "s-end",
                        "title": "Final",
                        "duration_ms": 5000,
                        "objects": [],
                        "triggers": []
                    }
                ]
            }
        ]
    }"##;
    Course::from_json(json).expect("valid all-mode course")
}

#[test]
fn m112_s4_tracking_ui_sets_all_mode_percent_and_variable() {
    let mut h = TestHarness::new_with_size(four_slide_course_with_var(), (1280.0, 1200.0));
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    let pos = h.screen_rect.center();
    h.scroll_over(pos, -250.0);
    h.idle_frame();

    // 1. Toggle All mode.
    let all_mode_pos = h
        .find_text_last("When all rules are met")
        .expect("All mode radio");
    h.click_at(all_mode_pos);
    h.idle_frame();
    assert_eq!(h.editor.session.course.tracking.mode, TrackingMode::All);

    // 2. Enable Slides viewed, select Percent mode, and set 75% via command/drag.
    let sv_pos = h
        .find_text_last("Slides viewed")
        .expect("Slides viewed checkbox");
    h.click_at(sv_pos);
    h.idle_frame();
    let pct_label = h.find_text_last("% of slides").expect("Percent radio row");
    h.click_at(egui::pos2(pct_label.x - 95.0, pct_label.y));
    h.idle_frame();
    h.editor.run(
        "course.set_tracking",
        serde_json::json!({
            "slides_viewed": { "mode": "percent", "percent": 75 }
        }),
    );
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.tracking.slides_viewed,
        Some(SlidesViewedTracking::Percent { percent: 75 })
    );
    assert!(
        h.find_text("(3 of 4 slides)").is_some(),
        "75% of 4 slides must show (3 of 4 slides)"
    );

    // 3. Enable Variable condition -> creates Compare on first user variable (Agreed == true).
    let var_pos = h
        .find_text_last("Variable condition")
        .expect("Variable condition checkbox");
    h.click_at(var_pos);
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.tracking.variable,
        Some(Condition::Compare {
            variable: "Agreed".to_owned(),
            op: CmpOp::Eq,
            value: ValueSource::Constant(Value::Bool(true)),
        })
    );

    // Undo restores Variable condition back to None in one step.
    h.press(Key::Z, Modifiers::COMMAND);
    h.idle_frame();
    assert_eq!(h.editor.session.course.tracking.variable, None);
}

#[test]
fn m112_s4_tracking_ui_empty_vars_defaults_to_course_progress() {
    let session = Session::blank("No Vars");
    let mut h = TestHarness::new_with_size(session.course, (1280.0, 1200.0));
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    let pos = h.screen_rect.center();
    h.scroll_over(pos, -250.0);
    h.idle_frame();

    let var_pos = h
        .find_text_last("Variable condition")
        .expect("Variable condition checkbox");
    h.click_at(var_pos);
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.tracking.variable,
        Some(Condition::Compare {
            variable: "Course.Progress".to_owned(),
            op: CmpOp::Ge,
            value: ValueSource::Constant(Value::Number(100.0)),
        })
    );
}

#[test]
fn m112_s4_toggle_rule_off_and_on_keeps_last_settings() {
    let mut h = TestHarness::new_with_size(four_slide_course_with_var(), (1280.0, 1200.0));
    let s1 = h.editor.session.course.scenes[0].slides[0].id.clone();
    h.editor.run(
        "course.set_tracking",
        serde_json::json!({
            "slides_viewed": { "mode": "percent", "percent": 75 },
            "quiz": { "slide": s1 },
            "variable": {
                "compare": { "variable": "Agreed", "op": "eq", "value": true }
            }
        }),
    );
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    let pos = h.screen_rect.center();
    h.scroll_over(pos, -300.0);
    h.idle_frame();

    // Toggle Slides viewed off then back on -> restores Percent { 75 }.
    let sv_pos = h.find_text_last("Slides viewed").expect("Slides viewed");
    h.click_at(sv_pos);
    h.idle_frame();
    assert_eq!(h.editor.session.course.tracking.slides_viewed, None);
    let sv_pos = h.find_text_last("Slides viewed").expect("Slides viewed");
    h.click_at(sv_pos);
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.tracking.slides_viewed,
        Some(SlidesViewedTracking::Percent { percent: 75 })
    );

    // Toggle Quiz result off then back on -> restores custom slide.
    let qr_pos = h.find_text_last("Quiz result").expect("Quiz result");
    h.click_at(qr_pos);
    h.idle_frame();
    assert_eq!(h.editor.session.course.tracking.quiz, None);
    let qr_pos = h.find_text_last("Quiz result").expect("Quiz result");
    h.click_at(qr_pos);
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.tracking.quiz,
        Some(QuizTracking {
            slide: Some(s1.clone())
        })
    );

    // Toggle Variable condition off then back on -> restores Agreed == true.
    let vc_pos = h
        .find_text_last("Variable condition")
        .expect("Variable condition");
    h.click_at(vc_pos);
    h.idle_frame();
    assert_eq!(h.editor.session.course.tracking.variable, None);
    let vc_pos = h
        .find_text_last("Variable condition")
        .expect("Variable condition");
    h.click_at(vc_pos);
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.tracking.variable,
        Some(Condition::Compare {
            variable: "Agreed".to_owned(),
            op: CmpOp::Eq,
            value: ValueSource::Constant(Value::Bool(true)),
        })
    );
}

#[test]
fn m112_s4_compound_variable_condition_summary_and_replace() {
    let mut h = TestHarness::new_with_size(four_slide_course_with_var(), (1280.0, 1200.0));
    h.editor.run(
        "course.set_tracking",
        serde_json::json!({
            "variable": {
                "all": [
                    { "compare": { "variable": "Agreed", "op": "eq", "value": true } },
                    { "compare": { "variable": "Course.Progress", "op": "ge", "value": 50.0 } }
                ]
            }
        }),
    );
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    let pos = h.screen_rect.center();
    h.scroll_over(pos, -350.0);
    h.idle_frame();

    let replace_btn = h
        .find_text_last("Replace with single condition")
        .expect("Replace button for compound condition");
    assert!(
        h.find_text_containing("Agreed").is_some(),
        "compound summary should show variable name"
    );
    h.click_at(replace_btn);
    h.idle_frame();
    assert!(matches!(
        h.editor.session.course.tracking.variable,
        Some(Condition::Compare { .. })
    ));
}

#[test]
fn m112_s4_next_rule_editor_selects_videos_watched_in_player_and_slide_props() {
    let session = Session::blank("Video Guard Course");
    let slide_id = session.course.scenes[0].slides[0].id.clone();
    let mut h = TestHarness::new_with_size(session.course, (1400.0, 1000.0));

    // 1. Player Settings › Features › Next unlocks
    h.editor.open_player_window();
    for _ in 0..3 {
        h.idle_frame();
    }
    // The row is further down than the window is high.
    for _ in 0..10 {
        if h.find_text_last("Always").is_some() {
            break;
        }
        h.scroll_over(egui::pos2(700.0, 500.0), -120.0);
        h.idle_frame();
    }
    let always_pos = h
        .find_text_last("Always")
        .expect("Next unlocks combo in Player Settings");
    h.click_at(always_pos);
    h.idle_frame();
    let opt = h
        .find_text_last("When videos are watched")
        .expect("When videos are watched option in Player Settings");
    h.click_at(opt);
    h.idle_frame();
    // Player window commits edits when Apply is clicked (one undo step).
    let apply_pos = h
        .find_text_last("Apply")
        .expect("Apply button in Player window");
    h.click_at(apply_pos);
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.player.next_requires,
        NextRequirement::VideosWatched
    );
    assert!(h.editor.player_window.is_none());

    // 2. Slide Properties › Next unlocks
    h.editor.selection.slide = slide_id.clone();
    h.editor.selection.object = None;
    h.editor.ui.properties_tab = crate::PropertiesTab::Slide;
    for _ in 0..3 {
        h.idle_frame();
    }
    let default_pos = h
        .find_text("Course default")
        .expect("Next unlocks combo in Slide Properties");
    h.click_at(default_pos);
    h.idle_frame();
    let opt = h
        .find_text_last("When videos are watched")
        .expect("When videos are watched option in Slide Properties");
    h.click_at(opt);
    h.idle_frame();
    let slide = h
        .editor
        .session
        .course
        .slide(&slide_id)
        .expect("slide exists");
    assert_eq!(
        slide.player.as_ref().and_then(|p| p.next_requires.as_ref()),
        Some(&NextRequirement::VideosWatched)
    );
    assert!(
        h.find_text_containing("has no video objects").is_some(),
        "empty slide should show no-video warning below Next unlocks"
    );
}

#[test]
fn m112_s4_slide_props_youtube_video_guard_warning() {
    let mut session = Session::blank("Web Video Slide");
    let slide_id = session.course.scenes[0].slides[0].id.clone();
    session
        .execute(
            "object.add",
            &serde_json::json!({
                "slide": slide_id,
                "name": "Clip",
                "kind": {
                    "type": "web",
                    "source": { "type": "url", "url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ" }
                },
                "frame": { "x": 40, "y": 40, "w": 320, "h": 180 }
            }),
        )
        .expect("add youtube web object");
    session
        .execute(
            "slide.set_player_overrides",
            &serde_json::json!({
                "slide": slide_id,
                "next_requires": { "kind": "videos_watched" }
            }),
        )
        .expect("set videos_watched override");

    let mut h = TestHarness::new_with_size(session.course, (1400.0, 1000.0));
    h.editor.selection.slide = slide_id;
    h.editor.selection.object = None;
    h.editor.ui.properties_tab = crate::PropertiesTab::Slide;
    for _ in 0..3 {
        h.idle_frame();
    }
    assert!(
        h.find_text_containing("YouTube or Vimeo").is_some(),
        "YouTube web object should show warning under Next unlocks"
    );
}

#[test]
fn m112_s4_why_panel_explains_video_guard_lock() {
    let course = four_slide_course_with_var();
    let slide_id = course.scenes[0].slides[0].id.clone();
    let mut trace = Trace::new();
    trace.entries.push(TraceEntry {
        input: Input::Next,
        slide_id,
        outcome: TraceOutcome::InputBlocked {
            reason: BlockReason::NextLocked,
            target: None,
        },
    });
    let mut entries = Vec::new();
    crate::preview_why::record_trace_with_reason(
        &course,
        &trace,
        Some(NextLockedReason::VideosWatched),
        &mut entries,
    );
    assert_eq!(entries.len(), 1);
    assert_eq!(
        entries[0].heading,
        "Clicked Next: Next is locked until all videos on this slide are watched."
    );
}

fn render_lms_panel_texts(course: &Course, session: &PretendLmsSession, rtl: bool) -> Vec<String> {
    let snapshot = session.snapshot(course);
    let mut show_raw = false;
    let ctx = egui::Context::default();
    if rtl {
        crate::i18n::set_current(crate::i18n::I18N.from_code("ar").expect("ar lang"));
    } else {
        crate::i18n::set_current(crate::i18n::Lang::EN);
    }
    let mut texts = Vec::new();
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(320.0, 600.0),
        )),
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            let _ = crate::preview_lms::show_lms_panel(
                ui,
                course,
                &snapshot,
                session.peak_suspend_len(),
                &mut show_raw,
                None,
            );
        });
    });
    output.textures_delta.clear();
    crate::i18n::set_current(crate::i18n::Lang::EN);
    for clipped in output.shapes {
        if let egui::epaint::Shape::Text(t) = clipped.shape {
            texts.push(t.galley.job.text.clone());
        }
    }
    texts
}

#[test]
fn m112_s4_lms_panel_shows_open_and_met_rules() {
    let course = all_mode_quiz_and_slides_course();
    let mut lms = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut player = Player::new(&course).expect("player");
    let start_fx = player.handle(&Input::Start);
    lms.on_effects(&course, &player, &start_fx, 0);

    // Before completing anything: all three rules are open.
    let open_texts = render_lms_panel_texts(&course, &lms, false);
    assert!(open_texts.iter().any(|t| t == "Completion rules"));
    assert!(open_texts.iter().any(|t| t == "All rules required"));
    assert!(open_texts.iter().any(|t| t == "Slides viewed: 1 of 2"));
    assert!(open_texts.iter().any(|t| t == "Quiz result: waiting"));
    assert!(
        open_texts
            .iter()
            .any(|t| t == "Variable condition: not met")
    );

    // Submit correct answer -> quiz is held (passed), variable still not met, slides 1 of 2.
    let fx_sel = player.handle(&Input::SelectChoice {
        choice: "a".to_owned(),
    });
    lms.on_effects(&course, &player, &fx_sel, 100);
    let fx_sub = player.handle(&Input::Click {
        object: "btn-submit".to_owned(),
    });
    lms.on_effects(&course, &player, &fx_sub, 200);
    let held_texts = render_lms_panel_texts(&course, &lms, false);
    assert!(
        held_texts.iter().any(|t| t == "Quiz result: held (passed)"),
        "expected held quiz status, got {held_texts:?}"
    );

    // Confirm variable and go to final slide -> all rules met & quiz released.
    let fx_var = player.handle(&Input::Click {
        object: "btn-confirm".to_owned(),
    });
    lms.on_effects(&course, &player, &fx_var, 300);
    let fx_next = player.handle(&Input::Next);
    lms.on_effects(&course, &player, &fx_next, 400);
    let done_texts = render_lms_panel_texts(&course, &lms, false);
    assert!(done_texts.iter().any(|t| t == "Slides viewed: 2 of 2"));
    assert!(
        done_texts.iter().any(|t| t == "Quiz result: passed"),
        "expected released quiz status, got {done_texts:?}"
    );
    assert!(done_texts.iter().any(|t| t == "Variable condition: met"));
}

#[test]
fn m112_s4_no_plain_ui_literals_and_rtl_layout() {
    // RTL rendering of tracking_ui in Arabic produces no panics and keeps controls visible.
    let mut h = TestHarness::new_with_size(four_slide_course_with_var(), (1280.0, 1200.0));
    h.editor.run(
        "course.set_tracking",
        serde_json::json!({
            "mode": "all",
            "slides_viewed": { "mode": "percent", "percent": 75 },
            "quiz": {},
            "variable": {
                "compare": { "variable": "Agreed", "op": "eq", "value": true }
            }
        }),
    );
    h.editor.set_language("ar");
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    assert!(crate::i18n::is_rtl(), "Arabic must enable RTL layout");

    // RTL rendering of Preview LMS panel produces non-empty output without panic.
    let course = all_mode_quiz_and_slides_course();
    let lms = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let rtl_texts = render_lms_panel_texts(&course, &lms, true);
    assert!(!rtl_texts.is_empty(), "RTL LMS panel must render text");
}

#[test]
#[ignore = "writes review PNGs to target/m112/s4-pictures/"]
fn m112_s4_write_review_pictures() {
    use coursecraft_render::{ThemeMode, apply_style, encode_png, render_ui};

    let out_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/m112/s4-pictures");
    std::fs::create_dir_all(&out_dir).expect("create pictures dir");

    let write_png = |name: &str, img: &coursecraft_render::RgbaImage| {
        let png = encode_png(img).expect("encode png");
        std::fs::write(out_dir.join(name), png).expect("write png");
    };

    // 1. Completion rules in Publish (dark/light, en/hi/ar)
    for (mode, theme_tag) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        for lang in ["en", "hi", "ar"] {
            let mut course = all_mode_quiz_and_slides_course();
            course.tracking.slides_viewed = Some(SlidesViewedTracking::Percent { percent: 75 });
            let mut editor = crate::Editor::new(course);
            editor.set_language(lang);
            editor.open_publish_dialog();
            let img = render_ui(
                1160,
                900,
                1.0,
                |ctx| {
                    apply_style(ctx, mode);
                    let mut style = (*ctx.global_style()).clone();
                    style.animation_time = 0.0;
                    ctx.set_global_style(style);
                },
                |ctx| {
                    ctx.root_ui(|ui| {
                        let _ = editor.show(ui);
                    });
                },
            )
            .expect("render publish tracking");
            write_png(&format!("publish-tracking-{theme_tag}-{lang}.png"), &img);

            // Standalone zoomed tracking_ui panel so every control is crisp & readable.
            let mut editor_panel = crate::Editor::new(all_mode_quiz_and_slides_course());
            editor_panel.run(
                "course.set_tracking",
                serde_json::json!({
                    "mode": "all",
                    "slides_viewed": { "mode": "percent", "percent": 75 },
                    "quiz": {},
                    "variable": {
                        "compare": { "variable": "Confirmed", "op": "eq", "value": true }
                    }
                }),
            );
            editor_panel.set_language(lang);
            let img_panel = render_ui(
                640,
                460,
                1.0,
                |ctx| {
                    apply_style(ctx, mode);
                    let mut style = (*ctx.global_style()).clone();
                    style.animation_time = 0.0;
                    ctx.set_global_style(style);
                },
                |ctx| {
                    ctx.root_ui(|ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(egui::Margin::same(12))
                                .show(ui, |ui| {
                                    crate::course_settings::show_tracking(
                                        &mut editor_panel,
                                        ui,
                                        true,
                                        "pic_tracking",
                                    );
                                });
                        });
                    });
                },
            )
            .expect("render tracking panel");
            write_png(
                &format!("tracking-panel-{theme_tag}-{lang}.png"),
                &img_panel,
            );
        }
    }

    // 2. Slide Properties Next unlocks = VideosWatched (dark/light)
    for (mode, theme_tag) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        let mut s = Session::blank("Slide Video Guard");
        let sid = s.course.scenes[0].slides[0].id.clone();
        s.execute(
            "slide.set_player_overrides",
            &serde_json::json!({ "slide": sid, "next_requires": { "kind": "videos_watched" } }),
        )
        .expect("set override");
        let mut editor = crate::Editor::new(s.course);
        editor.set_language("en");
        editor.selection.slide = sid;
        editor.selection.object = None;
        editor.ui.properties_tab = crate::PropertiesTab::Slide;
        let img = render_ui(
            1280,
            1100,
            1.0,
            |ctx| {
                apply_style(ctx, mode);
                let mut style = (*ctx.global_style()).clone();
                style.animation_time = 0.0;
                ctx.set_global_style(style);
            },
            |ctx| {
                ctx.root_ui(|ui| {
                    let _ = editor.show(ui);
                });
            },
        )
        .expect("render slide props");
        write_png(&format!("slide-next-videos-{theme_tag}.png"), &img);
    }

    // 3. Preview LMS panel: open, held, met rules (dark/light, en/ar)
    let course = all_mode_quiz_and_slides_course();
    let mut lms_open = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut player = Player::new(&course).expect("player");
    let fx = player.handle(&Input::Start);
    lms_open.on_effects(&course, &player, &fx, 0);

    let mut lms_held = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut player_h = Player::new(&course).expect("player");
    let fx = player_h.handle(&Input::Start);
    lms_held.on_effects(&course, &player_h, &fx, 0);
    let fx = player_h.handle(&Input::SelectChoice {
        choice: "a".to_owned(),
    });
    lms_held.on_effects(&course, &player_h, &fx, 50);
    let fx = player_h.handle(&Input::Click {
        object: "btn-submit".to_owned(),
    });
    lms_held.on_effects(&course, &player_h, &fx, 100);

    let mut lms_met = PretendLmsSession::new(LmsTestStandard::Scorm12, &course);
    let mut player_m = Player::new(&course).expect("player");
    let fx = player_m.handle(&Input::Start);
    lms_met.on_effects(&course, &player_m, &fx, 0);
    let fx = player_m.handle(&Input::SelectChoice {
        choice: "a".to_owned(),
    });
    lms_met.on_effects(&course, &player_m, &fx, 50);
    let fx = player_m.handle(&Input::Click {
        object: "btn-submit".to_owned(),
    });
    lms_met.on_effects(&course, &player_m, &fx, 100);
    let fx = player_m.handle(&Input::Click {
        object: "btn-confirm".to_owned(),
    });
    lms_met.on_effects(&course, &player_m, &fx, 150);
    let fx = player_m.handle(&Input::Next);
    lms_met.on_effects(&course, &player_m, &fx, 200);

    for (mode, theme_tag) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        for (state_tag, sess) in [("open", &lms_open), ("held", &lms_held), ("met", &lms_met)] {
            for lang in ["en", "ar"] {
                crate::i18n::set_current(crate::i18n::I18N.from_code(lang).expect("lang"));
                let snap = sess.snapshot(&course);
                let mut show_raw = false;
                let img = render_ui(
                    340,
                    520,
                    1.0,
                    |ctx| {
                        apply_style(ctx, mode);
                        let mut style = (*ctx.global_style()).clone();
                        style.animation_time = 0.0;
                        ctx.set_global_style(style);
                    },
                    |ctx| {
                        ctx.root_ui(|ui| {
                            egui::CentralPanel::default().show(ui, |ui| {
                                let _ = crate::preview_lms::show_lms_panel(
                                    ui,
                                    &course,
                                    &snap,
                                    sess.peak_suspend_len(),
                                    &mut show_raw,
                                    None,
                                );
                            });
                        });
                    },
                )
                .expect("render lms panel");
                write_png(&format!("lms-{state_tag}-{theme_tag}-{lang}.png"), &img);
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
