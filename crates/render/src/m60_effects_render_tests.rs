//! The M60 effects in drawn pixels.

use coursecraft_course::Course;
use serde_json::{Value, json};

use crate::media::{MediaFetch, MediaSource};
use crate::offscreen::{RenderMode, RenderOptions, RgbaImage, render_slide_rgba};

struct NoMedia;

impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

/// A slide with one object at x 100..300, y 100..200; `extra` is merged into the object.
fn course(kind: Value, extra: Value) -> Course {
    let mut object = json!({
        "id": "obj", "kind": kind, "frame": { "x": 100, "y": 100, "w": 200, "h": 100 }
    });
    if let Some(map) = extra.as_object() {
        for (key, value) in map {
            object[key] = value.clone();
        }
    }
    let json = json!({
        "schema_version": 1, "id": "m60", "title": "Effects",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [{
            "id": "slide1", "title": "Slide", "background": "#FFFFFF", "duration_ms": 3000,
            "objects": [object]
        }] }]
    });
    Course::from_json(&json.to_string()).expect("valid course")
}

fn render(c: &Course) -> RgbaImage {
    let opts = RenderOptions {
        width: 1280,
        mode: RenderMode::Player,
        layers: Vec::new(),
        at_ms: Some(1000),
    };
    render_slide_rgba(c, "slide1", &opts, &NoMedia).expect("render")
}

fn px(img: &RgbaImage, x: u32, y: u32) -> [u8; 3] {
    let i = ((y * img.width + x) * 4) as usize;
    [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2]]
}

fn yellow(shape: &str) -> Value {
    json!({ "type": "shape", "shape": shape, "fill": "#FFFF00" })
}

#[test]
fn an_inner_shadow_darkens_the_inside_edge_only() {
    for kind in [
        yellow("rectangle"),
        yellow("ellipse"),
        json!({ "type": "button", "label": "", "fill": "#FFFF00" }),
    ] {
        let img = render(&course(
            kind.clone(),
            json!({ "shadow": { "color": "#000000", "blur": 20, "inner": true } }),
        ));
        assert!(px(&img, 104, 150)[0] < 150, "dark at the edge: {kind}");
        assert!(px(&img, 200, 150)[0] > 245, "clear in the middle: {kind}");
        assert_eq!(
            px(&img, 94, 150),
            [255, 255, 255],
            "nothing outside: {kind}"
        );
    }
}

#[test]
fn a_hard_inner_shadow_follows_its_offset() {
    let img = render(&course(
        yellow("rectangle"),
        json!({ "shadow": { "color": "#000000", "offset_x": 20, "offset_y": 0, "inner": true } }),
    ));
    assert!(px(&img, 110, 150)[0] < 20, "the left strip is covered");
    assert!(px(&img, 126, 150)[0] > 240, "past the offset it is not");
    assert!(px(&img, 295, 150)[0] > 240, "nor on the far side");
}

#[test]
fn every_drop_shadow_is_drawn_with_the_first_on_top() {
    let img = render(&course(
        yellow("rectangle"),
        json!({ "shadow": {
            "color": "#FF0000", "offset_x": 20, "offset_y": 0,
            "more": [{ "color": "#0000FF", "offset_x": 40, "offset_y": 0 }]
        } }),
    ));
    assert_eq!(px(&img, 200, 150), [255, 255, 0], "the shape covers both");
    assert_eq!(
        px(&img, 310, 150),
        [255, 0, 0],
        "the first is over the second"
    );
    assert_eq!(
        px(&img, 330, 150),
        [0, 0, 255],
        "the second reaches further"
    );
}

#[test]
fn hostile_inner_shadows_draw_without_panicking() {
    for (w, h, blur, offset) in [(1, 1, 100, 200), (4000, 3, 100, -200), (200, 100, 0, 0)] {
        let img = render(&course(
            yellow("star"),
            json!({
                "frame": { "x": 100, "y": 100, "w": w, "h": h },
                "shadow": { "color": "#000000", "blur": blur, "offset_x": offset, "inner": true }
            }),
        ));
        assert_eq!(img.width, 1280);
    }
}
