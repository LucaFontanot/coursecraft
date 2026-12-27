//! M112 f6 regression tests: extreme axis limits and RTL chart number rendering.

use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Course, Object, ObjectKind,
    Theme, chart_default_series_color,
};
use coursecraft_render::compose::ResolvedChartSeries;
use coursecraft_render::layout::SlideTransform;
use coursecraft_render::media::{MediaFetch, MediaSource};
use coursecraft_render::paint::{Highlight, compute_axis_scale, paint};

struct NoMedia;
impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn make_chart_obj(
    id: &str,
    chart_kind: ChartKind,
    title: &str,
    cats: &[&str],
    vals: Vec<Option<f64>>,
    fmt: (ChartNumberFormat, Option<&str>, Option<&str>),
    frame: (f32, f32, f32, f32),
) -> Object {
    let (number_format, prefix, suffix) = fmt;
    let theme = Theme::default();
    let mut obj: Object = serde_json::from_value(serde_json::json!({
        "id": id,
        "name": id,
        "kind": { "type": "text", "text": "" },
        "frame": { "x": frame.0, "y": frame.1, "w": frame.2, "h": frame.3 }
    }))
    .expect("obj");
    obj.kind = ObjectKind::Chart {
        chart_kind,
        title: Some(title.to_owned()),
        categories: cats.iter().map(|s| (*s).to_owned()).collect(),
        series: vec![ChartSeries {
            name: "سلسلة ١".to_owned(),
            values: vals,
            color: chart_default_series_color(&theme, 0),
            point_colors: Vec::new(),
        }],
        legend: ChartLegendPosition::Bottom,
        category_axis_title: None,
        value_axis_title: None,
        show_values: true,
        patterns: false,
        number_format,
        prefix: prefix.map(str::to_owned),
        suffix: suffix.map(str::to_owned),
        min: None,
        max: None,
        font: None,
        text_size: None,
        text_color: None,
        background: None,
    };
    obj
}

#[test]
fn m112_f6_extreme_finite_max_never_collapses_axis() {
    let rs = ResolvedChartSeries {
        name: "S".to_owned(),
        values: vec![Some(10.0), Some(20.0)],
        color: egui::Color32::BLUE,
        point_colors: Vec::new(),
    };
    let axis = compute_axis_scale(
        ChartKind::Line,
        &[rs],
        2,
        ChartNumberFormat::Auto,
        None,
        Some(f64::MIN),
    );
    assert!(
        axis.min.is_finite() && axis.max.is_finite() && axis.min < axis.max,
        "{axis:?}"
    );
    assert!(axis.normalize(10.0).is_some() && axis.normalize(20.0).is_some());
}

#[test]
fn m112_f6_rtl_numbers_keep_minus_in_front_and_render_preview_png() {
    let mut course = Course::from_json(
        r#"{
          "schema_version": 1,
          "id": "m112-f6-rtl",
          "title": "RTL Charts",
          "language": "ar",
          "slide_size": { "w": 1280, "h": 720 },
          "scenes": [{ "id": "sc1", "title": "S", "slides": [{ "id": "s1", "title": "Slide", "objects": [] }] }]
        }"#,
    )
    .expect("course");
    course.scenes[0].slides[0].objects = vec![
        make_chart_obj(
            "c_col",
            ChartKind::Column,
            "المبيعات",
            &["يناير", "فبراير"],
            vec![Some(-7.0), Some(12.0)],
            (ChartNumberFormat::Auto, Some("$"), None),
            (20.0, 20.0, 600.0, 320.0),
        ),
        make_chart_obj(
            "c_line",
            ChartKind::Line,
            "الأرباح",
            &["س1", "س2"],
            vec![Some(-15.0), Some(5.0)],
            (ChartNumberFormat::Auto, Some("ر.س "), Some(" كجم")),
            (650.0, 20.0, 600.0, 320.0),
        ),
        make_chart_obj(
            "c_bar",
            ChartKind::Bar,
            "النمو",
            &["أ", "ب"],
            vec![Some(-25.0), Some(50.0)],
            (ChartNumberFormat::Percent, None, None),
            (20.0, 370.0, 600.0, 320.0),
        ),
        make_chart_obj(
            "c_pie",
            ChartKind::Pie,
            "الحصص",
            &["شمال", "جنوب"],
            vec![Some(30.0), Some(70.0)],
            (ChartNumberFormat::Integer, None, Some("M")),
            (650.0, 370.0, 600.0, 320.0),
        ),
    ];

    let slide = &course.scenes[0].slides[0];
    let items = coursecraft_render::compose::compose_authoring(&course, slide, None);
    let ctx = egui::Context::default();
    coursecraft_render::font::install_course_fonts(&ctx, &course, &NoMedia);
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

    // Verify every minus glyph appears strictly left of its first digit glyph.
    let mut checked = 0usize;
    for cs in &output.shapes {
        if let egui::Shape::Text(ts) = &cs.shape {
            let text = ts.galley.text();
            if !text.contains('-') || !text.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            for row in &ts.galley.rows {
                let minus_x = row
                    .row
                    .glyphs
                    .iter()
                    .find(|g| g.chr == '-')
                    .map(|g| g.pos.x);
                let digit_x = row
                    .row
                    .glyphs
                    .iter()
                    .find(|g| g.chr.is_ascii_digit())
                    .map(|g| g.pos.x);
                if let (Some(mx), Some(dx)) = (minus_x, digit_x) {
                    assert!(
                        mx < dx,
                        "label {text:?} puts minus ({mx}) right of digit ({dx})"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert!(
        checked >= 3,
        "expected >=3 negative RTL labels, got {checked}"
    );

    // Render slide PNG for visual inspection.
    let opts = coursecraft_render::RenderOptions::default();
    let img =
        coursecraft_render::render_slide_rgba(&course, "s1", &opts, &NoMedia).expect("render png");
    let out_dir = std::path::Path::new(
        "/Users/aditya/.gemini/antigravity-cli/brain/437ce0bd-3032-4c5d-ac5a-76bfde0a1fb8/scratch",
    );
    let _ = std::fs::create_dir_all(out_dir);
    let png_path = out_dir.join("m112_f6_rtl_charts.png");
    let png_bytes = coursecraft_render::encode_png(&img).expect("encode png");
    std::fs::write(&png_path, png_bytes).expect("write png");
}
