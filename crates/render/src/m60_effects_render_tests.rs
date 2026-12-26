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

/// A horizontal line from x 100 to 300 at y 150, `width` wide.
fn line(outline: Value) -> Value {
    json!({
        "type": "path", "points": [{ "x": 0.0, "y": 0.5 }, { "x": 1.0, "y": 0.5 }],
        "outline": outline
    })
}

#[test]
fn line_ends_reach_past_the_end_point() {
    let draw = |cap: &str| {
        render(&course(
            line(json!({ "color": "#000000", "width": 20, "cap": cap })),
            json!({}),
        ))
    };
    let (flat, round, square) = (draw("flat"), draw("round"), draw("square"));
    // In the middle of the line, 5 px past its end.
    assert_eq!(px(&flat, 305, 150), [255, 255, 255]);
    assert_eq!(px(&round, 305, 150), [0, 0, 0]);
    assert_eq!(px(&square, 305, 150), [0, 0, 0]);
    // At the corner of the square end.
    assert_eq!(px(&round, 308, 142), [255, 255, 255]);
    assert_eq!(px(&square, 308, 142), [0, 0, 0]);
    assert_eq!(
        px(&square, 313, 150),
        [255, 255, 255],
        "half the width, no more"
    );
}

#[test]
fn a_round_end_does_not_darken_a_translucent_line() {
    let img = render(&course(
        line(json!({ "color": "#00000080", "width": 20, "cap": "round" })),
        json!({}),
    ));
    let middle = px(&img, 200, 150)[0];
    for x in [297, 300, 303] {
        let at = px(&img, x, 150)[0];
        assert!(at.abs_diff(middle) <= 3, "x {x}: {at} against {middle}");
    }
}

#[test]
fn a_gradient_outline_runs_across_the_frame() {
    let gradient = json!({ "type": "linear", "angle": 0, "stops": [
        { "color": "#FF0000", "position": 0 }, { "color": "#0000FF", "position": 1 }
    ] });
    let shape = json!({
        "type": "shape", "shape": "rectangle", "fill": "#FFFFFF",
        "outline": { "color": "#00FF00", "width": 10, "gradient": gradient }
    });
    let path = line(json!({ "color": "#00FF00", "width": 10, "gradient": gradient }));
    for (kind, y) in [(shape, 100), (path, 150)] {
        let img = render(&course(kind.clone(), json!({})));
        let (left, right) = (px(&img, 104, y), px(&img, 296, y));
        assert!(left[0] > 230 && left[2] < 30, "red first: {left:?} {kind}");
        assert!(right[2] > 230 && right[0] < 30, "blue last: {right:?}");
        assert!(px(&img, 200, y)[1] < 10, "the plain colour is not drawn");
    }
}

#[test]
fn background_layers_draw_in_order_under_the_objects() {
    let mut c = course(yellow("rectangle"), json!({}));
    let layer = |color: &str, opacity: f32| coursecraft_course::BackgroundLayer {
        color: coursecraft_course::Color(color.into()),
        fill_style: None,
        opacity,
    };
    c.scenes[0].slides[0].background_layers = vec![
        layer("#FF0000", 1.0),
        layer("#0000FF", 1.0),
        layer("#00FF00", 0.0),
    ];
    let img = render(&c);
    assert_eq!(px(&img, 600, 400), [0, 0, 255], "the top layer that shows");
    assert_eq!(px(&img, 200, 150), [255, 255, 0], "objects stay above");

    c.scenes[0].slides[0].background_layers[1].opacity = 0.5;
    let [r, g, b] = px(&render(&c), 600, 400);
    assert!(r > 90 && b > 90 && g < 20, "both show: {r} {g} {b}");
}
