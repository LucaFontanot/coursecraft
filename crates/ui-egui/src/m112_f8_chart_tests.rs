//! M112 fix step f8 tests (UI): chart exponent formatting (#10) and
//! verbatim rejected decimal-comma paste cells (#11).

use crate::chart_data::{ChartDataEditor, parse_cell, parse_spreadsheet_paste};
use crate::test_harness::TestHarness;
use coursecraft_course::{ChartKind, Course, ObjectKind, Theme};
use egui::Key;

fn base_course() -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "m112-f8-ui-test",
        "title": "Chart UI F8 Test",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "sl1",
                "title": "Metrics",
                "duration_ms": 5000,
                "objects": []
            }]
        }]
    });
    Course::from_json(&json.to_string()).expect("valid base course")
}

fn harness_with_chart(chart_kind: ChartKind) -> (TestHarness, String) {
    let mut h = TestHarness::new_with_size(base_course(), (1440.0, 900.0));
    h.editor.ui.ribbon.visible = true;
    h.editor.ui.show_welcome = false;
    h.editor.ui.has_loaded_course = true;
    h.editor.selection = crate::Selection::new("sl1");
    crate::toolbar::insert_chart(&mut h.editor, chart_kind);
    let id = h
        .editor
        .selection
        .object
        .clone()
        .expect("inserted chart id");
    (h, id)
}

#[test]
fn m112_f8_10_exponent_form_in_cells_and_properties_round_trips() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    let extreme_vals = [
        1e300_f64,
        1e-300_f64,
        -1.25e20_f64,
        -3.5e-8_f64,
        1e15_f64,
        9.9e-5_f64,
        1e-4_f64,
        0.0_f64,
        -0.0_f64,
        42.5_f64,
        f64::MAX,
        f64::MIN_POSITIVE,
    ];
    let cats: Vec<String> = (0..extreme_vals.len()).map(|i| format!("C{i}")).collect();
    let slide = h.editor.session.course.slide_mut("sl1").expect("slide");
    let obj = slide
        .objects
        .iter_mut()
        .find(|o| o.id == chart_id)
        .expect("chart");
    if let ObjectKind::Chart {
        categories,
        series,
        min,
        max,
        text_size,
        ..
    } = &mut obj.kind
    {
        *categories = cats;
        series[0].values = extreme_vals.iter().copied().map(Some).collect();
        *min = Some(1e-300_f64);
        *max = Some(1e300_f64);
        *text_size = Some(1e-5_f32);
    }

    let kind = h
        .editor
        .session
        .course
        .slide("sl1")
        .expect("slide")
        .object(&chart_id)
        .expect("chart")
        .0
        .kind
        .clone();
    let grid = ChartDataEditor::from_object("sl1".to_owned(), chart_id.clone(), &kind)
        .expect("chart data editor");
    for (i, &orig) in extreme_vals.iter().enumerate() {
        let cell = &grid.series[0].cells[i];
        assert!(
            cell.len() <= 26,
            "cell for {orig:e} expanded to {} chars: {cell:?}",
            cell.len()
        );
        let parsed = parse_cell(cell)
            .expect("cell must parse back")
            .expect("some");
        if orig == 0.0 {
            assert_eq!(cell, "0");
            assert_eq!(parsed, 0.0);
        } else {
            assert_eq!(
                parsed.to_bits(),
                orig.to_bits(),
                "cell text {cell:?} did not round-trip {orig:e} exactly"
            );
        }
    }
    assert_eq!(grid.series[0].cells[0], "1e300");
    assert_eq!(grid.series[0].cells[1], "1e-300");

    // Properties › Chart renders compact exponent text for min, max, and text_size.
    crate::panels::open_at(
        &mut h.editor,
        crate::dock::Panel::Properties,
        Some(crate::panels::Section::ObjectChart),
    );
    h.idle_frame();
    h.scroll_right_panel_to("Min");
    h.idle_frame();
    assert!(
        h.find_text("1e-300").is_some(),
        "expected Min field to show 1e-300"
    );
    assert!(
        h.find_text("1e300").is_some(),
        "expected Max field to show 1e300"
    );
    assert!(
        h.find_text_containing("00000000000000000000").is_none(),
        "found uncompacted 20+ zero run in Properties › Chart axes"
    );
    h.scroll_right_panel_to("Text size");
    h.idle_frame();
    assert!(
        h.find_text("1e-5").is_some(),
        "expected Text size field to show 1e-5"
    );
    assert!(
        h.find_text_containing("00000000000000000000").is_none(),
        "found uncompacted 20+ zero run in Properties › Chart text size"
    );
    assert_eq!(parse_cell("1e-300"), Ok(Some(1e-300_f64)));
    assert_eq!(parse_cell("1e300"), Ok(Some(1e300_f64)));
    assert_eq!("1e-5".parse::<f32>(), Ok(1e-5_f32));
}

fn editor_from_decimal_comma_paste() -> (ChartDataEditor, Theme) {
    let parsed = parse_spreadsheet_paste("Cat\tS1\nA\t12,5\nB\t12.5\nC\t1,234.56\n");
    let (h, chart_id) = harness_with_chart(ChartKind::Column);
    let kind = h
        .editor
        .session
        .course
        .slide("sl1")
        .expect("slide")
        .object(&chart_id)
        .expect("chart")
        .0
        .kind
        .clone();
    let theme = Theme::default();
    let mut editor =
        ChartDataEditor::from_object("sl1".to_owned(), chart_id, &kind).expect("chart data editor");
    assert!(editor.apply_paste(parsed, &theme));
    (editor, theme)
}

#[test]
fn m112_f8_11_decimal_comma_paste_keeps_text_verbatim_and_tracks_row_ops() {
    let parsed = parse_spreadsheet_paste("Cat\tS1\nA\t12,5\nB\t12.5\nC\t1,234.56\n");
    assert_eq!(parsed.categories, vec!["A", "B", "C"]);
    assert_eq!(parsed.columns[0][0], "12.5");
    assert_eq!(
        parsed.columns[0][1], "12.5",
        "rejected dot-decimal cell must keep author's text verbatim"
    );
    assert_eq!(
        parsed.columns[0][2], "1,234.56",
        "rejected mixed-separator cell must keep author's text verbatim"
    );

    let (mut editor, theme) = editor_from_decimal_comma_paste();
    assert_eq!(editor.invalid_cell_count(), 2);
    assert!(!editor.can_apply());
    assert!(editor.to_command_params().is_none());

    // Move category row 1 ("12.5") up to row 0: flag moves with it.
    assert!(editor.move_category_with_theme(1, -1, &theme));
    assert_eq!(editor.categories, vec!["B", "A", "C"]);
    assert_eq!(editor.series[0].cells[0], "12.5");
    assert_eq!(editor.invalid_cell_count(), 2);
    assert!(!editor.can_apply());

    // Add category row: existing flags stay on their cells.
    assert!(editor.add_category(&theme));
    assert_eq!(editor.invalid_cell_count(), 2);

    // Delete category row 0 (contains rejected "12.5"): count drops from 2 to 1.
    assert!(editor.delete_category_with_theme(0, &theme));
    assert_eq!(editor.invalid_cell_count(), 1);
    assert!(!editor.can_apply());
}

#[test]
fn m112_f8_11_decimal_comma_paste_tracks_series_ops() {
    let (mut editor, theme) = editor_from_decimal_comma_paste();
    assert!(editor.add_series(&theme));
    assert_eq!(editor.invalid_cell_count(), 2);

    // Move series 0 right to series 1: flags follow the column.
    assert!(editor.move_series(0, 1));
    assert_eq!(editor.series[1].cells[1], "12.5");
    assert_eq!(editor.series[1].cells[2], "1,234.56");
    assert_eq!(editor.invalid_cell_count(), 2);
    assert!(!editor.can_apply());

    // Delete clean series 0: rejected flags stay on remaining series.
    assert!(editor.delete_series(0));
    assert_eq!(editor.invalid_cell_count(), 2);
    assert!(!editor.can_apply());

    // Add a clean series and delete the series holding the rejected cells.
    assert!(editor.add_series(&theme));
    assert!(editor.delete_series(0));
    assert_eq!(editor.invalid_cell_count(), 0);
    assert!(editor.can_apply());
}

#[test]
fn m112_f8_11_ui_paste_shows_verbatim_text_and_editing_clears_rejection() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    crate::chart_data::open(&mut h.editor, "sl1", &chart_id);
    if let Some(grid) = h.editor.ui.chart_data.as_mut() {
        grid.paste_box_open = true;
        grid.paste_text = "Cat\tS1\nA\t12,5\nB\t12.5\nC\t1,234.56\n".to_owned();
    }
    h.idle_frame();
    let replace_pos = h
        .find_text_last("Replace grid")
        .expect("Replace grid button");
    h.click_at(replace_pos);
    h.idle_frame();

    // Verbatim text is preserved, nothing mutated into "12..5" or "1.234.56".
    let grid = h.editor.ui.chart_data.as_ref().expect("grid open");
    assert_eq!(grid.series[0].cells, vec!["12.5", "12.5", "1,234.56"]);
    assert_eq!(grid.invalid_cell_count(), 2);
    assert!(!grid.can_apply());
    assert!(h.find_text("12..5").is_none());
    assert!(h.find_text("1.234.56").is_none());

    // Editing cell (row 1, ser 0) clears its rejected flag.
    let cell_1_id = egui::Id::unique(("chart_cell", 1usize, 0usize));
    h.ctx.memory_mut(|m| m.request_focus(cell_1_id));
    h.idle_frame();
    h.type_text("0");
    h.idle_frame();
    let grid = h.editor.ui.chart_data.as_ref().expect("grid still open");
    assert_eq!(
        grid.invalid_cell_count(),
        1,
        "editing row 1 must clear its rejected flag"
    );

    // Editing cell (row 2, ser 0) clears its rejected flag and enables Apply.
    let cell_2_id = egui::Id::unique(("chart_cell", 2usize, 0usize));
    h.ctx.memory_mut(|m| m.request_focus(cell_2_id));
    h.idle_frame();
    h.press(Key::Backspace, egui::Modifiers::NONE);
    h.idle_frame();
    let grid = h.editor.ui.chart_data.as_ref().expect("grid still open");
    assert_eq!(
        grid.invalid_cell_count(),
        0,
        "editing row 2 must clear its rejected flag"
    );
    assert!(grid.can_apply());
}
