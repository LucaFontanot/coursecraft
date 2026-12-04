//! M69 S4: slide resize accuracy (scroll panels, model limits, no rounding drift).

use coursecraft_course::{
    Course, LineHeight, MAX_CELL_MARGIN, MAX_OUTLINE_WIDTH, MAX_SCROLL_CONTENT_HEIGHT, ObjectKind,
    Severity,
};
use coursecraft_engine::Session;
use coursecraft_engine::slide_size::{ResizeMap, ResizeMode};
use serde_json::json;

fn course_with(objects: serde_json::Value) -> Session {
    let course = Course::from_json(
        &json!({
            "schema_version": 1, "id": "c", "title": "T",
            "slide_size": { "w": 1280, "h": 720 },
            "scenes": [{ "id": "sc", "title": "S", "slides": [{
                "id": "s1", "title": "One", "objects": objects
            }]}]
        })
        .to_string(),
    )
    .expect("course");
    Session::new(course)
}

fn resize(s: &mut Session, w: u32, h: u32, mode: &str) {
    s.execute(
        "course.set_slide_size",
        &json!({ "w": w, "h": h, "mode": mode }),
    )
    .expect("resize");
}

fn assert_valid(s: &Session) {
    let errors: Vec<String> = s
        .course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| format!("{}: {}", i.path, i.message))
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

#[test]
fn upscaled_tall_scroll_panel_stays_valid() {
    let mut s = course_with(json!([{
        "id": "p",
        "kind": { "type": "scroll_panel", "content_height": 15000.0 },
        "frame": { "x": 10, "y": 10, "w": 300, "h": 15000 }
    }]));
    assert_valid(&s);
    resize(&mut s, 2560, 1440, "scale");
    let o = s
        .course
        .slide("s1")
        .expect("slide")
        .object("p")
        .expect("p")
        .0;
    assert!(o.frame.h <= MAX_SCROLL_CONTENT_HEIGHT, "{}", o.frame.h);
    match &o.kind {
        ObjectKind::ScrollPanel { content_height, .. } => {
            assert!(*content_height >= o.frame.h && *content_height <= MAX_SCROLL_CONTENT_HEIGHT);
        }
        other => panic!("{other:?}"),
    }
    assert_valid(&s);
}

#[test]
fn repeated_resizes_do_not_drift() {
    let mut s = course_with(json!([{
        "id": "t",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
        "frame": { "x": 33, "y": 47, "w": 211, "h": 97 }
    }]));
    for _ in 0..10 {
        resize(&mut s, 960, 540, "scale");
        resize(&mut s, 1280, 720, "scale");
    }
    let f = s
        .course
        .slide("s1")
        .expect("slide")
        .object("t")
        .expect("t")
        .0
        .frame;
    for (got, want) in [(f.x, 33.0), (f.y, 47.0), (f.w, 211.0), (f.h, 97.0)] {
        assert!((got - want).abs() < 0.1, "{got} vs {want}");
    }
}

#[test]
fn clean_upscale_keeps_whole_numbers() {
    let mut s = course_with(json!([{
        "id": "t",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
        "frame": { "x": 100, "y": 200, "w": 400, "h": 100 }
    }]));
    resize(&mut s, 1920, 1080, "scale");
    let f = s
        .course
        .slide("s1")
        .expect("slide")
        .object("t")
        .expect("t")
        .0
        .frame;
    assert_eq!((f.x, f.y, f.w, f.h), (150.0, 300.0, 600.0, 150.0));
}

#[test]
fn line_height_icon_outlines_and_table_cells_scale_within_limits() {
    let mut s = course_with(json!([
        { "id": "tx",
          "kind": { "type": "text", "text": "Hi",
                    "paragraphs": [{ "line_height": { "exactly": 30.0 } },
                                   { "line_height": { "at_least": 300.0 } }] },
          "frame": { "x": 0, "y": 0, "w": 200, "h": 100 } },
        { "id": "ic",
          "kind": { "type": "icon", "name": "x", "path": "M0 0h24v24H0z",
                    "outline": { "color": "#000000", "width": 10.0 },
                    "background": { "fill": "#FFFFFF",
                                    "outline": { "color": "#000000", "width": 40.0 } } },
          "frame": { "x": 0, "y": 0, "w": 50, "h": 50 } },
        { "id": "tb",
          "kind": { "type": "table", "columns": [1.0],
                    "rows": [{ "cells": [{ "text": "a",
                        "borders": { "top": { "color": "#000000", "width": 4.0 } },
                        "margins": { "left": 6.0, "top": 6.0, "right": 6.0, "bottom": 400.0 } }] }] },
          "frame": { "x": 0, "y": 0, "w": 200, "h": 100 } }
    ]));
    assert_valid(&s);
    resize(&mut s, 2560, 1440, "scale"); // factor 2
    assert_valid(&s);
    let slide = s.course.slide("s1").expect("slide");
    match &slide.object("tx").expect("tx").0.kind {
        ObjectKind::Text { paragraphs, .. } => {
            assert_eq!(paragraphs[0].line_height, Some(LineHeight::Exactly(60.0)));
            assert_eq!(
                paragraphs[1].line_height,
                Some(LineHeight::AtLeast(LineHeight::MAX))
            );
        }
        other => panic!("{other:?}"),
    }
    match &slide.object("ic").expect("ic").0.kind {
        ObjectKind::Icon {
            outline,
            background,
            ..
        } => {
            assert_eq!(outline.as_ref().map(|o| o.width), Some(20.0));
            let bg = background.as_ref().and_then(|b| b.outline.as_ref());
            assert_eq!(bg.map(|o| o.width), Some(MAX_OUTLINE_WIDTH));
        }
        other => panic!("{other:?}"),
    }
    match &slide.object("tb").expect("tb").0.kind {
        ObjectKind::Table { rows, .. } => {
            let cell = &rows[0].cells[0];
            assert_eq!(cell.borders.top.as_ref().map(|o| o.width), Some(8.0));
            let m = cell.margins.expect("margins");
            assert_eq!((m.left, m.bottom), (12.0, MAX_CELL_MARGIN));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn resize_map_matches_set_slide_size_for_objects() {
    let mut s = course_with(json!([{
        "id": "t",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
        "frame": { "x": 13, "y": 29, "w": 301, "h": 77 }
    }]));
    let before = s
        .course
        .slide("s1")
        .expect("slide")
        .object("t")
        .expect("t")
        .0
        .frame;
    let projected = ResizeMap::new(1280, 720, 1000, 1000, ResizeMode::Scale).project_frame(before);
    resize(&mut s, 1000, 1000, "scale");
    let after = s
        .course
        .slide("s1")
        .expect("slide")
        .object("t")
        .expect("t")
        .0
        .frame;
    assert_eq!(
        (projected.x, projected.y, projected.w, projected.h),
        (after.x, after.y, after.w, after.h)
    );
}

#[test]
fn heavy_downscale_cycles_do_not_drift() {
    let mut s = course_with(json!([{
        "id": "t",
        "kind": { "type": "shape", "shape": "rectangle", "fill": "#FF0000" },
        "frame": { "x": 33, "y": 47, "w": 211, "h": 97 }
    }]));
    for _ in 0..10 {
        resize(&mut s, 192, 108, "scale");
        resize(&mut s, 1280, 720, "scale");
    }
    let f = s
        .course
        .slide("s1")
        .expect("slide")
        .object("t")
        .expect("t")
        .0
        .frame;
    for (got, want) in [(f.x, 33.0), (f.y, 47.0), (f.w, 211.0), (f.h, 97.0)] {
        assert!((got - want).abs() < 0.1, "{got} vs {want}");
    }
}
