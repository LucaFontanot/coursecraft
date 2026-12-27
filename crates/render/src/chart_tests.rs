//! Charts as drawn on a slide.

use coursecraft_course::Course;

use crate::media::{MediaFetch, MediaSource};
use crate::offscreen::{RenderMode, RenderOptions, RgbaImage, render_slide_rgba};

struct NoMedia;

impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn course(kind: serde_json::Value) -> Course {
    let json = serde_json::json!({
        "schema_version": 1, "id": "ch", "title": "Charts",
        "slide_size": { "w": 640, "h": 360 },
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [{
            "id": "slide1", "title": "Slide", "background": "#FFFFFF", "duration_ms": 3000,
            "objects": [{
                "id": "chart1",
                "kind": kind,
                "frame": { "x": 20.0, "y": 20.0, "w": 600.0, "h": 320.0 }
            }]
        }] }]
    });
    Course::from_json(&json.to_string()).expect("valid course")
}

fn chart(kind: &str) -> serde_json::Value {
    serde_json::json!({
        "type": "chart", "chart_kind": kind, "title": "Visits",
        "categories": ["North", "South", "East"],
        "series": [
            { "name": "Before", "values": [3, 5, null], "color": "#C02020" },
            { "name": "After", "values": [4, -2, 6], "color": "#2020C0" }
        ],
        "show_values": true
    })
}

fn render(course: &Course) -> RgbaImage {
    let opts = RenderOptions {
        width: 640,
        mode: RenderMode::Player,
        layers: Vec::new(),
        at_ms: Some(1000),
    };
    render_slide_rgba(course, "slide1", &opts, &NoMedia).expect("render")
}

/// How many pixels are close to `rgb`.
fn count(img: &RgbaImage, rgb: [u8; 3]) -> usize {
    img.pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|px| (0..3).all(|i| px[i].abs_diff(rgb[i]) < 12))
        .count()
}

#[test]
fn every_series_is_drawn_in_its_colour() {
    for kind in ["column", "bar", "line"] {
        let img = render(&course(chart(kind)));
        let (red, blue) = (
            count(&img, [0xC0, 0x20, 0x20]),
            count(&img, [0x20, 0x20, 0xC0]),
        );
        assert!(red > 100 && blue > 100, "{kind}: {red} and {blue} pixels");
    }
}

#[test]
fn a_pie_colours_its_slices_by_their_size() {
    let course = course(serde_json::json!({
        "type": "chart", "chart_kind": "pie",
        "categories": ["One", "Two"],
        "series": [{ "name": "Share", "values": [25, 75],
            "color": "#C02020", "point_colors": ["#C02020", "#2020C0"] }],
        "legend": "none"
    }));
    let img = render(&course);
    let [small, large] = [[0xC0, 0x20, 0x20], [0x20, 0x20, 0xC0]].map(|rgb| count(&img, rgb));
    #[allow(clippy::cast_precision_loss)]
    let ratio = large as f32 / small.max(1) as f32;
    assert!((2.6..3.4).contains(&ratio), "{small} and {large} pixels");
}

#[test]
fn an_empty_chart_draws_without_data() {
    for kind in ["column", "bar", "line", "pie"] {
        let course = course(serde_json::json!({
            "type": "chart", "chart_kind": kind, "categories": [], "series": []
        }));
        // Validation keeps it out of the player; the canvas still shows it.
        let opts = RenderOptions {
            width: 640,
            mode: RenderMode::Authoring,
            layers: Vec::new(),
            at_ms: None,
        };
        let img = render_slide_rgba(&course, "slide1", &opts, &NoMedia).expect("render");
        assert!(!img.pixels.is_empty());
    }
}

/// The colours a chart without colours of its own is drawn with, after `edit`.
fn automatic(kind: &str, edit: impl Fn(&mut Course)) -> Vec<coursecraft_course::Color> {
    let mut course = course(serde_json::json!({
        "type": "chart", "chart_kind": kind, "categories": ["One", "Two", "Three"],
        "series": [
            { "name": "A", "values": [3, 5, 4] },
            { "name": "B", "values": [4, 2, 6] },
            { "name": "C", "values": [1, 2, 3] }
        ]
    }));
    edit(&mut course);
    let slide = course.slide("slide1").expect("slide").clone();
    let object = &slide.objects[0];
    let colors = crate::chart_drawn_colors(&course, &slide, &object.kind);
    // What the editor is told is what the canvas and the player draw.
    let player = coursecraft_logic::Player::new(&course).expect("player");
    for items in [
        crate::compose_authoring(&course, &slide, None),
        crate::compose(&player),
    ] {
        let chart = items
            .iter()
            .find_map(|item| match &item.visual {
                crate::Visual::Chart(chart) => Some(chart),
                _ => None,
            })
            .expect("chart");
        let drawn: Vec<egui::Color32> = if chart.chart_kind.is_pie_like() {
            chart.series[0].point_colors.clone()
        } else {
            chart.series.iter().map(|one| one.color).collect()
        };
        let told: Vec<_> = colors.iter().filter_map(crate::parse_color).collect();
        assert_eq!(drawn, told, "{kind}");
    }
    colors
}

fn contrast(color: &coursecraft_course::Color, ground: &str) -> f64 {
    let rgba = |hex: &str| {
        coursecraft_course::parse_color(&coursecraft_course::Color(hex.to_owned())).expect("colour")
    };
    coursecraft_course::contrast_ratio(rgba(&color.0), rgba(ground))
}

#[test]
fn automatic_colours_stand_out_from_what_is_behind_the_chart() {
    let set = |json: serde_json::Value| {
        move |course: &mut Course| {
            let slide = &mut course.scenes[0].slides[0];
            if let Some(color) = json.get("slide").and_then(|c| c.as_str()) {
                slide.background = Some(coursecraft_course::Color(color.to_owned()));
            }
            if let coursecraft_course::ObjectKind::Chart { background, .. } =
                &mut slide.objects[0].kind
            {
                *background = json
                    .get("chart")
                    .and_then(|c| c.as_str())
                    .map(|c| coursecraft_course::Color(c.to_owned()));
            }
        }
    };
    for kind in ["column", "line", "pie", "doughnut"] {
        for (scene, ground) in [
            (serde_json::json!({}), "#FFFFFF"),
            (serde_json::json!({ "slide": "#101418" }), "#101418"),
            (serde_json::json!({ "slide": "#2F6FEB" }), "#2F6FEB"),
            (
                serde_json::json!({ "slide": "#101418", "chart": "#FFFFFF" }),
                "#FFFFFF",
            ),
            // Almost clear: the slide shows through.
            (
                serde_json::json!({ "slide": "#101418", "chart": "#FFFFFF20" }),
                "#101418",
            ),
        ] {
            let colors = automatic(kind, set(scene.clone()));
            assert_eq!(colors.len(), 3);
            for color in &colors {
                assert!(
                    contrast(color, ground) >= 2.95,
                    "{kind} {scene}: {colors:?}"
                );
            }
        }
    }
}

#[test]
fn automatic_colours_follow_a_change_of_theme() {
    let before = automatic("column", |_| {});
    let after = automatic("column", |course| {
        course.theme.accent = coursecraft_course::Color("#B00020".to_owned());
    });
    assert_eq!(after[0].0, "#B00020");
    assert_ne!(before[0], after[0]);
}

/// The texts painted for the chart of a course.
fn painted(course: &Course) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|one| walk(one, out)),
            _ => {}
        }
    }
    let slide = &course.scenes[0].slides[0];
    let items = crate::compose_authoring(course, slide, None);
    let ctx = egui::Context::default();
    crate::font::install_course_fonts(&ctx, course, &NoMedia);
    let mut out = Vec::new();
    for _ in 0..3 {
        out.clear();
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let whole = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(640.0, 360.0));
            let at = crate::SlideTransform::fit(whole, course.slide_size).expect("fit");
            crate::paint(
                ui.painter(),
                &at,
                &items,
                crate::Highlight::default(),
                None,
                Some(&course.theme),
                None,
            );
        });
        for clipped in &output.shapes {
            walk(&clipped.shape, &mut out);
        }
        output.drop_without_applying_deltas();
    }
    out
}

fn pie(more: serde_json::Value) -> Course {
    let mut kind = serde_json::json!({
        "type": "chart", "chart_kind": "pie", "categories": ["One", "Two"], "legend": "none",
        "series": [{ "name": "Share", "values": [1.5, 2.5] }]
    });
    if let (Some(kind), serde_json::Value::Object(more)) = (kind.as_object_mut(), more) {
        kind.extend(more);
    }
    course(kind)
}

#[test]
fn the_slices_say_what_the_author_chose() {
    for (more, wanted) in [
        // As in earlier releases.
        (serde_json::json!({}), vec!["37.5%", "62.5%"]),
        (
            serde_json::json!({ "show_values": true }),
            vec!["1.5", "37.5%", "2.5", "62.5%"],
        ),
        (serde_json::json!({ "slice_labels": "none" }), vec![]),
        (
            serde_json::json!({ "show_values": true, "slice_labels": "value" }),
            vec!["1.5", "2.5"],
        ),
    ] {
        assert_eq!(painted(&pie(more.clone())), wanted, "{more}");
    }
}

#[test]
fn a_chart_is_drawn_with_the_numbers_of_the_slides() {
    let mut course = pie(serde_json::json!({ "show_values": true }));
    course.language = Some("it".to_owned());
    assert_eq!(painted(&course), ["1,5", "37,5%", "2,5", "62,5%"]);
    course.shown = Some(coursecraft_course::ShownLanguage {
        tag: "en".to_owned(),
        slides: "en".to_owned(),
        captions: "en".to_owned(),
    });
    assert_eq!(painted(&course), ["1.5", "37.5%", "2.5", "62.5%"]);
}

#[test]
fn bold_and_italic_change_the_letters() {
    let look = |more: serde_json::Value| {
        let mut kind = chart("column");
        if let (Some(kind), serde_json::Value::Object(more)) = (kind.as_object_mut(), more) {
            kind.extend(more);
        }
        render(&course(kind)).pixels
    };
    let plain = look(serde_json::json!({}));
    let bold = look(serde_json::json!({ "bold": true }));
    let italic = look(serde_json::json!({ "italic": true }));
    assert!(plain != bold && plain != italic && bold != italic);
}

/// How many names of `Slice 1`, `Slice 2`… are painted whole, and the text that counts the
/// rest.
fn legend_of(count: usize, legend: &str, language: &str) -> (usize, Option<String>) {
    let mut course = pie(serde_json::json!({
        "legend": legend, "slice_labels": "none",
        "categories": (1..=count).map(|i| format!("Slice {i}")).collect::<Vec<_>>(),
        "series": [{ "name": "Share", "values": vec![1.0; count] }]
    }));
    course.language = Some(language.to_owned());
    let texts = painted(&course);
    let whole = |text: &&String| {
        text.strip_prefix("Slice ")
            .is_some_and(|number| number.parse::<usize>().is_ok())
    };
    let names = texts.iter().filter(whole).count();
    (names, texts.into_iter().find(|text| text.starts_with('+')))
}

#[test]
fn a_long_legend_shrinks_takes_columns_and_then_counts_the_rest() {
    for language in ["en", "ar"] {
        for legend in ["left", "right"] {
            for count in [5, 16, 30, 50] {
                assert_eq!(
                    legend_of(count, legend, language),
                    (count, None),
                    "{legend}"
                );
            }
        }
        assert_eq!(legend_of(24, "bottom", language), (24, None));
        for legend in ["left", "right", "top", "bottom"] {
            let (shown, rest) = legend_of(100, legend, language);
            assert!(shown > 10 && shown < 100, "{legend} {shown}");
            assert_eq!(rest, Some(format!("+{}", 100 - shown)), "{legend}");
        }
    }
}

#[test]
fn a_small_chart_shows_names_whole_before_it_makes_them_large() {
    let mut course = pie(serde_json::json!({
        "title": "Fifty", "legend": "right", "slice_labels": "none",
        "categories": (1..=50).map(|i| format!("Slice {i}")).collect::<Vec<_>>(),
        "series": [{ "name": "Share", "values": vec![1.0; 50] }]
    }));
    let frame = &mut course.scenes[0].slides[0].objects[0].frame;
    (frame.w, frame.h) = (400.0, 330.0);
    let texts = painted(&course);
    for index in 1..=50 {
        let name = format!("Slice {index}");
        assert!(texts.contains(&name), "{name}: {texts:?}");
    }
}
