//! M69 S4: marker card text follows the marker's dot size.

use coursecraft_course::Course;

use crate::compose::{Visual, compose_authoring};

fn body_size(dot: u32) -> f32 {
    let json = format!(
        r##"{{
          "schema_version": 1, "id": "c", "title": "T", "slide_size": {{ "w": 1280, "h": 720 }},
          "scenes": [{{ "id": "sc", "title": "S", "slides": [{{
            "id": "s1", "title": "One",
            "objects": [{{
              "id": "m1",
              "kind": {{ "type": "marker", "title": "T", "body": "Body text" }},
              "frame": {{ "x": 100, "y": 100, "w": {dot}, "h": {dot} }}
            }}]
          }}] }}]
        }}"##
    );
    let course = Course::from_json(&json).expect("valid course");
    let slide = course.slide("s1").expect("slide");
    let items = compose_authoring(&course, slide, None);
    for item in &items {
        if let Visual::Marker { body, .. } = &item.visual {
            return body.first().map(|r| r.size).unwrap_or_default();
        }
    }
    0.0
}

#[test]
fn marker_body_text_scales_with_the_dot() {
    assert!(
        (body_size(36) - 14.0).abs() < 1e-3,
        "default dot keeps 14 px"
    );
    assert!(
        (body_size(72) - 28.0).abs() < 1e-3,
        "a double dot doubles the text"
    );
    assert!(
        (body_size(18) - 7.0).abs() < 1e-3,
        "a half dot halves the text"
    );
}

#[test]
fn marker_dot_scale_is_limited_and_finite() {
    assert_eq!(crate::compose::marker_dot_scale(36.0), 1.0);
    assert_eq!(crate::compose::marker_dot_scale(1.0), 0.5);
    assert_eq!(crate::compose::marker_dot_scale(10_000.0), 8.0);
    assert_eq!(crate::compose::marker_dot_scale(f32::NAN), 1.0);
}

#[test]
fn marker_title_and_body_share_one_dot_scale() {
    let json = r##"{
      "schema_version": 1, "id": "c", "title": "T", "slide_size": { "w": 1280, "h": 720 },
      "scenes": [{ "id": "sc", "title": "S", "slides": [{
        "id": "s1", "title": "One",
        "objects": [{
          "id": "m1",
          "kind": { "type": "marker", "title": "T", "body": "Body text" },
          "frame": { "x": 100, "y": 100, "w": 72, "h": 72 }
        }]
      }] }]
    }"##;
    let course = Course::from_json(json).expect("valid course");
    let slide = course.slide("s1").expect("slide");
    let items = compose_authoring(&course, slide, None);
    let mut seen = false;
    for item in &items {
        if let Visual::Marker {
            body, dot_scale, ..
        } = &item.visual
        {
            seen = true;
            assert!((dot_scale - 2.0).abs() < 1e-3, "{dot_scale}");
            let size = body.first().map(|r| r.size).unwrap_or_default();
            assert!((size - 14.0 * dot_scale).abs() < 1e-3, "{size}");
        }
    }
    assert!(seen);
}
