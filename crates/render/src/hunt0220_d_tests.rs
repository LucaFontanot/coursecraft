//! Hunt M112 area D probes in the renderer.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::layout::SlideTransform;
use crate::media::{MediaFetch, MediaSource};
use crate::paint::{Highlight, paint};
use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Course, Object, ObjectKind,
    Theme,
};

struct NoMedia;
impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn rtl_chart_course() -> Course {
    let mut course = Course::from_json(
        r#"{
          "schema_version": 1,
          "id": "hunt0220-d-render",
          "title": "Hunt RTL",
          "language": "ar",
          "slide_size": { "w": 1280, "h": 720 },
          "scenes": [{ "id": "sc1", "title": "S", "slides": [{ "id": "s1", "title": "Slide", "objects": [] }] }]
        }"#,
    )
    .expect("course");
    let theme = Theme::default();
    let mut obj: Object = serde_json::from_value(serde_json::json!({
        "id": "c1",
        "name": "c1",
        "kind": { "type": "text", "text": "" },
        "frame": { "x": 120.0, "y": 100.0, "w": 640.0, "h": 380.0 }
    }))
    .expect("obj");
    obj.kind = ObjectKind::Chart {
        chart_kind: ChartKind::Column,
        title: None,
        categories: vec!["A".to_owned()],
        series: vec![ChartSeries {
            name: "S".to_owned(),
            values: vec![Some(-7.0)],
            color: Some(coursecraft_course::chart_default_series_color(&theme, 0)),
            point_colors: Vec::new(),
        }],
        legend: ChartLegendPosition::None,
        category_axis_title: None,
        value_axis_title: None,
        show_values: true,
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
    course.scenes[0].slides[0].objects.push(obj);
    course
}

// In a right-to-left course every negative number label is laid out as RTL text,
// so the Unicode bidi algorithm draws the minus sign to the RIGHT of the digits:
// "-7" is painted as "7-" on the chart value label and axis ticks.
#[test]
fn hunt0220_d_render_rtl_negative_label_has_sign_on_wrong_side() {
    let course = rtl_chart_course();
    let slide = &course.scenes[0].slides[0];
    let items = crate::compose::compose_authoring(&course, slide, None);
    let ctx = egui::Context::default();
    crate::font::install_course_fonts(&ctx, &course, &NoMedia);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    let t = SlideTransform::fit(screen, course.slide_size).expect("fit");
    let raw = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut output = ctx.run_ui(raw, |ui| {
        paint(
            ui.painter(),
            &t,
            &items,
            Highlight::default(),
            None,
            Some(&course.theme),
            None,
        );
    });
    output.textures_delta.clear();

    let mut found_negative = false;
    for cs in &output.shapes {
        if let egui::Shape::Text(ts) = &cs.shape {
            let text = ts.galley.text();
            if text != "-7" {
                continue;
            }
            let row = ts
                .galley
                .rows
                .iter()
                .find(|r| r.row.glyphs.iter().any(|g| g.chr == '-'))
                .expect("row with minus");
            let minus_x = row
                .row
                .glyphs
                .iter()
                .find(|g| g.chr == '-')
                .map(|g| g.pos.x)
                .expect("minus glyph");
            let digit_x = row
                .row
                .glyphs
                .iter()
                .find(|g| g.chr == '7')
                .map(|g| g.pos.x)
                .expect("digit glyph");
            found_negative = true;
            assert!(
                minus_x < digit_x,
                "RTL chart label {text:?} paints the minus sign to the right of the digit \
                 (minus x={minus_x}, digit x={digit_x})"
            );
        }
    }
    assert!(found_negative, "expected a -7 value label on the chart");
}
