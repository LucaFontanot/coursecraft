//! Charts as drawn on a slide.

use coursecraft_course::Course;

use crate::compose::{Visual, compose_object_with_theme};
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
        "type": "chart", "chart": kind, "title": "Visits",
        "categories": ["North", "South", "East"],
        "series": [
            { "name": "Before", "values": [3, 5, null], "color": "#C02020" },
            { "name": "After", "values": [4, -2, 6], "color": "#2020C0" }
        ],
        "labels": "value"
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
fn a_pie_takes_theme_colours_by_the_size_of_its_slices() {
    let course = course(serde_json::json!({
        "type": "chart", "chart": "pie",
        "categories": ["One", "Two"],
        "series": [{ "name": "Share", "values": [25, 75] }],
        "legend": "none"
    }));
    let object = &course.scenes[0].slides[0].objects[0];
    let item = compose_object_with_theme(object, "normal", Some(&course.theme)).expect("item");
    let Visual::Chart(resolved) = item.visual else {
        panic!("chart");
    };
    assert_eq!(resolved.colors.len(), 2);
    let img = render(&course);
    let [small, large] =
        [0, 1].map(|i| count(&img, [0, 1, 2].map(|c| resolved.colors[i].to_array()[c])));
    #[allow(clippy::cast_precision_loss)]
    let ratio = large as f32 / small.max(1) as f32;
    assert!((2.6..3.4).contains(&ratio), "{small} and {large} pixels");
}

#[test]
fn an_empty_chart_draws_without_data() {
    for kind in ["column", "bar", "line", "pie"] {
        let course = course(serde_json::json!({ "type": "chart", "chart": kind }));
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
