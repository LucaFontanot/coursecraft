//! Milestone 50 step 1: Editor quick-fix regression tests.

use coursecraft_course::Course;
use egui::{Color32, Modifiers, Pos2, Rect, pos2};

use crate::test_harness::TestHarness;

fn slide_to_screen(h: &mut TestHarness, x: f32, y: f32) -> Pos2 {
    if h.editor.ui.last_slide_rect.is_none() {
        h.idle_frame();
    }
    let slide_rect = h.editor.ui.last_slide_rect.expect("slide_rect");
    let scale = slide_rect.width() / h.editor.session.course.slide_size.w as f32;
    pos2(slide_rect.min.x + x * scale, slide_rect.min.y + y * scale)
}

fn two_box_harness() -> (TestHarness, String, String, String) {
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/hello-course/course.json"
    ))
    .expect("hello course");
    let course = Course::from_json(&json).expect("valid course");
    let mut h = TestHarness::new(course);
    let scene_id = h.editor.session.course.scenes[0].id.clone();
    let slide_res = h
        .editor
        .run(
            "slide.add",
            serde_json::json!({ "scene": scene_id, "title": "Blank" }),
        )
        .expect("add blank slide");
    let slide_id = slide_res["id"].as_str().expect("slide id").to_owned();
    h.editor.selection.slide = slide_id.clone();
    let res_a = h
        .editor
        .run(
            "object.add",
            serde_json::json!({
                "slide": slide_id,
                "name": "Box A",
                "frame": { "x": 0.0, "y": 100.0, "w": 200.0, "h": 100.0 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#3B82F6" }
            }),
        )
        .expect("add box A");
    let box_a = res_a["id"].as_str().expect("box A id").to_owned();
    let res_b = h
        .editor
        .run(
            "object.add",
            serde_json::json!({
                "slide": slide_id,
                "name": "Box B",
                "frame": { "x": 300.0, "y": 100.0, "w": 100.0, "h": 100.0 },
                "kind": { "type": "shape", "shape": "rectangle", "fill": "#10B981" }
            }),
        )
        .expect("add box B");
    let box_b = res_b["id"].as_str().expect("box B id").to_owned();
    (h, slide_id, box_a, box_b)
}

#[test]
fn m50_s1_resize_snap_keeps_anchor_fixed_and_snaps_moving_edge() {
    let (mut h, slide_id, box_a, _box_b) = two_box_harness();
    h.editor.ui.snap_to_guides = true;
    h.editor.selection.set_many([box_a.as_str()]);
    h.idle_frame();
    h.idle_frame();

    // Right-middle handle of box-a (x=200, y=150) dragged to (298, 150) — within 6px of box-b.left (300).
    let start_screen = slide_to_screen(&mut h, 200.0, 150.0);
    let target_screen = slide_to_screen(&mut h, 298.0, 150.0);
    h.drag_by(
        start_screen,
        target_screen - start_screen,
        6,
        Modifiers::NONE,
    );
    h.idle_frame();

    let slide = h.editor.session.course.slide(&slide_id).expect("slide");
    let (obj, _) = slide.object(&box_a).expect("box-a");
    assert_eq!(obj.frame.x, 0.0, "anchor left edge must not drift");
    assert_eq!(
        obj.frame.w, 300.0,
        "moving right edge must snap to box-b left edge (x=300)"
    );
}

#[test]
fn m50_s1_locked_object_badge_uses_white_icon_on_accent() {
    let (mut h, slide_id, box_a, _box_b) = two_box_harness();
    h.editor.run(
        "object.lock",
        serde_json::json!({ "slide": slide_id, "object": box_a, "locked": true }),
    );
    h.editor.selection.set_many([box_a.as_str()]);
    h.idle_frame();

    let lock_cp = coursecraft_render::Icon::Lock.codepoint().to_string();
    let shapes = h.frame_shapes(vec![]);
    let mut found_white_lock = false;
    for clipped in &shapes {
        if let egui::Shape::Text(text) = &clipped.shape
            && text.galley.text() == lock_cp
            && (text.override_text_color == Some(Color32::WHITE)
                || text
                    .galley
                    .job
                    .sections
                    .iter()
                    .any(|s| s.format.color == Color32::WHITE))
        {
            found_white_lock = true;
            break;
        }
    }
    assert!(
        found_white_lock,
        "locked object badge should draw Icon::Lock in Color32::WHITE"
    );
}

#[test]
fn m50_s1_coach_marks_localized_ribbon_copy_and_safe_with_closed_panels() {
    let (mut h, _, _, _) = two_box_harness();
    h.editor.set_language("pseudo");
    h.editor.ui.show_welcome = false;
    h.editor.set_coach_marks_done(false);
    h.editor.ui.current_coach_mark = Some(1);
    crate::coach::set_chrome_rects(&h.ctx, Rect::NOTHING, Rect::NOTHING, Rect::NOTHING);

    for step in 1..=3 {
        h.editor.ui.current_coach_mark = Some(step);
        let shapes = h.frame_shapes(vec![]);
        let step_counter = format!("⟦{step} of 3⟧");
        assert!(
            h.find_text(&step_counter).is_some(),
            "step {step} counter should be localized: {step_counter}"
        );
        assert!(
            h.find_text("⟦Skip⟧").is_some(),
            "Skip button should be localized on step {step}"
        );
        if step == 2 {
            assert!(
                h.find_text_containing("ribbon").is_some()
                    && h.find_text_containing("add text").is_some(),
                "step 2 coach mark should mention ribbon and add text"
            );
        }
        for clipped in &shapes {
            if let egui::Shape::Text(text) = &clipped.shape
                && !text.galley.text().is_empty()
            {
                let r = text.visual_bounding_rect();
                assert!(
                    text.pos.is_finite()
                        && r.min.x.is_finite()
                        && r.min.y.is_finite()
                        && r.max.x.is_finite()
                        && r.max.y.is_finite(),
                    "non-finite text rect on coach step {step}: {r:?} ({:?})",
                    text.galley.text()
                );
            }
        }
    }
}

#[test]
fn m50_s1_qat_undo_redo_tooltips_name_steps_and_disabled_reason() {
    let (mut h, _, _, _) = two_box_harness();
    // Clear undo stack from setup so Undo starts disabled.
    h.editor.session = coursecraft_engine::Session::new(h.editor.session.course.clone());
    h.editor.ui.ribbon.visible = true;
    h.idle_frame();

    let undo_disabled = h
        .last_widgets
        .iter()
        .find(|w| {
            w.disabled
                && w.label
                    .as_deref()
                    .is_some_and(|l| l.starts_with("Undo") && !l.starts_with("Undo History"))
        })
        .map(|w| w.bounds)
        .expect("disabled Undo widget");
    assert_eq!(
        h.probe_tooltip(undo_disabled.center()).as_deref(),
        Some("Nothing to undo"),
        "hovering disabled Undo should show 'Nothing to undo'"
    );

    let redo_disabled = h
        .last_widgets
        .iter()
        .find(|w| w.disabled && w.label.as_deref().is_some_and(|l| l.starts_with("Redo")))
        .map(|w| w.bounds)
        .expect("disabled Redo widget");
    assert_eq!(
        h.probe_tooltip(redo_disabled.center()).as_deref(),
        Some("Nothing to redo"),
        "hovering disabled Redo should show 'Nothing to redo'"
    );

    crate::toolbar::add_new_slide(&mut h.editor);
    h.idle_frame();
    let expected_undo_step = crate::menu::format_undo_redo_label(
        "Undo",
        h.editor
            .session
            .undo_names()
            .first()
            .expect("undo step name"),
    );
    assert!(
        h.last_widgets.iter().any(|w| {
            !w.disabled
                && w.label
                    .as_deref()
                    .is_some_and(|l| l.starts_with(&expected_undo_step))
        }),
        "enabled Undo tooltip should start with {expected_undo_step:?}"
    );

    assert!(h.editor.session.undo().is_ok());
    h.idle_frame();
    let expected_redo_step = crate::menu::format_undo_redo_label(
        "Redo",
        h.editor
            .session
            .redo_names()
            .first()
            .expect("redo step name"),
    );
    assert!(
        h.last_widgets.iter().any(|w| {
            !w.disabled
                && w.label
                    .as_deref()
                    .is_some_and(|l| l.starts_with(&expected_redo_step))
        }),
        "enabled Redo tooltip should start with {expected_redo_step:?}"
    );
}

#[test]
fn m50_s1_rough_edges_valign_base_slide_custom_size_welcome_and_shortcuts() {
    // 1. Timer inspector uses "Vertical align" (not "Valign")
    let (mut h, slide_id, _, _) = two_box_harness();
    let timer_res = h
        .editor
        .run(
            "object.add",
            serde_json::json!({
                "slide": slide_id,
                "name": "Timer 1",
                "frame": { "x": 50.0, "y": 50.0, "w": 120.0, "h": 40.0 },
                "kind": { "type": "timer", "duration_ms": 60000 }
            }),
        )
        .expect("add timer");
    let timer_id = timer_res["id"].as_str().expect("timer id").to_owned();
    h.editor.selection.set_many([timer_id.as_str()]);
    h.idle_frame();
    assert!(h.find_text("Vertical align").is_some());
    assert!(h.find_text("Valign").is_none());

    // 2. Layer bar uses "Base slide" without colon
    h.editor
        .run("layer.add", serde_json::json!({ "slide": slide_id }));
    h.idle_frame();
    let central = h.central_panel_rect();
    assert!(h.find_text_in("Base slide", central).is_some());
    assert!(h.find_text_in("Base slide:", central).is_none());

    // 3. Preferences "Custom" slide size does not mutate 1280 to 1281
    h.editor.ui.prefs.default_slide = (1280, 720);
    h.editor.open_preferences();
    h.idle_frame();
    let combo_pos = h
        .find_text("16:9 HD (1280 × 720)")
        .expect("default slide preset combo");
    h.click_at(combo_pos);
    h.idle_frame();
    let custom_pos = h.find_text("Custom").expect("Custom option in combo");
    h.click_at(custom_pos);
    let requests = h.frame(vec![]);
    assert_eq!(h.editor.ui.prefs.default_slide, (1280, 720));
    assert!(
        !requests
            .iter()
            .any(|r| matches!(r, crate::EditorRequest::SetPreferences { .. })),
        "clicking Custom should not emit SetPreferences or alter dimensions"
    );
    h.editor.ui.prefs.open = false;

    // 4. Start page Open tooltip does not say "desktop-only"
    h.editor.file_ops_available = false;
    h.editor.ui.show_welcome = true;
    h.idle_frame();
    assert!(
        !h.last_widgets.iter().any(|w| {
            w.label
                .as_deref()
                .is_some_and(|l| l.contains("desktop-only"))
        }),
        "Start page should not show stale 'desktop-only' wording"
    );
    h.editor.ui.show_welcome = false;

    // 5. Shortcuts dialog is localized and includes newly added shortcuts
    h.editor.set_language("pseudo");
    h.editor.ui.show_shortcuts_dialog = true;
    h.idle_frame();
    assert!(h.find_text("⟦Keyboard shortcuts⟧").is_some());

    let groups = crate::shortcuts::build_shortcut_groups();
    let all_shortcuts: Vec<&str> = groups
        .iter()
        .flat_map(|g| g.items.iter().map(|i| i.shortcut.as_ref()))
        .collect();
    for expected in [
        "Ctrl+F1",
        "Ctrl+Alt+C / Ctrl+Alt+V",
        "F2",
        "Space + Drag",
        "Alt + Drag",
        "Ctrl + Drag",
        "C",
    ] {
        assert!(
            all_shortcuts.contains(&expected),
            "missing shortcut {expected:?} in build_shortcut_groups()"
        );
    }
}
