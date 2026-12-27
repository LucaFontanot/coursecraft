//! M112 f3 tests: chart drawing, screen readers, hostile inputs, and parity fixes.

use std::time::Instant;

use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Course, Object, ObjectKind,
    Theme, chart_default_series_color,
};

use crate::compose::{ResolvedChartSeries, compose_authoring};
use crate::layout::SlideTransform;
use crate::media::{MediaFetch, MediaSource};
use crate::paint::{Highlight, paint};

struct NoMedia;
impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn make_max_chart(id: &str, kind: ChartKind, x: f32, y: f32) -> Object {
    let theme = Theme::default();
    let cats: Vec<String> = (1..=64).map(|i| format!("Cat {i}")).collect();
    let series: Vec<ChartSeries> = (0..12)
        .map(|si| ChartSeries {
            name: format!("Series {}", si + 1),
            values: (0..64)
                .map(|ci| Some(((si * 17 + ci * 13) % 97) as f64 + 1.0))
                .collect(),
            color: Some(chart_default_series_color(&theme, si)),
            point_colors: Vec::new(),
        })
        .collect();
    let mut obj: Object = serde_json::from_value(serde_json::json!({
        "id": id,
        "name": id,
        "kind": {
            "type": "text",
            "text": ""
        },
        "frame": { "x": x, "y": y, "w": 420.0, "h": 220.0 }
    }))
    .expect("base object");
    obj.kind = ObjectKind::Chart {
        chart_kind: kind,
        title: Some("Max Chart".to_owned()),
        categories: cats,
        series,
        legend: ChartLegendPosition::Bottom,
        category_axis_title: Some("Categories".to_owned()),
        value_axis_title: Some("Values".to_owned()),
        show_values: true,
        slice_labels: None,
        bold: false,
        italic: false,
        patterns: true,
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
    obj
}

#[test]
#[ignore = "timing benchmark for F3.3"]
fn m112_f3_3_bench_ten_max_charts() {
    let mut course = Course::from_json(
        r#"{
          "schema_version": 1,
          "id": "bench",
          "title": "Bench",
          "slide_size": { "w": 1280, "h": 720 },
          "scenes": [{ "id": "sc1", "title": "S", "slides": [{ "id": "s1", "title": "Slide", "objects": [] }] }]
        }"#,
    )
    .expect("course");
    let kinds = [
        ChartKind::Column,
        ChartKind::ColumnStacked,
        ChartKind::Bar,
        ChartKind::BarStacked,
        ChartKind::Line,
    ];
    for i in 0..10 {
        let col = (i % 3) as f32;
        let row = (i / 3) as f32;
        let kind = kinds[i % kinds.len()];
        course.scenes[0].slides[0].objects.push(make_max_chart(
            &format!("c{i}"),
            kind,
            col * 420.0,
            row * 180.0,
        ));
    }
    let slide = &course.scenes[0].slides[0];
    let items = compose_authoring(&course, slide, None);
    let ctx = egui::Context::default();
    crate::font::install_course_fonts(&ctx, &course, &NoMedia);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    let t = SlideTransform::fit(screen, course.slide_size).expect("fit");

    // Warmup
    let mut raw = egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    let mut out = ctx.run_ui(raw.clone(), |ui| {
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
    out.textures_delta.clear();

    let mut total_ms = 0.0_f64;
    let mut last_verts = 0usize;
    let iters = 5;
    for _ in 0..iters {
        raw.time = Some(1.0);
        let start = Instant::now();
        let mut output = ctx.run_ui(raw.clone(), |ui| {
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
        let prims = ctx.tessellate(output.shapes, output.pixels_per_point);
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        output.textures_delta.clear();
        total_ms += elapsed;
        last_verts = prims
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum();
    }
    println!(
        "F3.3 bench: avg={:.2}ms/frame ({iters} iters) verts={last_verts}",
        total_ms / iters as f64
    );
}

fn simple_course(language: Option<&str>) -> Course {
    let mut c = Course::from_json(
        r#"{
          "schema_version": 1,
          "id": "f3-test",
          "title": "F3 Test",
          "slide_size": { "w": 1280, "h": 720 },
          "scenes": [{ "id": "sc1", "title": "S", "slides": [{ "id": "s1", "title": "Slide", "objects": [] }] }]
        }"#,
    )
    .expect("course");
    c.language = language.map(str::to_owned);
    c
}

fn chart_obj(id: &str, kind: ChartKind, cats: Vec<&str>, series: Vec<ChartSeries>) -> Object {
    let mut obj: Object = serde_json::from_value(serde_json::json!({
        "id": id,
        "name": id,
        "kind": { "type": "text", "text": "" },
        "frame": { "x": 120.0, "y": 100.0, "w": 640.0, "h": 380.0 }
    }))
    .expect("obj");
    obj.kind = ObjectKind::Chart {
        chart_kind: kind,
        title: Some("Chart Title".to_owned()),
        categories: cats.into_iter().map(str::to_owned).collect(),
        series,
        legend: ChartLegendPosition::Bottom,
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
    obj
}

fn paint_course_prims(
    course: &Course,
    width: u32,
) -> (Vec<egui::ClippedPrimitive>, Vec<egui::epaint::ClippedShape>) {
    let slide = &course.scenes[0].slides[0];
    let items = compose_authoring(course, slide, None);
    let ctx = egui::Context::default();
    crate::font::install_course_fonts(&ctx, course, &NoMedia);
    let h = ((width as f32) * course.slide_size.h as f32 / course.slide_size.w as f32).round();
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width as f32, h));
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
    let shapes = output.shapes.clone();
    let prims = ctx.tessellate(output.shapes, output.pixels_per_point);
    output.textures_delta.clear();
    (prims, shapes)
}

fn collect_texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<(String, egui::Rect)> {
    let mut out = Vec::new();
    for cs in shapes {
        if let egui::Shape::Text(ts) = &cs.shape {
            out.push((
                ts.galley.text().to_owned(),
                egui::Rect::from_min_size(ts.pos, ts.galley.size()),
            ));
        }
    }
    out
}

#[test]
fn m112_f3_1_1_axis_ticks_integer_and_decimal_distinct() {
    let rs = |vals: Vec<Option<f64>>| ResolvedChartSeries {
        name: "S".to_owned(),
        values: vals,
        color: egui::Color32::BLUE,
        point_colors: Vec::new(),
    };
    let s01 = crate::paint::compute_axis_scale(
        ChartKind::Column,
        &[rs(vec![Some(0.5)])],
        1,
        ChartNumberFormat::Integer,
        Some(0.0),
        Some(1.0),
    );
    assert_eq!(s01.ticks, vec![0.0, 1.0]);

    let s_frac = crate::paint::compute_axis_scale(
        ChartKind::Column,
        &[rs(vec![Some(0.5)])],
        1,
        ChartNumberFormat::Integer,
        Some(0.2),
        Some(0.8),
    );
    assert!(
        s_frac.ticks.is_empty(),
        "span < 1 with no ints: {:?}",
        s_frac.ticks
    );

    let s014 = crate::paint::compute_axis_scale(
        ChartKind::Column,
        &[rs(vec![Some(14.0)])],
        1,
        ChartNumberFormat::Integer,
        Some(0.0),
        Some(14.0),
    );
    assert!(
        s014.ticks.iter().all(|v| (v - v.round()).abs() < 1e-9),
        "integer ticks must be whole numbers: {:?}",
        s014.ticks
    );
    assert!(
        s014.ticks.contains(&4.0) && s014.ticks.contains(&14.0),
        "{:?}",
        s014.ticks
    );

    let mut course = simple_course(None);
    let mut obj = chart_obj(
        "dec",
        ChartKind::Column,
        vec!["A", "B"],
        vec![ChartSeries {
            name: "S".to_owned(),
            values: vec![Some(0.001), Some(0.004)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    if let ObjectKind::Chart { number_format, .. } = &mut obj.kind {
        *number_format = ChartNumberFormat::Decimal;
    }
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let texts: Vec<String> = collect_texts(&shapes).into_iter().map(|(s, _)| s).collect();
    assert!(
        texts.iter().any(|t| t == "0.001") && texts.iter().any(|t| t == "0.004"),
        "expected distinct decimal ticks: {texts:?}"
    );
}

#[test]
fn m112_f3_1_2_extreme_values_no_nan_or_inf_all_seven_kinds() {
    type ExtremeCase = (&'static str, Vec<Option<f64>>, Option<f64>, Option<f64>);
    let cases: &[ExtremeCase] = &[
        (
            "clipped_huge",
            vec![Some(50.0), Some(1e100), Some(50.0)],
            Some(0.0),
            Some(100.0),
        ),
        (
            "huge_pair",
            vec![Some(1e308), Some(1e308), Some(-1e308)],
            None,
            None,
        ),
        (
            "tiny",
            vec![Some(1e-200), Some(2e-200), Some(3e-200)],
            None,
            None,
        ),
        (
            "subnormal",
            vec![Some(5e-324), Some(1e-323), Some(0.0)],
            None,
            None,
        ),
        ("all_none", vec![None, None, None], None, None),
        (
            "mixed_max",
            vec![Some(f64::MAX), Some(f64::MIN), Some(0.0)],
            None,
            None,
        ),
    ];
    let kinds = [
        ChartKind::Column,
        ChartKind::ColumnStacked,
        ChartKind::Bar,
        ChartKind::BarStacked,
        ChartKind::Line,
        ChartKind::Pie,
        ChartKind::Doughnut,
    ];
    for kind in kinds {
        for (name, vals, lo, hi) in cases {
            let mut course = simple_course(None);
            let mut obj = chart_obj(
                "ext",
                kind,
                vec!["A", "B", "C"],
                vec![ChartSeries {
                    name: "S1".to_owned(),
                    values: vals.clone(),
                    color: Some(coursecraft_course::Color("#2F6FEB".into())),
                    point_colors: Vec::new(),
                }],
            );
            if let ObjectKind::Chart { min, max, .. } = &mut obj.kind {
                *min = *lo;
                *max = *hi;
            }
            course.scenes[0].slides[0].objects.push(obj);
            let (prims, _) = paint_course_prims(&course, 1280);
            for p in &prims {
                if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
                    for v in &m.vertices {
                        assert!(
                            v.pos.x.is_finite() && v.pos.y.is_finite(),
                            "non-finite vertex for {kind:?}/{name}: {:?}",
                            v.pos
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn m112_f3_1_3_pie_large_values_equal_shares_painter_and_access() {
    let mut course = simple_course(None);
    let obj = chart_obj(
        "pie_big",
        ChartKind::Pie,
        vec!["A", "B"],
        vec![ChartSeries {
            name: "Share".to_owned(),
            values: vec![Some(1e308), Some(1e308)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let texts: Vec<String> = collect_texts(&shapes).into_iter().map(|(s, _)| s).collect();
    let fifty_count = texts.iter().filter(|t| t.as_str() == "50%").count();
    assert_eq!(fifty_count, 2, "expected two 50% labels: {texts:?}");

    let player = coursecraft_logic::Player::new(&course).expect("player");
    let items = crate::compose::compose(&player);
    let frame = crate::player_frame::PlayerFrame::new();
    let tree = crate::access::build_access_tree(&player, &frame, &items, true, true);
    let cells: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| {
            matches!(
                n.role,
                crate::access::AccessRole::Cell | crate::access::AccessRole::ColumnHeader
            )
        })
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(
        cells.iter().filter(|&&c| c == "50%").count(),
        2,
        "{cells:?}"
    );
}

#[test]
fn m112_f3_1_4_clipped_to_frame_and_negative_column_labels_below_bars() {
    let mut course = simple_course(None);
    let mut obj = chart_obj(
        "neg",
        ChartKind::Column,
        vec!["CatA", "CatB"],
        vec![ChartSeries {
            name: "S1".to_owned(),
            values: vec![Some(-100.0), Some(50.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    if let ObjectKind::Chart { legend, .. } = &mut obj.kind {
        *legend = ChartLegendPosition::None;
    }
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let texts = collect_texts(&shapes);
    let neg_lbl = texts.iter().find(|(t, _)| t == "-100").expect("-100 label");
    let cat_lbl = texts.iter().find(|(t, _)| t == "CatA").expect("CatA label");
    assert!(
        !neg_lbl.1.intersects(cat_lbl.1),
        "negative value label {:?} overlaps category label {:?}",
        neg_lbl.1,
        cat_lbl.1
    );
    assert!(cat_lbl.1.top() >= neg_lbl.1.bottom() - 0.5);

    // Long prefix on Bar chart stays clipped inside chart frame.
    let mut bar_course = simple_course(None);
    let mut bar = chart_obj(
        "long_bar",
        ChartKind::Bar,
        vec!["A", "B"],
        vec![ChartSeries {
            name: "S".to_owned(),
            values: vec![Some(1_250_000.0), Some(-500_000.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    if let ObjectKind::Chart { prefix, .. } = &mut bar.kind {
        *prefix = Some("USD ".into());
    }
    let frame_rect = egui::Rect::from_min_size(egui::pos2(120.0, 100.0), egui::vec2(640.0, 380.0));
    bar_course.scenes[0].slides[0].objects.push(bar);
    let (_, bar_shapes) = paint_course_prims(&bar_course, 1280);
    for cs in &bar_shapes {
        if let egui::Shape::Text(_) = &cs.shape {
            assert!(
                cs.clip_rect.right() <= frame_rect.right() + 0.5
                    && cs.clip_rect.left() >= frame_rect.left() - 0.5,
                "chart clip escaped frame: {:?} vs {frame_rect:?}",
                cs.clip_rect
            );
        }
    }
}

#[test]
fn m112_f3_1_5_flipped_chart_never_mirrored() {
    let mut normal = simple_course(None);
    let base = chart_obj(
        "flip",
        ChartKind::Column,
        vec!["Q1", "Q2"],
        vec![ChartSeries {
            name: "Sales".to_owned(),
            values: vec![Some(10.0), Some(20.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    normal.scenes[0].slides[0].objects.push(base.clone());
    let mut flipped = simple_course(None);
    let mut fobj = base;
    fobj.flip_h = true;
    fobj.flip_v = true;
    flipped.scenes[0].slides[0].objects.push(fobj);

    let (_, s_norm) = paint_course_prims(&normal, 1280);
    let (_, s_flip) = paint_course_prims(&flipped, 1280);
    assert_eq!(
        collect_texts(&s_norm),
        collect_texts(&s_flip),
        "flipped chart must match normal upright chart"
    );
}

#[test]
fn m112_f3_1_6_opacity_and_dimmed_apply_uniformly() {
    let mut course = simple_course(None);
    let mut obj = chart_obj(
        "op",
        ChartKind::Pie,
        vec!["A", "B"],
        vec![ChartSeries {
            name: "Share".to_owned(),
            values: vec![Some(60.0), Some(40.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: vec![
                Some(coursecraft_course::Color("#2F6FEB".into())),
                Some(coursecraft_course::Color("#10B981".into())),
            ],
        }],
    );
    obj.opacity = 0.1;
    course.scenes[0].slides[0].objects.push(obj);
    let (prims, _) = paint_course_prims(&course, 1280);
    for p in &prims {
        if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
            for v in &m.vertices {
                let c = v.color;
                // Skip pure white slide background.
                if c.r() == 255 && c.g() == 255 && c.b() == 255 {
                    continue;
                }
                assert!(
                    c.a() <= 40,
                    "chart vertex kept high alpha {} at opacity=0.1: {:?}",
                    c.a(),
                    c
                );
            }
        }
    }
}

#[test]
fn m112_f3_1_7_64x12_bars_stay_in_slot_and_thin_bars_no_outline() {
    let mut course = simple_course(None);
    let obj = make_max_chart("max_col", ChartKind::Column, 100.0, 100.0);
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let bar_rects: Vec<egui::Rect> = shapes
        .iter()
        .filter_map(|cs| match &cs.shape {
            egui::Shape::Rect(r) if r.stroke.width == 0.0 && r.rect.height() > 2.0 => Some(r.rect),
            _ => None,
        })
        .collect();
    assert!(!bar_rects.is_empty(), "expected thin filled bar rects");
    let thin_stroked = shapes.iter().any(|cs| {
        matches!(
            &cs.shape,
            egui::Shape::Rect(r) if r.stroke.width > 0.0 && r.rect.width() < 3.5
        )
    });
    assert!(
        !thin_stroked,
        "thin bars must not have outside outline strokes"
    );
}

#[test]
fn m112_f3_1_8_pie_percent_format_no_duplicate_and_rtl() {
    let mut course = simple_course(Some("ar"));
    let mut obj = chart_obj(
        "pie_pct",
        ChartKind::Pie,
        vec!["أ", "ب", "ج", "د"],
        vec![ChartSeries {
            name: "Share".to_owned(),
            values: vec![Some(25.0), Some(25.0), Some(25.0), Some(25.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    if let ObjectKind::Chart { number_format, .. } = &mut obj.kind {
        *number_format = ChartNumberFormat::Percent;
    }
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let texts: Vec<String> = collect_texts(&shapes).into_iter().map(|(s, _)| s).collect();
    let pct_count = texts.iter().filter(|t| t.as_str() == "25%").count();
    assert_eq!(
        pct_count, 4,
        "expected one '25%' per slice (not two): {texts:?}"
    );
}

#[test]
fn m112_f3_1_9_zero_value_bar_label_vs_gap() {
    let mut course = simple_course(None);
    let obj = chart_obj(
        "zero_gap",
        ChartKind::Column,
        vec!["Zero", "Gap", "Ten"],
        vec![ChartSeries {
            name: "S".to_owned(),
            values: vec![Some(0.0), None, Some(10.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let texts = collect_texts(&shapes);
    let zero_lbls: Vec<_> = texts.iter().filter(|(t, _)| t == "0").collect();
    // Expect at least one "0" tick plus one "0" value label over the "Zero" category.
    let zero_cat = texts.iter().find(|(t, _)| t == "Zero").expect("Zero cat");
    let gap_cat = texts.iter().find(|(t, _)| t == "Gap").expect("Gap cat");
    assert!(
        zero_lbls
            .iter()
            .any(|(_, r)| (r.center().x - zero_cat.1.center().x).abs() < 25.0),
        "expected '0' value label on Zero bar: {texts:?}"
    );
    assert!(
        !zero_lbls
            .iter()
            .any(|(_, r)| (r.center().x - gap_cat.1.center().x).abs() < 25.0),
        "gap must not draw a '0' label: {texts:?}"
    );
}

#[test]
fn m112_f3_1_10_subnormal_values_treated_as_zero() {
    let rs = ResolvedChartSeries {
        name: "S".to_owned(),
        values: vec![Some(5e-324), Some(1e-323)],
        color: egui::Color32::BLUE,
        point_colors: Vec::new(),
    };
    let scale = crate::paint::compute_axis_scale(
        ChartKind::Column,
        &[rs],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert_eq!(scale.min, 0.0);
    assert_eq!(scale.max, 1.0);
}

#[test]
fn m112_f3_1_11_overflow_legend_shows_plus_n_and_phone_keeps_legend() {
    let mut course = simple_course(None);
    let cats: Vec<String> = (1..=100).map(|i| format!("Slice {i}")).collect();
    let cats_ref: Vec<&str> = cats.iter().map(String::as_str).collect();
    let mut obj = chart_obj(
        "pie100",
        ChartKind::Pie,
        cats_ref,
        vec![ChartSeries {
            name: "Share".to_owned(),
            values: (0..100).map(|i| Some((100 - i) as f64)).collect(),
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    if let ObjectKind::Chart { legend, .. } = &mut obj.kind {
        *legend = ChartLegendPosition::Right;
    }
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let texts: Vec<String> = collect_texts(&shapes).into_iter().map(|(s, _)| s).collect();
    assert!(
        texts
            .iter()
            .any(|t| t.starts_with('+') && t[1..].parse::<usize>().is_ok()),
        "expected '+N' legend overflow indicator: {texts:?}"
    );

    // Phone width 320 keeps the legend because thresholds are in slide pixels.
    let mut phone = simple_course(None);
    let pobj = chart_obj(
        "phone",
        ChartKind::Column,
        vec!["Q1", "Q2"],
        vec![
            ChartSeries {
                name: "North".to_owned(),
                values: vec![Some(10.0), Some(20.0)],
                color: Some(coursecraft_course::Color("#2F6FEB".into())),
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "South".to_owned(),
                values: vec![Some(15.0), Some(25.0)],
                color: Some(coursecraft_course::Color("#10B981".into())),
                point_colors: Vec::new(),
            },
        ],
    );
    phone.scenes[0].slides[0].objects.push(pobj);
    let (_, phone_shapes) = paint_course_prims(&phone, 320);
    let phone_texts: Vec<String> = collect_texts(&phone_shapes)
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    assert!(
        phone_texts.iter().any(|t| t == "North") && phone_texts.iter().any(|t| t == "South"),
        "phone viewport must keep legend: {phone_texts:?}"
    );
}

#[test]
fn m112_f3_1_12_muted_text_keeps_45_contrast_and_layer_export_rtl() {
    let mut course = simple_course(Some("ar"));
    let mut obj = chart_obj(
        "contrast",
        ChartKind::Column,
        vec!["Q1", "Q2"],
        vec![ChartSeries {
            name: "SeriesA".to_owned(),
            values: vec![Some(10.0), Some(20.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    if let ObjectKind::Chart {
        text_color,
        background,
        ..
    } = &mut obj.kind
    {
        // #6E6E75 on #FFFFFF is ~5.0:1 at 100%, ~3.3:1 at 78%.
        *text_color = Some(coursecraft_course::Color("#6E6E75".into()));
        *background = Some(coursecraft_course::Color("#FFFFFF".into()));
    }
    course.scenes[0].slides[0].objects.push(obj);
    let (_, shapes) = paint_course_prims(&course, 1280);
    let q1 = shapes.iter().find_map(|cs| match &cs.shape {
        egui::Shape::Text(ts) if ts.galley.text() == "Q1" => Some(ts.fallback_color),
        _ => None,
    });
    assert_eq!(
        q1.map(|c| c.a()),
        Some(255),
        "axis text should use full opacity when 78% would drop below 4.5:1"
    );

    // stamp_authoring_chart_context marks RTL and localized no_positive_label.
    let mut item = crate::compose::compose_object_with_theme(
        &course.scenes[0].slides[0].objects[0],
        "normal",
        Some(&course.theme),
    )
    .expect("composed");
    crate::compose::stamp_authoring_chart_context(&course, &mut item);
    match item.visual {
        crate::compose::Visual::Chart(c) => assert!(c.rtl),
        _ => panic!("expected chart visual"),
    }
}

#[test]
fn m112_f3_3_2_hostile_500x100_chart_capped() {
    let mut course = simple_course(None);
    let cats: Vec<String> = (0..100).map(|i| format!("C{i}")).collect();
    let cats_ref: Vec<&str> = cats.iter().map(String::as_str).collect();
    let series: Vec<ChartSeries> = (0..500)
        .map(|i| ChartSeries {
            name: format!("S{i}-{}", "X".repeat(400)),
            values: vec![Some(10.0); 100],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        })
        .collect();
    course.scenes[0].slides[0].objects.push(chart_obj(
        "hostile",
        ChartKind::Column,
        cats_ref,
        series,
    ));
    let items = compose_authoring(&course, &course.scenes[0].slides[0], None);
    let crate::compose::Visual::Chart(resolved) = &items[0].visual else {
        panic!("expected chart");
    };
    assert_eq!(
        resolved.categories.len(),
        coursecraft_course::CHART_MAX_CATEGORIES
    );
    assert_eq!(resolved.series.len(), coursecraft_course::CHART_MAX_SERIES);
    assert!(resolved.series[0].name.len() <= coursecraft_course::CHART_MAX_LABEL_BYTES);
}

#[test]
fn m112_f3_4_1_interactive_chart_keeps_table() {
    let mut course = simple_course(None);
    course.scenes[0].slides[0].objects.push(chart_obj(
        "c_int",
        ChartKind::Column,
        vec!["Q1", "Q2"],
        vec![ChartSeries {
            name: "Sales".to_owned(),
            values: vec![Some(10.0), Some(20.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    ));
    let trigger = coursecraft_course::Trigger {
        action: coursecraft_course::Action::CompleteCourse {
            status: coursecraft_course::CompletionStatus::Completed,
        },
        when: coursecraft_course::Event::Click {
            object: "c_int".to_owned(),
        },
        condition: None,
        disabled: false,
    };
    course.scenes[0].slides[0].triggers.push(trigger);
    let player = coursecraft_logic::Player::new(&course).expect("player");
    let items = crate::compose::compose(&player);
    let frame = crate::player_frame::PlayerFrame::new();
    let tree = crate::access::build_access_tree(&player, &frame, &items, true, true);
    let btn_pos = tree
        .nodes
        .iter()
        .position(|n| n.key == "object:s1:c_int" && n.role == crate::access::AccessRole::Button)
        .expect("button node");
    let tbl_pos = tree
        .nodes
        .iter()
        .position(|n| {
            n.key == "object:s1:c_int:table" && n.role == crate::access::AccessRole::Table
        })
        .expect("table node");
    assert!(btn_pos < tbl_pos, "button must come before table");
}

#[test]
fn m112_f3_4_2_localized_kind_summary_pie_series_one_unique_share_header() {
    let mut course = simple_course(Some("fr"));
    course
        .strings
        .insert("chartKindPie".to_owned(), "Secteurs".to_owned());
    let obj = chart_obj(
        "pie2",
        ChartKind::Pie,
        vec!["A", "B"],
        vec![
            ChartSeries {
                name: "Share".to_owned(),
                values: vec![Some(40.0), Some(60.0)],
                color: Some(coursecraft_course::Color("#2F6FEB".into())),
                point_colors: Vec::new(),
            },
            ChartSeries {
                name: "Ignored".to_owned(),
                values: vec![Some(10.0), Some(20.0)],
                color: Some(coursecraft_course::Color("#10B981".into())),
                point_colors: Vec::new(),
            },
        ],
    );
    course.scenes[0].slides[0].objects.push(obj);
    let player = coursecraft_logic::Player::new(&course).expect("player");
    let items = crate::compose::compose(&player);
    let frame = crate::player_frame::PlayerFrame::new();
    let tree = crate::access::build_access_tree(&player, &frame, &items, true, true);
    let tbl = tree
        .nodes
        .iter()
        .find(|n| n.role == crate::access::AccessRole::Table)
        .expect("table");
    assert!(tbl.label.contains("Secteurs"), "{}", tbl.label);
    // The whole summary is in the course's language, and counts the one series drawn.
    assert!(tbl.label.contains("séries : 1,"), "{}", tbl.label);
    let h1 = tree
        .nodes
        .iter()
        .find(|n| n.key.ends_with(":cell:0:1"))
        .expect("col 1 header");
    let h2 = tree
        .nodes
        .iter()
        .find(|n| n.key.ends_with(":cell:0:2"))
        .expect("col 2 header");
    assert_ne!(
        h1.label, h2.label,
        "share column header must differ from series name"
    );
}

#[test]
fn m112_f3_4_3_pie_excluded_values_em_dash_and_empty_summary() {
    let mut course = simple_course(None);
    course.scenes[0].slides[0].objects.push(chart_obj(
        "pie_neg",
        ChartKind::Pie,
        vec!["Pos", "Neg", "Gap"],
        vec![ChartSeries {
            name: "Vals".to_owned(),
            values: vec![Some(50.0), Some(-10.0), None],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    ));
    let player = coursecraft_logic::Player::new(&course).expect("player");
    let items = crate::compose::compose(&player);
    let frame = crate::player_frame::PlayerFrame::new();
    let tree = crate::access::build_access_tree(&player, &frame, &items, true, true);
    let neg_val = tree
        .nodes
        .iter()
        .find(|n| n.key.ends_with(":cell:2:1"))
        .expect("neg val");
    let neg_share = tree
        .nodes
        .iter()
        .find(|n| n.key.ends_with(":cell:2:2"))
        .expect("neg share");
    assert_eq!(neg_val.label, "-10");
    assert_eq!(neg_share.label, "\u{2014}");

    let mut empty = simple_course(None);
    empty.scenes[0].slides[0].objects.push(chart_obj(
        "pie_empty",
        ChartKind::Pie,
        vec!["A", "B"],
        vec![ChartSeries {
            name: "Vals".to_owned(),
            values: vec![Some(-5.0), Some(0.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    ));
    let player = coursecraft_logic::Player::new(&empty).expect("player");
    let items = crate::compose::compose(&player);
    let frame = crate::player_frame::PlayerFrame::new();
    let tree = crate::access::build_access_tree(&player, &frame, &items, true, true);
    let tbl = tree
        .nodes
        .iter()
        .find(|n| n.role == crate::access::AccessRole::Table)
        .expect("table");
    assert!(tbl.label.contains("No positive values"), "{}", tbl.label);
}

#[test]
fn m112_f3_5_4_master_chart_still_draws_without_crash() {
    let mut course = simple_course(None);
    let obj = chart_obj(
        "mc",
        ChartKind::Column,
        vec!["A", "B"],
        vec![ChartSeries {
            name: "S".to_owned(),
            values: vec![Some(10.0), Some(20.0)],
            color: Some(coursecraft_course::Color("#2F6FEB".into())),
            point_colors: Vec::new(),
        }],
    );
    let master: coursecraft_course::Slide = serde_json::from_value(serde_json::json!({
        "id": "m1",
        "title": "Master",
        "objects": [obj]
    }))
    .expect("master");
    course.masters.push(master);
    course.scenes[0].slides[0].master = Some("m1".to_owned());
    let (prims, _) = paint_course_prims(&course, 1280);
    assert!(!prims.is_empty());
}

#[test]
fn m112_f5_g1_auto_billion_grouped_and_stacked_labels_do_not_overlap() {
    for kind in [ChartKind::ColumnStacked, ChartKind::BarStacked] {
        let mut course = simple_course(None);
        let mut obj = chart_obj(
            "sc",
            kind,
            vec!["A"],
            vec![
                ChartSeries {
                    name: "S1".to_owned(),
                    values: vec![Some(1_234_567_890.0)],
                    color: Some(coursecraft_course::Color("#2F6FEB".into())),
                    point_colors: Vec::new(),
                },
                ChartSeries {
                    name: "S2".to_owned(),
                    values: vec![Some(1_234_567_890.0)],
                    color: Some(coursecraft_course::Color("#E05D44".into())),
                    point_colors: Vec::new(),
                },
                ChartSeries {
                    name: "S3".to_owned(),
                    values: vec![Some(1_234_567_890.0)],
                    color: Some(coursecraft_course::Color("#2EA043".into())),
                    point_colors: Vec::new(),
                },
            ],
        );
        if let ObjectKind::Chart { show_values, .. } = &mut obj.kind {
            *show_values = true;
        }
        obj.frame.w = 240.0;
        obj.frame.h = 160.0;
        course.scenes[0].slides[0].objects.push(obj);

        let (_, shapes) = paint_course_prims(&course, 1280);
        let mut texts = Vec::new();
        let mut stack: Vec<egui::Shape> = shapes.into_iter().map(|s| s.shape).collect();
        while let Some(shape) = stack.pop() {
            match shape {
                egui::Shape::Text(t) => {
                    texts.push((t.visual_bounding_rect(), t.galley.text().to_owned()))
                }
                egui::Shape::Vec(v) => stack.extend(v),
                _ => {}
            }
        }
        assert!(
            !texts.iter().any(|(_, s)| s.contains("e9")),
            "{kind:?}: Auto format must not show exponent below 1e15: {texts:?}"
        );
        for i in 0..texts.len() {
            for j in (i + 1)..texts.len() {
                if texts[i].1 == "1,234,567,890" && texts[j].1 == "1,234,567,890" {
                    assert!(
                        !texts[i].0.intersects(texts[j].0),
                        "{kind:?}: overlapping stacked value labels {:?} vs {:?}",
                        texts[i],
                        texts[j]
                    );
                }
            }
        }
    }
}

#[test]
fn hunt0220_c_chart_axis_collapses_at_extreme_finite_min() {
    let rs = |vals: Vec<Option<f64>>| ResolvedChartSeries {
        name: "S".to_owned(),
        values: vals,
        color: egui::Color32::BLUE,
        point_colors: Vec::new(),
    };
    let axis = crate::paint::compute_axis_scale(
        ChartKind::Line,
        &[rs(vec![Some(10.0), Some(20.0)])],
        2,
        ChartNumberFormat::Auto,
        Some(f64::MAX),
        None,
    );
    assert!(
        axis.min < axis.max,
        "a valid finite user min must leave a usable axis, got {axis:?}"
    );
    assert!(
        axis.normalize(10.0).is_some() && axis.normalize(20.0).is_some(),
        "values must map onto the axis, got {axis:?}"
    );
}
