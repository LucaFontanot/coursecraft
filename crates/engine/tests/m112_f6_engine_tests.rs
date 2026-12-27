//! M112 f6 regression tests: chart axis bound caps and format painter targets.

use coursecraft_course::{Color, Course, ObjectKind, Severity};
use coursecraft_engine::Session;
use serde_json::json;

fn test_course() -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "m112-f6-engine",
            "title": "F6",
            "scenes": [{
                "id": "sc1",
                "title": "Scene",
                "slides": [{ "id": "s1", "title": "Slide", "objects": [] }]
            }]
        })
        .to_string(),
    )
    .expect("course")
}

#[test]
fn m112_f6_axis_bounds_above_1e15_refused_by_commands_and_validation() {
    let mut s = Session::new(test_course());
    let err_ins = s
        .execute("chart.insert", &json!({ "slide": "s1", "max": 2e15 }))
        .expect_err("max > 1e15 refused");
    assert!(err_ins.to_string().contains("1e15"), "{err_ins}");

    let chart = s
        .execute("chart.insert", &json!({ "slide": "s1" }))
        .expect("insert")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let err_min = s
        .execute(
            "chart.set_options",
            &json!({ "slide": "s1", "object": chart, "min": -1.5e15 }),
        )
        .expect_err("min < -1e15 refused");
    assert!(err_min.to_string().contains("1e15"), "{err_min}");

    // Hand-edited course containing an extreme bound still loads and fails validation cleanly.
    let mut bad = s.course.clone();
    if let ObjectKind::Chart { min, .. } = &mut bad.scenes[0].slides[0].objects[0].kind {
        *min = Some(f64::MAX);
    }
    let errs: Vec<_> = bad
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error && i.message.contains("1e15"))
        .collect();
    assert_eq!(errs.len(), 1, "{errs:?}");
}

#[test]
fn m112_f6_format_painter_chart_to_button_and_table_text() {
    let mut s = Session::new(test_course());
    let chart = s
        .execute("chart.insert", &json!({ "slide": "s1" }))
        .expect("chart")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    s.execute(
        "chart.set_options",
        &json!({
            "slide": "s1",
            "object": chart,
            "font": "Georgia",
            "text_color": "#CC3344"
        }),
    )
    .expect("style chart");

    let button = s
        .execute(
            "object.add",
            &json!({
                "slide": "s1",
                "frame": { "x": 10.0, "y": 10.0, "w": 160.0, "h": 48.0 },
                "kind": { "type": "button", "label": "Go" }
            }),
        )
        .expect("button")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    let table = s
        .execute(
            "object.add",
            &json!({
                "slide": "s1",
                "frame": { "x": 10.0, "y": 80.0, "w": 320.0, "h": 120.0 },
                "kind": {
                    "type": "table",
                    "columns": [160.0, 160.0],
                    "rows": [
                        { "cells": [{ "text": "A" }, { "text": "B" }] }
                    ]
                }
            }),
        )
        .expect("table")["id"]
        .as_str()
        .expect("id")
        .to_owned();

    s.execute(
        "object.apply_style",
        &json!({
            "slide": "s1",
            "source_slide": "s1",
            "source": chart,
            "objects": [button, table]
        }),
    )
    .expect("apply style");

    let ObjectKind::Button {
        style: Some(btn_style),
        ..
    } = &s
        .course
        .slide("s1")
        .unwrap()
        .object(&button)
        .unwrap()
        .0
        .kind
    else {
        panic!("expected button style");
    };
    assert_eq!(btn_style.font, "Georgia");
    assert_eq!(btn_style.color, Color("#CC3344".to_owned()));

    let ObjectKind::Table { rows, .. } =
        &s.course.slide("s1").unwrap().object(&table).unwrap().0.kind
    else {
        panic!("expected table");
    };
    for cell in &rows[0].cells {
        assert_eq!(cell.style.font, "Georgia");
        assert_eq!(cell.style.color, Color("#CC3344".to_owned()));
    }
}
