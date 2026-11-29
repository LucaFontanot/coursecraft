//! Library icons drawn by the shared renderer (course-model.md › Icons).

use coursecraft_course::Course;

use crate::media::{MediaFetch, MediaSource};
use crate::offscreen::{RenderOptions, RgbaImage, render_slide_rgba};

struct NoMedia;
impl MediaSource for NoMedia {
    fn get(&self, _src: &str) -> MediaFetch {
        MediaFetch::Missing
    }
}

fn course_with_icon(kind: serde_json::Value, extra: serde_json::Value) -> Course {
    let mut object = serde_json::json!({
        "id": "icon1",
        "name": "Icon",
        "frame": { "x": 100, "y": 100, "w": 240, "h": 240 },
        "kind": kind
    });
    if let (Some(object), Some(extra)) = (object.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            object.insert(key.clone(), value.clone());
        }
    }
    serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "id": "c-icons",
        "title": "Icons",
        "slide_size": { "w": 640, "h": 480 },
        "theme": { "accent": "#2E6F9E", "text": "#111111", "background": "#FFFFFF", "font": "Inter" },
        "scenes": [{ "id": "scene-1", "title": "Scene 1",
            "slides": [{ "id": "s1", "title": "Slide 1", "objects": [object] }] }]
    }))
    .expect("valid course")
}

fn render(course: &Course) -> RgbaImage {
    render_slide_rgba(
        course,
        "s1",
        &RenderOptions {
            width: 640,
            ..Default::default()
        },
        &NoMedia,
    )
    .expect("render")
}

fn pixel(img: &RgbaImage, x: u32, y: u32) -> [u8; 4] {
    let i = ((y * img.width + x) * 4) as usize;
    [
        img.pixels[i],
        img.pixels[i + 1],
        img.pixels[i + 2],
        img.pixels[i + 3],
    ]
}

fn is_red(p: [u8; 4]) -> bool {
    p[0] > 180 && p[1] < 80 && p[2] < 80
}

fn is_blue(p: [u8; 4]) -> bool {
    p[2] > 150 && p[0] < 60
}

fn is_white(p: [u8; 4]) -> bool {
    p[0] > 240 && p[1] > 240 && p[2] > 240
}

#[test]
fn the_glyph_box_fills_the_frame_and_takes_the_fill_colour() {
    // The square 4..20 of the 24 box maps to 140..300 in a 240 px frame at 100.
    let course = course_with_icon(
        serde_json::json!({ "type": "icon", "name": "square", "path": "M4 4h16v16H4z", "fill": "#E01010" }),
        serde_json::json!({}),
    );
    let img = render(&course);
    assert!(is_red(pixel(&img, 220, 220)), "{:?}", pixel(&img, 220, 220));
    assert!(is_red(pixel(&img, 145, 145)));
    assert!(
        is_white(pixel(&img, 130, 130)),
        "{:?}",
        pixel(&img, 130, 130)
    );
}

#[test]
fn a_background_circle_insets_the_glyph_by_its_padding() {
    // Padding 0.2 of 240 = 48: the glyph box is 144..292, the square 172..268.
    let course = course_with_icon(
        serde_json::json!({
            "type": "icon", "name": "square", "path": "M4 4h16v16H4z", "fill": "#E01010",
            "background": { "shape": "circle", "fill": "#1040E0", "padding": 0.2 }
        }),
        serde_json::json!({}),
    );
    let img = render(&course);
    assert!(is_red(pixel(&img, 220, 220)));
    assert!(
        is_blue(pixel(&img, 140, 220)),
        "{:?}",
        pixel(&img, 140, 220)
    );
    assert!(
        is_white(pixel(&img, 106, 106)),
        "corner is outside the circle"
    );
}

#[test]
fn even_odd_cuts_a_hole_that_non_zero_fills() {
    let path = "M2 2h20v20H2zM8 8h8v8H8z";
    let non_zero = render(&course_with_icon(
        serde_json::json!({ "type": "icon", "name": "frame", "path": path, "fill": "#E01010" }),
        serde_json::json!({}),
    ));
    assert!(is_red(pixel(&non_zero, 220, 220)));
    let even_odd = render(&course_with_icon(
        serde_json::json!({ "type": "icon", "name": "frame", "path": path, "fill": "#E01010", "even_odd": true }),
        serde_json::json!({}),
    ));
    assert!(is_white(pixel(&even_odd, 220, 220)));
    assert!(is_red(pixel(&even_odd, 125, 220)));
}

#[test]
fn a_library_icon_draws_and_flips() {
    let Some(glyph) = coursecraft_icons::get("arrow_forward")
        .and_then(|icon| icon.glyph(coursecraft_icons::Style::Filled))
    else {
        panic!("arrow_forward is in the library");
    };
    let kind = serde_json::json!({ "type": "icon", "name": "arrow_forward", "path": glyph.path, "fill": "#E01010" });
    let plain = render(&course_with_icon(kind.clone(), serde_json::json!({})));
    let red = |img: &RgbaImage| {
        (100..340)
            .flat_map(|x| (100..340).map(move |y| (x, y)))
            .filter(|&(x, y)| is_red(pixel(img, x, y)))
            .collect::<Vec<_>>()
    };
    let plain_red = red(&plain);
    assert!(plain_red.len() > 2000, "{} red pixels", plain_red.len());
    // The arrow points right: more ink right of centre than left of it.
    let right = plain_red.iter().filter(|(x, _)| *x > 220).count();
    let flipped = render(&course_with_icon(
        kind,
        serde_json::json!({ "flip_h": true }),
    ));
    let flipped_right = red(&flipped).iter().filter(|(x, _)| *x > 220).count();
    assert!(right > flipped_right, "{right} vs {flipped_right}");
}

#[test]
fn bad_path_data_draws_nothing_and_does_not_crash() {
    for path in ["M", "not a path", "M0 0 L1e400 5z", "Z"] {
        let img = render(&course_with_icon(
            serde_json::json!({ "type": "icon", "name": "bad", "path": path, "fill": "#E01010" }),
            serde_json::json!({}),
        ));
        assert!(is_white(pixel(&img, 220, 220)), "{path}");
    }
}
