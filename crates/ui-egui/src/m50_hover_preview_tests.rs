//! M50 Step s8 tests: live hover previews for Themes, Theme fonts, Text styles,
//! and Slide layouts with 150 ms settle delay and zero full-course clones.

use crate::test_harness::TestHarness;
use coursecraft_course::{Color, Course, NamedTextStyle, ObjectKind, TextStyle};
use egui::{Color32, Pos2, Rect, Shape, epaint::ClippedShape};

const HELLO_COURSE: &str = include_str!("../../../examples/hello-course/course.json");

fn harness_with_ribbon(course: Course) -> TestHarness {
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    h.editor.ui.ribbon.visible = true;
    h.idle_frame();
    h
}

fn find_widget_center(h: &TestHarness, label: &str) -> Option<Pos2> {
    h.last_widgets
        .iter()
        .find(|w| w.label.as_deref() == Some(label))
        .map(|w| w.bounds.center())
}

fn collect_rect_fills(shapes: &[ClippedShape], within: Rect) -> Vec<Color32> {
    let mut fills = Vec::new();
    for cs in shapes {
        collect_shape_fills(&cs.shape, within, &mut fills);
    }
    fills
}

fn collect_shape_fills(shape: &Shape, within: Rect, out: &mut Vec<Color32>) {
    match shape {
        Shape::Rect(r) if within.intersects(r.rect) && r.fill != Color32::TRANSPARENT => {
            out.push(r.fill);
        }
        Shape::Vec(v) => {
            for s in v {
                collect_shape_fills(s, within, out);
            }
        }
        _ => {}
    }
}

fn collect_canvas_text_colors(shapes: &[ClippedShape], within: Rect) -> Vec<Color32> {
    let mut colors = Vec::new();
    for cs in shapes {
        collect_text_colors(&cs.shape, within, &mut colors);
    }
    colors
}

fn collect_text_colors(shape: &Shape, within: Rect, out: &mut Vec<Color32>) {
    match shape {
        Shape::Text(t) if within.intersects(t.visual_bounding_rect()) => {
            for section in &t.galley.job.sections {
                out.push(section.format.color);
            }
        }
        Shape::Vec(v) => {
            for s in v {
                collect_text_colors(s, within, out);
            }
        }
        _ => {}
    }
}

#[test]
fn m50_s8_hover_theme_changes_canvas_and_leave_restores() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.theme.background = Color("#FFFFFF".to_owned());
    course.scenes[0].slides[0].background = None;
    let mut h = harness_with_ribbon(course);

    let design_tab = find_widget_center(&h, "Design").expect("Design tab");
    h.click_at(design_tab);

    let canvas_rect = h.central_panel_rect();
    let base_shapes = h.frame_shapes(Vec::new());
    let base_fills = collect_rect_fills(&base_shapes, canvas_rect);

    let lagoon_pos = find_widget_center(&h, "Lagoon").expect("Lagoon theme tile");
    // Before 150 ms settle delay, hovering must not preview.
    h.hover_at(lagoon_pos);
    h.advance_time(0.05);
    let unsettled_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(lagoon_pos)]);
    let unsettled_fills = collect_rect_fills(&unsettled_shapes, canvas_rect);
    assert_eq!(unsettled_fills, base_fills);

    // Past 150 ms settle delay, hovering Lagoon (#F4FBFB background) changes the canvas.
    h.advance_time(0.20);
    let settled_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(lagoon_pos)]);
    let settled_fills = collect_rect_fills(&settled_shapes, canvas_rect);
    let lagoon_bg = Color32::from_rgb(0xF4, 0xFB, 0xFB);
    assert!(
        settled_fills.contains(&lagoon_bg),
        "expected Lagoon theme background {lagoon_bg:?} in canvas fills"
    );

    // Moving pointer away restores immediately on the next frame.
    let away = canvas_rect.center();
    let restored_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(away)]);
    let restored_fills = collect_rect_fills(&restored_shapes, canvas_rect);
    assert_eq!(restored_fills, base_fills);
}

#[test]
fn m50_s8_hover_leaves_course_unchanged_and_click_makes_one_undo_step() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.scenes[0].slides[0].background = None;
    let mut h = harness_with_ribbon(course);

    let design_tab = find_widget_center(&h, "Design").expect("Design tab");
    h.click_at(design_tab);

    let rev_before = h.editor.session.revision;
    assert!(h.editor.session.undo_names().is_empty());

    let lagoon_pos = find_widget_center(&h, "Lagoon").expect("Lagoon theme tile");
    h.hover_at(lagoon_pos);
    h.advance_time(0.20);
    h.frame(vec![egui::Event::PointerMoved(lagoon_pos)]);

    assert_eq!(h.editor.session.revision, rev_before);
    assert!(h.editor.session.undo_names().is_empty());

    h.click_at(lagoon_pos);
    assert!(h.editor.session.revision > rev_before);
    assert_eq!(h.editor.session.undo_names().len(), 1);
}

#[test]
fn m50_s8_hover_text_style_affects_only_selected_objects() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let template_text = course.scenes[0].slides[0]
        .objects
        .iter()
        .find(|o| matches!(o.kind, ObjectKind::Text { .. }))
        .expect("hello-course has a text object")
        .clone();
    let mut t1 = template_text.clone();
    t1.id = "hover_t1".to_owned();
    let mut t2 = template_text;
    t2.id = "hover_t2".to_owned();
    t2.frame.y += 120.0;
    course.scenes[0].slides[0].objects = vec![t1, t2];
    course.text_styles.push(NamedTextStyle {
        id: "red_style".to_owned(),
        name: "Bright Red".to_owned(),
        style: TextStyle {
            color: Color("#FF0000".to_owned()),
            size: 28.0,
            bold: true,
            ..TextStyle::default()
        },
        paragraphs: None,
    });

    let mut h = harness_with_ribbon(course);
    h.editor.selection.set_many(["hover_t1".to_owned()]);
    h.idle_frame();

    let canvas_rect = h.central_panel_rect();
    let base_shapes = h.frame_shapes(Vec::new());
    let base_colors = collect_canvas_text_colors(&base_shapes, canvas_rect);
    let red = Color32::from_rgb(0xFF, 0x00, 0x00);
    assert!(!base_colors.contains(&red));

    // Open Ribbon Home -> Text Styles menu and hover "Bright Red".
    let text_styles_btn = find_widget_center(&h, "Text Styles").expect("Text Styles button");
    h.click_at(text_styles_btn);
    h.idle_frame();
    let style_pos = find_widget_center(&h, "Bright Red").expect("Bright Red style item");
    h.hover_at(style_pos);
    h.advance_time(0.20);
    let settled_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(style_pos)]);
    let settled_colors = collect_canvas_text_colors(&settled_shapes, canvas_rect);
    let red_count = settled_colors.iter().filter(|c| **c == red).count();
    assert!(
        red_count >= 1,
        "expected selected text box to preview in red"
    );
    assert!(
        settled_colors.iter().any(|c| *c != red),
        "expected unselected text box to keep its original color"
    );
}

#[test]
fn m50_s8_hover_theme_fonts_and_slide_layout_preview_without_mutating() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.scenes[0].slides[0].background = None;
    course.scenes[0].slides[0].master = None;
    course.fonts.push(coursecraft_course::FontFace {
        family: "Lora".to_owned(),
        style: coursecraft_course::FontStyle::Regular,
        src: "fonts/lora-regular.ttf".to_owned(),
    });
    for obj in &mut course.scenes[0].slides[0].objects {
        if let ObjectKind::Text { style, runs, .. } = &mut obj.kind {
            style.font = "Open Sans".to_owned();
            for run in runs {
                run.font = None;
            }
        }
    }
    let mut master = course.scenes[0].slides[0].clone();
    master.id = "master_1".to_owned();
    master.title = "Dark Master".to_owned();
    master.background = Some(Color("#223344".to_owned()));
    master.objects.clear();
    course.masters.push(master);

    let mut h = harness_with_ribbon(course);
    let rev_before = h.editor.session.revision;
    let font_before = h.editor.session.course.theme.font.clone();
    let canvas_rect = h.central_panel_rect();

    // 1. Hover Theme Fonts item ("Inter / Lora") in Design -> Fonts menu.
    let design_tab = find_widget_center(&h, "Design").expect("Design tab");
    h.click_at(design_tab);
    h.idle_frame();
    let fonts_options = find_widget_center(&h, "Fonts options").expect("Fonts options button");
    h.click_at(fonts_options);
    h.idle_frame();
    let font_pair = find_widget_center(&h, "Inter / Lora").expect("Inter / Lora font pair entry");
    h.hover_at(font_pair);
    h.advance_time(0.20);
    h.frame(vec![egui::Event::PointerMoved(font_pair)]);
    let preview_has_lora = h
        .editor
        .ui
        .canvas_compose_cache
        .items()
        .iter()
        .any(|item| match &item.visual {
            coursecraft_render::Visual::Text { runs, .. } => {
                runs.iter().any(|r| r.font.as_deref() == Some("Lora"))
            }
            _ => false,
        });
    assert!(
        preview_has_lora,
        "hovering Inter / Lora should compose canvas text items with Lora"
    );
    assert_eq!(h.editor.session.course.theme.font, font_before);
    assert_eq!(h.editor.session.revision, rev_before);
    assert!(h.editor.session.undo_names().is_empty());

    // Close menu and hover Slide Layout (Master) in Slide inspector.
    h.click_at(canvas_rect.center());
    h.editor.selection.set_many(Vec::<String>::new());
    h.idle_frame();

    let master_label = h.find_text("Master").expect("Master label");
    let master_row = egui::Rect::from_min_max(
        egui::pos2(master_label.x, master_label.y - 18.0),
        egui::pos2(h.screen_rect.max.x, master_label.y + 18.0),
    );
    let master_combo = h.find_text_in("None", master_row).expect("Master combo");
    h.click_at(master_combo);
    h.idle_frame();
    let dark_master_pos = h
        .find_text("Dark Master")
        .or_else(|| find_widget_center(&h, "Dark Master"))
        .expect("Dark Master option");
    h.hover_at(dark_master_pos);
    h.advance_time(0.20);
    let layout_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(dark_master_pos)]);
    let layout_fills = collect_rect_fills(&layout_shapes, canvas_rect);
    let master_bg = Color32::from_rgb(0x22, 0x33, 0x44);
    assert!(
        layout_fills.contains(&master_bg),
        "expected hovered master background {master_bg:?} in canvas fills"
    );
    assert_eq!(h.editor.session.revision, rev_before);
    assert!(h.editor.session.undo_names().is_empty());
}

#[test]
fn m50_s8_hover_slide_layout_works_in_docked_mode() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.theme.background = Color("#FFFFFF".to_owned());
    course.scenes[0].slides[0].background = None;
    course.scenes[0].slides[0].master = None;
    let mut master = course.scenes[0].slides[0].clone();
    master.id = "master_dock".to_owned();
    master.title = "Docked Master".to_owned();
    master.background = Some(Color("#223344".to_owned()));
    master.objects.clear();
    course.masters.push(master);

    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    h.editor.set_layout_prefs(&crate::dock::LayoutPrefs {
        ribbon: true,
        docked: true,
        workspace: None,
    });
    h.editor.selection.set_many(Vec::<String>::new());
    h.idle_frame();
    // Activate the Slide inspector tab in the docked Inspector group.
    if let Some(slide_tab) = h.find_text("Slide") {
        h.click_at(slide_tab);
    }
    h.idle_frame();

    let canvas_rect = h
        .editor
        .ui
        .dock
        .rect(crate::dock::Panel::Canvas)
        .expect("docked canvas rect");
    let base_shapes = h.frame_shapes(Vec::new());
    let base_fills = collect_rect_fills(&base_shapes, canvas_rect);
    let master_bg = Color32::from_rgb(0x22, 0x33, 0x44);
    assert!(!base_fills.contains(&master_bg));

    let master_label = h
        .find_text("Master")
        .expect("Master label in docked Slide panel");
    let master_row = egui::Rect::from_min_max(
        egui::pos2(master_label.x, master_label.y - 18.0),
        egui::pos2(h.screen_rect.max.x, master_label.y + 18.0),
    );
    let master_combo = h.find_text_in("None", master_row).expect("Master combo");
    h.click_at(master_combo);
    h.idle_frame();
    let docked_master_pos = h
        .find_text("Docked Master")
        .or_else(|| find_widget_center(&h, "Docked Master"))
        .expect("Docked Master option");

    // First hover frame (canvas renders before docked Inspector).
    h.hover_at(docked_master_pos);
    h.advance_time(0.20);
    let layout_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(docked_master_pos)]);
    let layout_fills = collect_rect_fills(&layout_shapes, canvas_rect);
    assert!(
        layout_fills.contains(&master_bg),
        "expected docked Slide Inspector hover preview {master_bg:?} in canvas fills"
    );

    // Moving pointer away clears at end_pass and restores on the repaint frame.
    let away = canvas_rect.center();
    h.frame(vec![egui::Event::PointerMoved(away)]);
    let restored_shapes = h.frame_shapes(vec![egui::Event::PointerMoved(away)]);
    let restored_fills = collect_rect_fills(&restored_shapes, canvas_rect);
    assert!(
        !restored_fills.contains(&master_bg),
        "expected canvas to restore after pointer leaves docked inspector option"
    );
}

#[test]
fn m50_s8_hover_preview_does_zero_full_course_clones() {
    let mut course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    course.scenes[0].slides[0].background = None;
    let mut h = harness_with_ribbon(course);

    let design_tab = find_widget_center(&h, "Design").expect("Design tab");
    h.click_at(design_tab);

    let lagoon_pos = find_widget_center(&h, "Lagoon").expect("Lagoon theme tile");
    h.hover_at(lagoon_pos);
    h.advance_time(0.20);
    // First settled frame composes once.
    h.frame(vec![egui::Event::PointerMoved(lagoon_pos)]);

    crate::guard_counters::reset();
    for _ in 0..10 {
        h.advance_time(0.016);
        h.frame(vec![egui::Event::PointerMoved(lagoon_pos)]);
    }
    assert_eq!(crate::guard_counters::course_copies(), 0);
    assert_eq!(crate::guard_counters::canvas_composes(), 0);
}
