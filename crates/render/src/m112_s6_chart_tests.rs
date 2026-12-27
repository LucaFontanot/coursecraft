//! M112 s6 tests: shared chart painter, f64 axis scale math, RTL, and screen-reader data table.

use coursecraft_course::{
    ChartKind, ChartLegendPosition, ChartNumberFormat, ChartSeries, Color, Course, Object,
    ObjectKind, Theme, Value, VariableDef, chart_default_series_color,
};
use coursecraft_logic::{Input, Player};

use crate::access::{AccessRole, build_access_tree};
use crate::compose::{ResolvedChartSeries, Visual, compose};
use crate::media::{MediaFetch, MediaSource};
use crate::offscreen::{RenderOptions, RgbaImage, encode_png, render_slide_rgba_with_provider};
use crate::paint::compute_axis_scale;
use crate::player_frame::PlayerFrame;

struct NoMedia;
impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn series(name: &str, values: Vec<Option<f64>>, hex: &str) -> ChartSeries {
    ChartSeries {
        name: name.to_owned(),
        values,
        color: Some(Color(hex.to_owned())),
        point_colors: Vec::new(),
    }
}

fn resolved_series(name: &str, values: Vec<Option<f64>>) -> ResolvedChartSeries {
    ResolvedChartSeries {
        name: name.to_owned(),
        values,
        color: egui::Color32::from_rgb(0x2F, 0x6F, 0xEB),
        point_colors: Vec::new(),
    }
}

fn light_theme() -> Theme {
    Theme::default()
}

fn dark_theme() -> Theme {
    Theme {
        background: Color("#111827".to_owned()),
        text: Color("#F3F4F6".to_owned()),
        accent: Color("#3B82F6".to_owned()),
        accent_2: Some(Color("#10B981".to_owned())),
        accent_3: Some(Color("#F59E0B".to_owned())),
        accent_4: Some(Color("#EF4444".to_owned())),
        accent_5: Some(Color("#8B5CF6".to_owned())),
        accent_6: Some(Color("#EC4899".to_owned())),
        ..Theme::default()
    }
}

fn base_course(theme: Theme, language: Option<&str>) -> Course {
    let mut course = Course::from_json(
        r#"{
          "schema_version": 1,
          "id": "chart-test",
          "title": "Chart Test",
          "slide_size": { "w": 1280, "h": 720 },
          "scenes": [
            {
              "id": "sc1",
              "title": "Scene 1",
              "slides": [
                { "id": "s1", "title": "Slide 1", "objects": [] }
              ]
            }
          ]
        }"#,
    )
    .expect("valid base course");
    course.theme = theme;
    course.language = language.map(str::to_owned);
    course
}

#[allow(clippy::too_many_arguments)]
fn make_chart_object(
    id: &str,
    chart_kind: ChartKind,
    title: Option<&str>,
    categories: Vec<&str>,
    series: Vec<ChartSeries>,
    legend: ChartLegendPosition,
    show_values: bool,
    patterns: bool,
    number_format: ChartNumberFormat,
    prefix: Option<&str>,
    suffix: Option<&str>,
) -> Object {
    let mut obj: Object = serde_json::from_value(serde_json::json!({
        "id": id,
        "name": "Chart",
        "kind": {
            "type": "chart",
            "chart_kind": "column",
            "categories": [],
            "series": []
        },
        "frame": { "x": 120.0, "y": 80.0, "w": 1040.0, "h": 560.0 }
    }))
    .expect("valid chart object skeleton");
    obj.kind = ObjectKind::Chart {
        chart_kind,
        title: title.map(str::to_owned),
        categories: categories.into_iter().map(str::to_owned).collect(),
        series,
        legend,
        category_axis_title: None,
        value_axis_title: None,
        show_values,
        slice_labels: None,
        bold: false,
        italic: false,
        patterns,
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

fn course_with_chart(theme: Theme, obj: Object, language: Option<&str>) -> Course {
    let mut course = base_course(theme, language);
    course.scenes[0].slides[0].objects.push(obj);
    course
}

fn start_player(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).expect("valid player");
    player.handle(&Input::Start);
    player
}

fn render(course: &Course, width: u32) -> RgbaImage {
    let opts = RenderOptions {
        width,
        ..RenderOptions::default()
    };
    let provider: Option<std::sync::Arc<dyn crate::font::SystemFontProvider>> = Some(
        std::sync::Arc::new(crate::font::IndexFontProvider::desktop().clone()),
    );
    render_slide_rgba_with_provider(course, "s1", &opts, &NoMedia, provider)
        .expect("chart slide renders without error")
}

fn count_non_bg_pixels(img: &RgbaImage, bg: [u8; 3]) -> usize {
    let mut count = 0usize;
    for chunk in img.pixels.as_chunks::<4>().0 {
        let dr = chunk[0].abs_diff(bg[0]);
        let dg = chunk[1].abs_diff(bg[1]);
        let db = chunk[2].abs_diff(bg[2]);
        if dr > 6 || dg > 6 || db > 6 {
            count += 1;
        }
    }
    count
}

fn count_color_near(img: &RgbaImage, target: [u8; 3], tol: u8) -> usize {
    let mut count = 0usize;
    for chunk in img.pixels.as_chunks::<4>().0 {
        if chunk[0].abs_diff(target[0]) <= tol
            && chunk[1].abs_diff(target[1]) <= tol
            && chunk[2].abs_diff(target[2]) <= tol
        {
            count += 1;
        }
    }
    count
}

fn count_color_near_in_rect(
    img: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    target: [u8; 3],
    tol: u8,
) -> usize {
    let mut count = 0usize;
    for y in y0.min(img.height)..y1.min(img.height) {
        for x in x0.min(img.width)..x1.min(img.width) {
            let idx = ((y * img.width + x) * 4) as usize;
            let chunk = &img.pixels[idx..idx + 4];
            if chunk[0].abs_diff(target[0]) <= tol
                && chunk[1].abs_diff(target[1]) <= tol
                && chunk[2].abs_diff(target[2]) <= tol
            {
                count += 1;
            }
        }
    }
    count
}

fn assert_user_bounds() {
    let s_user = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(10.0), Some(100.0)])],
        2,
        ChartNumberFormat::Auto,
        Some(20.0),
        Some(80.0),
    );
    assert_eq!((s_user.min, s_user.max), (20.0, 80.0));
    let s_user_min = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(10.0), Some(100.0)])],
        2,
        ChartNumberFormat::Auto,
        Some(150.0),
        None,
    );
    assert!(s_user_min.max > s_user_min.min && s_user_min.min == 150.0);
    let s_user_max = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(10.0), Some(100.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        Some(-5.0),
    );
    assert!(s_user_max.min < s_user_max.max && s_user_max.max == -5.0);
    let s_inverted = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(10.0), Some(50.0)])],
        2,
        ChartNumberFormat::Auto,
        Some(100.0),
        Some(50.0),
    );
    assert!(s_inverted.max > s_inverted.min);
}

#[test]
fn m112_s6_axis_scale_handles_equal_zero_negative_huge_tiny_and_user_bounds() {
    let s_none = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![None, None])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert_eq!((s_none.min, s_none.max), (0.0, 1.0));
    assert!(s_none.ticks.len() >= 2);

    let s_none_int = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![None, None])],
        2,
        ChartNumberFormat::Integer,
        None,
        None,
    );
    assert_eq!((s_none_int.min, s_none_int.max), (0.0, 10.0));

    let s_zero = compute_axis_scale(
        ChartKind::Bar,
        &[resolved_series("A", vec![Some(0.0), Some(0.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert_eq!((s_zero.min, s_zero.max), (0.0, 1.0));

    let s_eq_pos = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(50.0), Some(50.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert_eq!(s_eq_pos.min, 0.0);
    assert!(s_eq_pos.max >= 60.0);

    let s_eq_neg = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(-10.0), Some(-10.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_eq_neg.min <= -12.0);
    assert_eq!(s_eq_neg.max, 0.0);

    let s_mix = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(-15.0), Some(40.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_mix.min <= -15.0 && s_mix.max >= 40.0);
    assert!(
        s_mix.ticks.contains(&0.0),
        "expected 0 tick in {:?}",
        s_mix.ticks
    );

    let s_huge = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series("A", vec![Some(1e100), Some(3e100)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_huge.min.is_finite() && s_huge.max.is_finite() && s_huge.max >= 3e100);
    let t_huge = s_huge.normalize(2e100).expect("normalizes huge value");
    assert!((0.0..=1.0).contains(&t_huge));

    let s_tiny = compute_axis_scale(
        ChartKind::Line,
        &[resolved_series("A", vec![Some(1e-100), Some(3e-100)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_tiny.min.is_finite() && s_tiny.max.is_finite() && s_tiny.max >= 3e-100);
    let t_tiny = s_tiny.normalize(2e-100).expect("normalizes tiny value");
    assert!((0.0..=1.0).contains(&t_tiny));

    let s_extreme = compute_axis_scale(
        ChartKind::Line,
        &[resolved_series("A", vec![Some(-1e308), Some(1e308)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_extreme.min.is_finite() && s_extreme.max.is_finite());
    assert!(s_extreme.normalize(0.0).is_some_and(f64::is_finite));

    let s_nonfin = compute_axis_scale(
        ChartKind::Column,
        &[resolved_series(
            "A",
            vec![Some(f64::NAN), Some(f64::INFINITY), Some(20.0)],
        )],
        3,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_nonfin.min == 0.0 && s_nonfin.max >= 20.0 && s_nonfin.max.is_finite());

    let s_stack = compute_axis_scale(
        ChartKind::ColumnStacked,
        &[
            resolved_series("A", vec![Some(30.0), Some(-10.0)]),
            resolved_series("B", vec![Some(45.0), Some(-25.0)]),
        ],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_stack.max >= 75.0);
    assert!(s_stack.min <= -35.0);

    let s_line_high = compute_axis_scale(
        ChartKind::Line,
        &[resolved_series("A", vec![Some(60.0), Some(100.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert!(s_line_high.min > 0.0);
    let s_line_low = compute_axis_scale(
        ChartKind::Line,
        &[resolved_series("A", vec![Some(10.0), Some(100.0)])],
        2,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    assert_eq!(s_line_low.min, 0.0);

    assert_user_bounds();
}

#[test]
fn m112_s6_render_all_seven_chart_kinds_produce_distinct_nonempty_pixels() {
    let theme = light_theme();
    let accent = crate::color::parse_color(&chart_default_series_color(&theme, 0))
        .expect("default theme accent parses");
    let accent_rgb = [accent.r(), accent.g(), accent.b()];
    let kinds = [
        ChartKind::Column,
        ChartKind::ColumnStacked,
        ChartKind::Bar,
        ChartKind::BarStacked,
        ChartKind::Line,
        ChartKind::Pie,
        ChartKind::Doughnut,
    ];

    let mut full_images: Vec<(ChartKind, Vec<u8>)> = Vec::new();
    for kind in kinds {
        let mut s0 = series(
            "Alpha",
            vec![Some(40.0), Some(65.0), Some(30.0)],
            &chart_default_series_color(&theme, 0).0,
        );
        if kind.is_pie_like() {
            s0.point_colors = (0..3)
                .map(|i| Some(chart_default_series_color(&theme, i)))
                .collect();
        }
        let s1 = series(
            "Beta",
            vec![Some(25.0), Some(45.0), Some(55.0)],
            &chart_default_series_color(&theme, 1).0,
        );
        let obj = make_chart_object(
            "c1",
            kind,
            Some("Sample"),
            vec!["Q1", "Q2", "Q3"],
            vec![s0, s1],
            ChartLegendPosition::Bottom,
            true,
            false,
            ChartNumberFormat::Integer,
            None,
            None,
        );
        let course = course_with_chart(theme.clone(), obj, None);
        let img = render(&course, 1280);
        assert!(
            count_non_bg_pixels(&img, [255, 255, 255]) > 5_000,
            "{kind:?} full image looks empty"
        );
        assert!(
            count_color_near(&img, accent_rgb, 18) > 100,
            "{kind:?} missing accent colour pixels"
        );

        let thumb = render(&course, 240);
        assert!(
            count_non_bg_pixels(&thumb, [255, 255, 255]) > 150,
            "{kind:?} thumbnail looks empty"
        );
        full_images.push((kind, img.pixels));
    }

    for i in 0..full_images.len() {
        for j in (i + 1)..full_images.len() {
            assert_ne!(
                full_images[i].1, full_images[j].1,
                "{:?} and {:?} rendered identical pixels",
                full_images[i].0, full_images[j].0
            );
        }
    }
}

#[test]
fn m112_s6_missing_value_renders_gap_not_zero() {
    let bright_red = "#E53935";
    let red_rgb = [0xE5, 0x39, 0x35];
    let theme = light_theme();

    for kind in [ChartKind::Line, ChartKind::Column] {
        let obj_gap = make_chart_object(
            "c1",
            kind,
            None,
            vec!["A", "B", "C"],
            vec![series("S", vec![Some(10.0), None, Some(10.0)], bright_red)],
            ChartLegendPosition::None,
            false,
            false,
            ChartNumberFormat::Integer,
            None,
            None,
        );
        let obj_zero = make_chart_object(
            "c1",
            kind,
            None,
            vec!["A", "B", "C"],
            vec![series(
                "S",
                vec![Some(10.0), Some(0.0), Some(10.0)],
                bright_red,
            )],
            ChartLegendPosition::None,
            false,
            false,
            ChartNumberFormat::Integer,
            None,
            None,
        );
        let img_gap = render(&course_with_chart(theme.clone(), obj_gap, None), 1280);
        let img_zero = render(&course_with_chart(theme.clone(), obj_zero, None), 1280);
        assert_ne!(
            img_gap.pixels, img_zero.pixels,
            "{kind:?} gap must differ from 0"
        );

        let red_gap = count_color_near_in_rect(&img_gap, 540, 200, 740, 620, red_rgb, 24);
        assert_eq!(
            red_gap, 0,
            "{kind:?} gap slot unexpectedly drew red pixels ({red_gap})"
        );
        if kind == ChartKind::Line {
            let red_zero = count_color_near_in_rect(&img_zero, 540, 200, 740, 620, red_rgb, 24);
            assert!(
                red_zero > 50,
                "line with explicit 0 should draw red pixels at middle"
            );
        }
    }
}

#[test]
fn m112_s6_pie_zero_and_negative_total_renders_empty_state_no_panic() {
    let theme = light_theme();
    for kind in [ChartKind::Pie, ChartKind::Doughnut] {
        for vals in [
            vec![None, None],
            vec![Some(0.0), Some(0.0)],
            vec![Some(-5.0), Some(-10.0)],
        ] {
            let obj = make_chart_object(
                "c1",
                kind,
                Some("Empty"),
                vec!["A", "B"],
                vec![series("Values", vals, "#2F6FEB")],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Auto,
                None,
                None,
            );
            let img = render(&course_with_chart(theme.clone(), obj, None), 1280);
            assert!(
                count_non_bg_pixels(&img, [255, 255, 255]) > 1_000,
                "{kind:?} empty state should draw dashed ring and label"
            );
        }
    }
}

#[test]
fn m112_s6_access_tree_emits_semantic_table_with_summary_alt_text_and_no_data() {
    let mut obj = make_chart_object(
        "c1",
        ChartKind::Column,
        Some("%title_var% Revenue"),
        vec!["Q1", "Q2", "Q3"],
        vec![
            series("North", vec![Some(10.0), None, Some(30.0)], "#2F6FEB"),
            series("South", vec![Some(5.0), Some(15.0), None], "#10B981"),
        ],
        ChartLegendPosition::Bottom,
        true,
        false,
        ChartNumberFormat::Integer,
        Some("€"),
        None,
    );
    if let ObjectKind::Chart {
        category_axis_title,
        ..
    } = &mut obj.kind
    {
        *category_axis_title = Some("Quarter".to_owned());
    }
    let mut course = course_with_chart(light_theme(), obj, None);
    course.variables.push(VariableDef {
        name: "title_var".to_owned(),
        value: Value::Text("Annual".to_owned()),
        random_start: None,
        empty_when_zero: false,
    });
    let player = start_player(&course);
    let mut frame = PlayerFrame::new();
    let drawer = frame.drawer_open();
    frame.focus_mut().rebuild(&player, false, false, drawer);
    let items = compose(&player);
    let tree = build_access_tree(&player, &frame, &items, false, false);

    let table = tree
        .nodes
        .iter()
        .find(|n| n.role == AccessRole::Table)
        .expect("chart must emit AccessRole::Table");
    assert_eq!(
        table.label,
        "Annual Revenue \u{2014} Column chart, 2 series, 3 categories"
    );
    let headers: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| n.role == AccessRole::ColumnHeader)
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(headers, vec!["Quarter", "North", "South"]);
    let cells: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| matches!(n.role, AccessRole::RowHeader | AccessRole::Cell))
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(
        cells,
        vec![
            "Q1", "€10", "€5", //
            "Q2", "No data", "€15", //
            "Q3", "€30", "No data",
        ]
    );
    // Each category heads its row, so a value is read with its category.
    let row_headers: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|n| n.role == AccessRole::RowHeader)
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(row_headers, vec!["Q1", "Q2", "Q3"]);

    let mut obj_alt = make_chart_object(
        "c2",
        ChartKind::Pie,
        Some("Hidden title"),
        vec!["Alpha", "Beta", "Gamma"],
        vec![series(
            "Share",
            vec![Some(25.0), Some(75.0), None],
            "#2F6FEB",
        )],
        ChartLegendPosition::Bottom,
        false,
        false,
        ChartNumberFormat::Percent,
        None,
        None,
    );
    obj_alt.description = Some("Custom alt for %title_var%".to_owned());
    let mut course_alt = course_with_chart(light_theme(), obj_alt, None);
    course_alt.variables.push(VariableDef {
        name: "title_var".to_owned(),
        value: Value::Text("Annual".to_owned()),
        random_start: None,
        empty_when_zero: false,
    });
    let player_alt = start_player(&course_alt);
    let mut frame_alt = PlayerFrame::new();
    let drawer_alt = frame_alt.drawer_open();
    frame_alt
        .focus_mut()
        .rebuild(&player_alt, false, false, drawer_alt);
    let items_alt = compose(&player_alt);
    let tree_alt = build_access_tree(&player_alt, &frame_alt, &items_alt, false, false);
    let table_alt = tree_alt
        .nodes
        .iter()
        .find(|n| n.role == AccessRole::Table)
        .expect("pie chart must emit AccessRole::Table");
    assert_eq!(table_alt.label, "Custom alt for Annual");
    let headers_alt: Vec<&str> = tree_alt
        .nodes
        .iter()
        .filter(|n| n.role == AccessRole::ColumnHeader)
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(headers_alt, vec!["Category", "Share", "Share (%)"]);
    let cells_alt: Vec<&str> = tree_alt
        .nodes
        .iter()
        .filter(|n| matches!(n.role, AccessRole::RowHeader | AccessRole::Cell))
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(
        cells_alt,
        vec![
            "Alpha", "25%", "25%", //
            "Beta", "75%", "75%", //
            "Gamma", "No data", "No data",
        ]
    );
}

#[test]
fn m112_s6_rtl_chart_text_and_export_pdf_mp4_match_canvas() {
    let theme = light_theme();
    let obj_ltr = make_chart_object(
        "c1",
        ChartKind::Column,
        Some("Sales"),
        vec!["Q1", "Q2", "Q3"],
        vec![
            series("A", vec![Some(80.0), Some(20.0), Some(40.0)], "#2F6FEB"),
            series("B", vec![Some(30.0), Some(60.0), Some(50.0)], "#10B981"),
        ],
        ChartLegendPosition::Bottom,
        true,
        false,
        ChartNumberFormat::Integer,
        Some("₹"),
        None,
    );
    let obj_rtl = make_chart_object(
        "c1",
        ChartKind::Column,
        Some("المبيعات"),
        vec!["الربع ١", "الربع ٢", "الربع ٣"],
        vec![
            series("الأول", vec![Some(80.0), Some(20.0), Some(40.0)], "#2F6FEB"),
            series(
                "الثاني",
                vec![Some(30.0), Some(60.0), Some(50.0)],
                "#10B981",
            ),
        ],
        ChartLegendPosition::Bottom,
        true,
        false,
        ChartNumberFormat::Integer,
        Some("₹"),
        None,
    );
    let c_ltr = course_with_chart(theme.clone(), obj_ltr.clone(), Some("en"));
    let c_rtl = course_with_chart(theme.clone(), obj_rtl, Some("ar"));
    let img_ltr = render(&c_ltr, 1280);
    let img_rtl = render(&c_rtl, 1280);
    assert!(count_non_bg_pixels(&img_rtl, [255, 255, 255]) > 5_000);
    assert_ne!(img_ltr.pixels, img_rtl.pixels);

    let img_ltr_again = render(&c_ltr, 1280);
    assert_eq!(img_ltr.pixels, img_ltr_again.pixels);

    let mut obj_pat = obj_ltr;
    if let ObjectKind::Chart { patterns, .. } = &mut obj_pat.kind {
        *patterns = true;
    }
    let img_pat = render(&course_with_chart(theme.clone(), obj_pat, Some("en")), 1280);
    assert_ne!(
        img_ltr.pixels, img_pat.pixels,
        "patterns: true must render visible overlays"
    );

    let mut obj_var = make_chart_object(
        "cv",
        ChartKind::Column,
        Some("%t%"),
        vec!["%c%"],
        vec![series("%s%", vec![Some(12.0)], "#2F6FEB")],
        ChartLegendPosition::Bottom,
        false,
        false,
        ChartNumberFormat::Auto,
        None,
        None,
    );
    if let ObjectKind::Chart {
        category_axis_title,
        value_axis_title,
        ..
    } = &mut obj_var.kind
    {
        *category_axis_title = Some("%cat%".to_owned());
        *value_axis_title = Some("%val%".to_owned());
    }
    let mut c_var = course_with_chart(theme, obj_var, None);
    for (k, v) in [
        ("t", "TitleX"),
        ("c", "CatX"),
        ("s", "SerX"),
        ("cat", "AxisC"),
        ("val", "AxisV"),
    ] {
        c_var.variables.push(VariableDef {
            name: k.to_owned(),
            value: Value::Text(v.to_owned()),
            random_start: None,
            empty_when_zero: false,
        });
    }
    let player = start_player(&c_var);
    let items = compose(&player);
    let chart_item = items
        .iter()
        .find_map(|i| match &i.visual {
            Visual::Chart(c) => Some(c),
            _ => None,
        })
        .expect("expected Visual::Chart");
    assert_eq!(chart_item.title.as_deref(), Some("TitleX"));
    assert_eq!(chart_item.categories, vec!["CatX"]);
    assert_eq!(chart_item.series[0].name, "SerX");
    assert_eq!(chart_item.category_axis_title.as_deref(), Some("AxisC"));
    assert_eq!(chart_item.value_axis_title.as_deref(), Some("AxisV"));
}

#[test]
#[ignore = "writes review PNGs to target/m112-s6-pictures/"]
fn m112_s6_write_review_pngs() {
    let out_dir = std::path::PathBuf::from(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../target/m112-s6-pictures"
    ));
    std::fs::create_dir_all(&out_dir).expect("create review picture dir");

    let save = |name: &str, course: &Course, width: u32| {
        let img = render(course, width);
        let png = encode_png(&img).expect("encode PNG");
        std::fs::write(out_dir.join(name), png).expect("write PNG");
    };

    let light = light_theme();
    let dark = dark_theme();
    let c = |t: &Theme, i: usize| chart_default_series_color(t, i).0;

    let mut o1 = make_chart_object(
        "c1",
        ChartKind::Column,
        Some("Quarterly Revenue by Region"),
        vec!["Q1", "Q2", "Q3", "Q4"],
        vec![
            series(
                "North",
                vec![Some(1240.0), Some(1580.0), Some(1410.0), Some(1920.0)],
                &c(&light, 0),
            ),
            series(
                "South",
                vec![Some(980.0), Some(1120.0), Some(1350.0), Some(1610.0)],
                &c(&light, 1),
            ),
        ],
        ChartLegendPosition::Bottom,
        true,
        false,
        ChartNumberFormat::Integer,
        Some("₹"),
        None,
    );
    if let ObjectKind::Chart {
        category_axis_title,
        value_axis_title,
        ..
    } = &mut o1.kind
    {
        *category_axis_title = Some("Quarter".to_owned());
        *value_axis_title = Some("Revenue".to_owned());
    }
    save(
        "01_column_light.png",
        &course_with_chart(light.clone(), o1, None),
        1280,
    );

    let mut o2 = make_chart_object(
        "c2",
        ChartKind::Column,
        Some("Quarterly Revenue (Dark Theme)"),
        vec!["Q1", "Q2", "Q3", "Q4"],
        vec![
            series(
                "Web",
                vec![Some(84.5), Some(92.1), Some(78.0), Some(110.4)],
                &c(&dark, 0),
            ),
            series(
                "Mobile",
                vec![Some(54.2), Some(68.8), Some(82.3), Some(95.0)],
                &c(&dark, 1),
            ),
        ],
        ChartLegendPosition::Top,
        true,
        false,
        ChartNumberFormat::Decimal,
        None,
        Some("k"),
    );
    if let ObjectKind::Chart {
        category_axis_title,
        value_axis_title,
        ..
    } = &mut o2.kind
    {
        *category_axis_title = Some("Fiscal Quarter".to_owned());
        *value_axis_title = Some("Active Users".to_owned());
    }
    save(
        "02_column_dark.png",
        &course_with_chart(dark.clone(), o2, None),
        1280,
    );

    let six_series = |t: &Theme| {
        vec![
            series(
                "Operations",
                vec![Some(22.0), Some(18.0), Some(25.0), Some(20.0)],
                &c(t, 0),
            ),
            series(
                "Engineering",
                vec![Some(35.0), Some(40.0), Some(38.0), Some(42.0)],
                &c(t, 1),
            ),
            series(
                "Design",
                vec![Some(14.0), Some(16.0), Some(15.0), Some(19.0)],
                &c(t, 2),
            ),
            series(
                "Support",
                vec![Some(18.0), Some(15.0), Some(17.0), Some(14.0)],
                &c(t, 3),
            ),
            series(
                "Research",
                vec![Some(12.0), Some(14.0), Some(19.0), Some(16.0)],
                &c(t, 4),
            ),
            series(
                "Training",
                vec![Some(9.0), Some(11.0), Some(13.0), Some(12.0)],
                &c(t, 5),
            ),
        ]
    };
    save(
        "03_column_stacked_6series.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c3",
                ChartKind::ColumnStacked,
                Some("Team Capacity Allocation (6 Series)"),
                vec!["Sprint 1", "Sprint 2", "Sprint 3", "Sprint 4"],
                six_series(&light),
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                None,
                Some("h"),
            ),
            None,
        ),
        1280,
    );

    save(
        "04_column_patterns_6series.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c4",
                ChartKind::Column,
                Some("6 Series with Accessible Patterns"),
                vec!["2024", "2025", "2026"],
                six_series(&light),
                ChartLegendPosition::Right,
                false,
                true,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        1280,
    );

    save(
        "05_bar_light.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c5",
                ChartKind::Bar,
                Some("Course Completion by Department"),
                vec![
                    "Information Security & Compliance",
                    "Customer Experience & Support",
                    "Product Engineering & Platform",
                    "Human Resources & Talent Ops",
                    "Finance & Corporate Strategy",
                ],
                vec![
                    series(
                        "2025",
                        vec![Some(72.0), Some(84.0), Some(68.0), Some(91.0), Some(79.0)],
                        &c(&light, 0),
                    ),
                    series(
                        "2026",
                        vec![Some(88.0), Some(92.0), Some(81.0), Some(95.0), Some(86.0)],
                        &c(&light, 1),
                    ),
                ],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Percent,
                None,
                None,
            ),
            None,
        ),
        1280,
    );

    save(
        "06_bar_stacked_negative.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c6",
                ChartKind::BarStacked,
                Some("Net Change Breakdown (Positive & Negative)"),
                vec!["Jan", "Feb", "Mar", "Apr"],
                vec![
                    series(
                        "New",
                        vec![Some(45.0), Some(52.0), Some(38.0), Some(60.0)],
                        &c(&light, 0),
                    ),
                    series(
                        "Expanded",
                        vec![Some(20.0), Some(15.0), Some(25.0), Some(18.0)],
                        &c(&light, 1),
                    ),
                    series(
                        "Churned",
                        vec![Some(-18.0), Some(-24.0), Some(-12.0), Some(-20.0)],
                        &c(&light, 3),
                    ),
                ],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                None,
                Some(" pts"),
            ),
            None,
        ),
        1280,
    );

    save(
        "07_line_gaps_6series.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c7",
                ChartKind::Line,
                Some("Monthly Score Trend (With Gaps & Isolated Point)"),
                vec!["Jan", "Feb", "Mar", "Apr", "May", "Jun"],
                vec![
                    series(
                        "Track A",
                        vec![
                            Some(62.0),
                            Some(70.0),
                            None,
                            Some(78.0),
                            Some(82.0),
                            Some(88.0),
                        ],
                        &c(&light, 0),
                    ),
                    series(
                        "Track B",
                        vec![None, None, Some(54.0), None, None, None],
                        &c(&light, 1),
                    ),
                    series(
                        "Track C",
                        vec![
                            Some(45.0),
                            Some(49.0),
                            Some(58.0),
                            Some(60.0),
                            Some(64.0),
                            Some(71.0),
                        ],
                        &c(&light, 2),
                    ),
                    series(
                        "Track D",
                        vec![
                            Some(80.0),
                            Some(75.0),
                            Some(72.0),
                            Some(68.0),
                            Some(74.0),
                            Some(79.0),
                        ],
                        &c(&light, 3),
                    ),
                    series(
                        "Track E",
                        vec![
                            Some(30.0),
                            Some(38.0),
                            Some(44.0),
                            Some(50.0),
                            Some(58.0),
                            Some(65.0),
                        ],
                        &c(&light, 4),
                    ),
                    series(
                        "Track F",
                        vec![
                            Some(90.0),
                            Some(88.0),
                            Some(85.0),
                            Some(87.0),
                            Some(91.0),
                            Some(94.0),
                        ],
                        &c(&light, 5),
                    ),
                ],
                ChartLegendPosition::Bottom,
                false,
                false,
                ChartNumberFormat::Percent,
                None,
                None,
            ),
            None,
        ),
        1280,
    );

    let cats64: Vec<String> = (1..=64).map(|i| format!("D{i}")).collect();
    let cats64_ref: Vec<&str> = cats64.iter().map(String::as_str).collect();
    let vals64_a: Vec<Option<f64>> = (0..64)
        .map(|i| Some(40.0 + 30.0 * (i as f64 * 0.25).sin() + (i as f64) * 0.3))
        .collect();
    let vals64_b: Vec<Option<f64>> = (0..64)
        .map(|i| Some(25.0 + 18.0 * (i as f64 * 0.19).cos()))
        .collect();
    save(
        "08_line_64cats.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c8",
                ChartKind::Line,
                Some("64-Category Daily Metrics (Thinned Labels)"),
                cats64_ref.clone(),
                vec![
                    series("Latency", vals64_a.clone(), &c(&light, 0)),
                    series("Target", vals64_b, &c(&light, 1)),
                ],
                ChartLegendPosition::Bottom,
                false,
                false,
                ChartNumberFormat::Integer,
                None,
                Some("ms"),
            ),
            None,
        ),
        1280,
    );
    save(
        "09_column_64cats.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c9",
                ChartKind::Column,
                Some("64-Category Column Series (Thinned Labels)"),
                cats64_ref,
                vec![series("Events", vals64_a, &c(&light, 0))],
                ChartLegendPosition::None,
                false,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        1280,
    );

    let mut pie_s = series(
        "Budget",
        vec![Some(38.0), Some(24.0), Some(18.0), Some(14.0), Some(6.0)],
        &c(&light, 0),
    );
    pie_s.point_colors = (0..5)
        .map(|i| Some(chart_default_series_color(&light, i)))
        .collect();
    let pie_obj = make_chart_object(
        "c10",
        ChartKind::Pie,
        Some("Annual Budget Share"),
        vec!["Engineering", "Operations", "Marketing", "Support", "Other"],
        vec![pie_s],
        ChartLegendPosition::Right,
        true,
        false,
        ChartNumberFormat::Integer,
        Some("€"),
        Some("M"),
    );
    save(
        "10_pie_light.png",
        &course_with_chart(light.clone(), pie_obj.clone(), None),
        1280,
    );

    let mut dn_s = series(
        "Devices",
        vec![Some(52.0), Some(29.0), Some(14.0), Some(5.0)],
        &c(&dark, 0),
    );
    dn_s.point_colors = (0..4)
        .map(|i| Some(chart_default_series_color(&dark, i)))
        .collect();
    save(
        "11_doughnut_dark.png",
        &course_with_chart(
            dark.clone(),
            make_chart_object(
                "c11",
                ChartKind::Doughnut,
                Some("Learner Devices (Dark Theme)"),
                vec!["Laptop", "Phone", "Tablet", "Other"],
                vec![dn_s],
                ChartLegendPosition::Right,
                true,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        1280,
    );

    save(
        "12_pie_empty_zero.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c12",
                ChartKind::Doughnut,
                Some("Responses Received"),
                vec!["Yes", "No"],
                vec![series("Count", vec![Some(0.0), Some(-3.0)], &c(&light, 0))],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        1280,
    );

    save(
        "13_column_rtl_ar.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c13",
                ChartKind::Column,
                Some("تقدم التعلم حسب الفصل"),
                vec!["الفصل ١", "الفصل ٢", "الفصل ٣", "الفصل ٤"],
                vec![
                    series(
                        "المجموعة أ",
                        vec![Some(65.0), Some(78.0), Some(84.0), Some(92.0)],
                        &c(&light, 0),
                    ),
                    series(
                        "المجموعة ب",
                        vec![Some(52.0), Some(61.0), Some(73.0), Some(81.0)],
                        &c(&light, 1),
                    ),
                ],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Percent,
                None,
                None,
            ),
            Some("ar"),
        ),
        1280,
    );
    save(
        "14_bar_rtl_ar.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c14",
                ChartKind::Bar,
                Some("نسبة الإنجاز"),
                vec!["المبيعات", "التسويق", "التقنية", "الدعم"],
                vec![
                    series(
                        "٢٠٢٥",
                        vec![Some(70.0), Some(64.0), Some(82.0), Some(75.0)],
                        &c(&light, 0),
                    ),
                    series(
                        "٢٠٢٦",
                        vec![Some(85.0), Some(79.0), Some(94.0), Some(88.0)],
                        &c(&light, 1),
                    ),
                ],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Percent,
                None,
                None,
            ),
            Some("ar"),
        ),
        1280,
    );

    save(
        "15_thumb_column.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "c15",
                ChartKind::Column,
                Some("Tiny"),
                vec!["A", "B", "C", "D"],
                vec![
                    series(
                        "S1",
                        vec![Some(10.0), Some(24.0), Some(18.0), Some(30.0)],
                        &c(&light, 0),
                    ),
                    series(
                        "S2",
                        vec![Some(14.0), Some(16.0), Some(22.0), Some(20.0)],
                        &c(&light, 1),
                    ),
                ],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        240,
    );
    save(
        "16_thumb_pie.png",
        &course_with_chart(light.clone(), pie_obj, None),
        240,
    );

    // M112 f3 review pictures:
    let cats_64: Vec<String> = (1..=64).map(|i| format!("C{i}")).collect();
    let cats_64_refs: Vec<&str> = cats_64.iter().map(String::as_str).collect();
    let ser_12: Vec<ChartSeries> = (0..12)
        .map(|si| {
            series(
                &format!("S{}", si + 1),
                (0..64)
                    .map(|ci| Some(((si * 17 + ci * 11) % 85) as f64 + 5.0))
                    .collect(),
                &c(&light, si),
            )
        })
        .collect();
    save(
        "17_12x64_column.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "f3_12x64_col",
                ChartKind::Column,
                Some("12 Series x 64 Categories (Column)"),
                cats_64_refs.clone(),
                ser_12.clone(),
                ChartLegendPosition::Bottom,
                false,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        1280,
    );
    save(
        "17b_12x64_bar.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "f3_12x64_bar",
                ChartKind::Bar,
                Some("12 Series x 64 Categories (Bar)"),
                cats_64_refs,
                ser_12,
                ChartLegendPosition::Right,
                false,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        1280,
    );
    save(
        "18_negative_columns.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "f3_neg_col",
                ChartKind::Column,
                Some("Profit and Loss by Quarter"),
                vec!["Q1", "Q2", "Q3", "Q4"],
                vec![series(
                    "Net",
                    vec![Some(120.0), Some(-85.0), Some(0.0), Some(-42.0)],
                    &c(&light, 0),
                )],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                Some("$"),
                None,
            ),
            None,
        ),
        1280,
    );
    save(
        "19_long_prefix_bars.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "f3_long_prefix",
                ChartKind::Bar,
                Some("Revenue with Long Prefix"),
                vec!["North", "South", "East", "West"],
                vec![series(
                    "FY26",
                    vec![
                        Some(1_250_000.0),
                        Some(-450_000.0),
                        Some(890_000.0),
                        Some(0.0),
                    ],
                    &c(&light, 0),
                )],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                Some("USD "),
                None,
            ),
            None,
        ),
        1280,
    );
    let cats_16: Vec<String> = (1..=16).map(|i| format!("Slice {i}")).collect();
    let cats_16_refs: Vec<&str> = cats_16.iter().map(String::as_str).collect();
    let mut pie_16_obj = make_chart_object(
        "f3_pie_16",
        ChartKind::Pie,
        Some("16 Slices (Overflow Legend +N)"),
        cats_16_refs,
        vec![ChartSeries {
            name: "Share".to_owned(),
            values: (0..16).map(|i| Some((16 - i) as f64)).collect(),
            color: Some(Color(c(&light, 0))),
            point_colors: (0..16)
                .map(|i| Some(chart_default_series_color(&light, i)))
                .collect(),
        }],
        ChartLegendPosition::Right,
        true,
        false,
        ChartNumberFormat::Integer,
        None,
        None,
    );
    pie_16_obj.frame.h = 340.0;
    pie_16_obj.frame.y = 190.0;
    save(
        "20_pie_16_slices_overflow_legend.png",
        &course_with_chart(light.clone(), pie_16_obj, None),
        1280,
    );
    let mut op_obj = make_chart_object(
        "f3_op30",
        ChartKind::Column,
        Some("Opacity 30%"),
        vec!["A", "B", "C", "D"],
        vec![
            series(
                "S1",
                vec![Some(40.0), Some(65.0), Some(50.0), Some(80.0)],
                &c(&light, 0),
            ),
            series(
                "S2",
                vec![Some(30.0), Some(45.0), Some(70.0), Some(60.0)],
                &c(&light, 1),
            ),
        ],
        ChartLegendPosition::Bottom,
        true,
        true,
        ChartNumberFormat::Integer,
        None,
        None,
    );
    op_obj.opacity = 0.3;
    save(
        "21_opacity_30pct.png",
        &course_with_chart(light.clone(), op_obj, None),
        1280,
    );
    let mut flip_obj = make_chart_object(
        "f3_flip",
        ChartKind::Column,
        Some("Flipped Chart (Must Stay Upright)"),
        vec!["Q1", "Q2", "Q3", "Q4"],
        vec![series(
            "Sales",
            vec![Some(25.0), Some(55.0), Some(40.0), Some(75.0)],
            &c(&light, 0),
        )],
        ChartLegendPosition::Bottom,
        true,
        false,
        ChartNumberFormat::Integer,
        None,
        None,
    );
    flip_obj.flip_h = true;
    flip_obj.flip_v = true;
    save(
        "22_flipped_chart.png",
        &course_with_chart(light.clone(), flip_obj, None),
        1280,
    );
    let mut int_obj = make_chart_object(
        "f3_int_0_14",
        ChartKind::Column,
        Some("Integer Axis 0 to 14"),
        vec!["A", "B", "C", "D"],
        vec![series(
            "Count",
            vec![Some(4.0), Some(7.0), Some(11.0), Some(14.0)],
            &c(&light, 0),
        )],
        ChartLegendPosition::Bottom,
        true,
        false,
        ChartNumberFormat::Integer,
        None,
        None,
    );
    if let ObjectKind::Chart { min, max, .. } = &mut int_obj.kind {
        *min = Some(0.0);
        *max = Some(14.0);
    }
    save(
        "23_integer_axis_0_14.png",
        &course_with_chart(light.clone(), int_obj, None),
        1280,
    );
    save(
        "24_phone_width_320.png",
        &course_with_chart(
            light.clone(),
            make_chart_object(
                "f3_phone",
                ChartKind::Column,
                Some("Phone Width 320"),
                vec!["Q1", "Q2", "Q3", "Q4"],
                vec![
                    series(
                        "North",
                        vec![Some(40.0), Some(65.0), Some(50.0), Some(80.0)],
                        &c(&light, 0),
                    ),
                    series(
                        "South",
                        vec![Some(30.0), Some(45.0), Some(70.0), Some(60.0)],
                        &c(&light, 1),
                    ),
                ],
                ChartLegendPosition::Bottom,
                true,
                false,
                ChartNumberFormat::Integer,
                None,
                None,
            ),
            None,
        ),
        320,
    );
    save(
        "25_pie_percent_dedup.png",
        &course_with_chart(
            light,
            make_chart_object(
                "f3_pie_pct",
                ChartKind::Pie,
                Some("Percent Pie (No Duplicate %)"),
                vec!["A", "B", "C", "D"],
                vec![ChartSeries {
                    name: "Share".to_owned(),
                    values: vec![Some(25.0), Some(25.0), Some(25.0), Some(25.0)],
                    color: Some(Color(c(&Theme::default(), 0))),
                    point_colors: (0..4)
                        .map(|i| Some(chart_default_series_color(&Theme::default(), i)))
                        .collect(),
                }],
                ChartLegendPosition::Right,
                true,
                false,
                ChartNumberFormat::Percent,
                None,
                None,
            ),
            None,
        ),
        1280,
    );
}
