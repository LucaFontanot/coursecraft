//! Hunt M112 area D probes: charts on screen and in the editor.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::chart_data::{ChartDataEditor, parse_cell, parse_spreadsheet_paste};
use crate::test_harness::TestHarness;
use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Course, ObjectKind, Theme,
    chart_default_series_color,
};

fn base_course() -> Course {
    let json = serde_json::json!({
        "schema_version": 1,
        "id": "hunt0220-d-ui-test",
        "title": "Hunt 0220 D",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "sl1",
                "title": "Slide 1",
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
    let id = h.editor.selection.object.clone().expect("chart selected");
    h.idle_frame();
    (h, id)
}

fn right_texts(h: &mut TestHarness) -> Vec<(String, egui::Rect)> {
    let panel = h.right_panel_rect();
    let shapes = h.frame_shapes(Vec::new());
    let mut out = Vec::new();
    fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::epaint::Shape::Text(t) => {
                let raw = t.galley.text();
                if !raw.trim().is_empty() {
                    out.push((raw.to_owned(), t.visual_bounding_rect()));
                }
            }
            egui::epaint::Shape::Vec(v) => {
                for s in v {
                    walk(s, out);
                }
            }
            _ => {}
        }
    }
    for cs in &shapes {
        if cs.clip_rect.is_positive() {
            walk(&cs.shape, &mut out);
        }
    }
    out.retain(|(_, r)| panel.intersects(*r));
    out
}

// 1. The data grid rounds any value >= ~5e8 with a fractional part when it opens
//    the chart and mangles the same value when pasting decimal-comma numbers.
#[test]
fn hunt0220_d_chart_grid_rounds_large_decimal_values() {
    let theme = Theme::default();
    let kind = ObjectKind::Chart {
        chart_kind: ChartKind::Column,
        title: None,
        categories: vec!["Q1".to_owned()],
        series: vec![ChartSeries {
            name: "Revenue".to_owned(),
            values: vec![Some(1234567890.5)],
            color: Some(chart_default_series_color(&theme, 0)),
            point_colors: Vec::new(),
        }],
        legend: ChartLegendPosition::Bottom,
        category_axis_title: None,
        value_axis_title: None,
        show_values: false,
        slice_labels: None,
        bold: false,
        italic: false,
        patterns: false,
        number_format: ChartNumberFormat::Auto,
        prefix: None,
        suffix: None,
        min: None,
        max: None,
        font: None,
        text_size: None,
        text_color: None,
        background: None,
    };
    let editor = ChartDataEditor::from_object("sl1".to_owned(), "c1".to_owned(), &kind)
        .expect("chart editor");
    assert_eq!(
        editor.series[0].cells[0], "1234567890.5",
        "opening the data grid must show the chart's actual value, got {:?}",
        editor.series[0].cells[0]
    );
    let params = editor.to_command_params().expect("valid grid");
    assert_eq!(
        params["series"][0]["values"][0].as_f64(),
        Some(1234567890.5),
        "Apply without edits changed the stored value"
    );

    // The same rounding is applied when normalizing a decimal-comma paste.
    let parsed = parse_spreadsheet_paste("Q1\t1234567890,5\n");
    assert_eq!(
        parse_cell(&parsed.columns[0][0]),
        Ok(Some(1234567890.5)),
        "pasted 1234567890,5 became {:?}",
        parsed.columns[0][0]
    );
}

// 2. In a decimal-comma paste (triggered by another cell using a comma decimal),
//    a European thousands-grouped integer written with dots (`1.234`) is read
//    as the US decimal 1.234 instead of 1234.
#[test]
fn hunt0220_d_chart_paste_german_thousands_dot_read_as_decimal() {
    let parsed = parse_spreadsheet_paste("Region\tQ1\nNorth\t12,5\nSouth\t1.234\n");
    assert!(parsed.has_header);
    assert_eq!(parsed.categories, vec!["North", "South"]);
    assert_eq!(
        parse_cell(&parsed.columns[0][1]),
        Ok(Some(1234.0)),
        "German paste cell 1.234 (next to 12,5) was read as {:?}",
        parse_cell(&parsed.columns[0][1])
    );
}

// 3. Properties > Chart Min/Max fields show rounded values for large decimals.
#[test]
fn hunt0220_d_chart_properties_min_shows_rounded_value() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    h.editor.run(
        "chart.set_options",
        serde_json::json!({ "slide": "sl1", "object": chart_id, "min": 1234567890.5 }),
    );
    crate::panels::open_at(
        &mut h.editor,
        crate::dock::Panel::Properties,
        Some(crate::panels::Section::ObjectChart),
    );
    h.idle_frame();
    h.scroll_right_panel_to("Min");
    h.idle_frame();
    h.idle_frame();
    let texts = right_texts(&mut h);
    let shown: Vec<String> = texts.iter().map(|(t, _)| t.clone()).collect();
    assert!(
        shown.iter().any(|t| t.contains("1234567890.5")),
        "Min field should show 1234567890.5; right panel texts: {shown:?}"
    );
}

// 4. Properties > Chart Text size shows a rounded value (12.25 becomes 12.2)
//    even though the chart still uses 12.25.
#[test]
fn hunt0220_d_chart_properties_text_size_shows_rounded_value() {
    let (mut h, chart_id) = harness_with_chart(ChartKind::Column);
    h.editor.run(
        "chart.set_options",
        serde_json::json!({ "slide": "sl1", "object": chart_id, "text_size": 12.25 }),
    );
    crate::panels::open_at(
        &mut h.editor,
        crate::dock::Panel::Properties,
        Some(crate::panels::Section::ObjectChart),
    );
    h.idle_frame();
    h.scroll_right_panel_to("Text size");
    h.idle_frame();
    h.idle_frame();
    let texts = right_texts(&mut h);
    let shown: Vec<String> = texts.iter().map(|(t, _)| t.clone()).collect();
    assert!(
        shown.iter().any(|t| t.contains("12.25")),
        "Text size field should show 12.25; right panel texts: {shown:?}"
    );
}

// 5. Remembered tracking rules leak between two different courses that share a
//    course id (every blank course has id "course"): the quiz slide id chosen in
//    course A is restored in course B, pointing at a slide that does not exist.
#[test]
fn hunt0220_d_tracking_remembered_quiz_leaks_across_courses() {
    let course_a = Course::from_json(
        r##"{
          "schema_version": 1, "id": "course", "title": "A",
          "slide_size": { "w": 1280, "h": 720 },
          "tracking": { "quiz": { "slide": "old-results" } },
          "scenes": [{ "id": "scene1", "title": "S", "slides": [
            { "id": "old-results", "title": "Results", "duration_ms": 5000, "objects": [] }
          ] }]
        }"##,
    )
    .expect("course A");
    let mut h = TestHarness::new_with_size(course_a, (1280.0, 1200.0));
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    let pos = h.screen_rect.center();
    h.scroll_over(pos, -250.0);
    h.idle_frame();
    let qr_pos = h.find_text_last("Quiz result").expect("Quiz result");
    h.click_at(qr_pos);
    h.idle_frame();
    assert!(h.editor.session.course.tracking.quiz.is_none());

    // Open a completely different blank course (same id "course").
    let course_b = coursecraft_engine::Session::blank("B").course;
    assert_eq!(course_b.id, "course");
    h.editor.replace_course(course_b);
    h.idle_frame();
    h.editor.open_publish_dialog();
    for _ in 0..3 {
        h.idle_frame();
    }
    let pos = h.screen_rect.center();
    h.scroll_over(pos, -250.0);
    h.idle_frame();
    let qr_pos = h.find_text_last("Quiz result").expect("Quiz result B");
    h.click_at(qr_pos);
    h.idle_frame();
    let quiz = h.editor.session.course.tracking.quiz.clone();
    let expected = Some(coursecraft_course::QuizTracking { slide: None });
    assert_eq!(
        quiz, expected,
        "course B must not remember course A's results slide id"
    );
}
