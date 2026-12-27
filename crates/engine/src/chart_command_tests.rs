//! Chart commands: data, pasted cells, options and series.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::{Chart, ChartLabels, ChartLegend, ChartType, Color, ObjectKind};
use serde_json::{Value as Json, json};

use crate::Session;

fn session() -> Session {
    let mut s = Session::blank("Charts");
    s.execute(
        "object.add",
        &json!({
            "slide": "slide1", "id": "c1",
            "kind": {
                "type": "chart", "chart": "column",
                "categories": ["A", "B"],
                "series": [{ "name": "S", "values": [1, 2], "color": "#0B7F72" }]
            },
            "frame": { "x": 100.0, "y": 100.0, "w": 400.0, "h": 300.0 }
        }),
    )
    .unwrap();
    s
}

/// Run `id` on the chart with `extra` parameters.
fn run(s: &mut Session, id: &str, extra: Json) -> crate::Result<Json> {
    let mut p = json!({ "slide": "slide1", "object": "c1" });
    for (key, value) in extra.as_object().unwrap() {
        p[key] = value.clone();
    }
    s.execute(id, &p)
}

fn chart(s: &Session) -> &Chart {
    match &s
        .course
        .slide("slide1")
        .unwrap()
        .object("c1")
        .unwrap()
        .0
        .kind
    {
        ObjectKind::Chart { chart } => chart,
        other => panic!("expected a chart, got {other:?}"),
    }
}

#[test]
fn set_data_replaces_the_numbers_and_undoes() {
    let mut s = session();
    let before = chart(&s).clone();
    run(
        &mut s,
        "chart.set_data",
        json!({
            "categories": ["X", "Y"],
            "series": [{ "name": "N", "values": [1.5, null, 9] }]
        }),
    )
    .unwrap();
    assert_eq!(chart(&s).categories, ["X", "Y"]);
    assert_eq!(chart(&s).series[0].values, [Some(1.5), None]);
    s.undo().unwrap();
    assert_eq!(chart(&s), &before);
}

#[test]
fn data_past_the_limits_is_refused_and_changes_nothing() {
    let mut s = session();
    let before = chart(&s).clone();
    let many: Vec<String> = (0..101).map(|i| format!("C{i}")).collect();
    let series: Vec<Json> = (0..13)
        .map(|_| json!({ "name": "", "values": [] }))
        .collect();
    for extra in [
        json!({ "categories": many, "series": [] }),
        json!({ "categories": ["A"], "series": series }),
        json!({ "categories": ["A"], "series": [{ "name": "", "values": [1e16] }] }),
        json!({ "categories": ["A"], "series": [{ "name": "", "values": [1], "color": "red" }] }),
    ] {
        assert!(
            run(&mut s, "chart.set_data", extra.clone()).is_err(),
            "{extra}"
        );
        assert_eq!(chart(&s), &before);
    }
}

#[test]
fn paste_reads_cells_keeps_colours_and_reports_what_it_dropped() {
    let mut s = session();
    let out = run(
        &mut s,
        "chart.paste",
        json!({ "text": "\t2025\t2026\nNorth\t1,250.5\tn/a\nSouth\t3\t4\n" }),
    )
    .unwrap();
    assert_eq!(
        out,
        json!({ "categories": 2, "series": 2, "not_numbers": 1, "truncated": false })
    );
    let chart_now = chart(&s);
    assert_eq!(chart_now.categories, ["North", "South"]);
    assert_eq!(chart_now.series[0].name, "2025");
    assert_eq!(chart_now.series[0].values, [Some(1250.5), Some(3.0)]);
    assert_eq!(chart_now.series[0].color, Some(Color("#0B7F72".into())));
    assert_eq!(chart_now.series[1].values, [None, Some(4.0)]);
    assert!(run(&mut s, "chart.paste", json!({ "text": "no numbers here" })).is_err());
}

#[test]
fn paste_takes_a_full_chart_and_has_a_limit() {
    let mut s = session();
    let row = |name: String| format!("{name}{}\n", "\t1234.567".repeat(12));
    let text: String = (0..100).map(|i| row(format!("Category {i}"))).collect();
    let out = run(&mut s, "chart.paste", json!({ "text": text })).unwrap();
    assert_eq!(out["categories"], 100);
    assert_eq!(out["series"], 12);
    let text = "1\n".repeat(200_000);
    assert!(run(&mut s, "chart.paste", json!({ "text": text })).is_err());
}

#[test]
fn options_and_series_change_only_what_they_name() {
    let mut s = session();
    run(
        &mut s,
        "chart.set_options",
        json!({ "chart": "pie", "title": "Share", "legend": "right", "labels": "percent", "size": 20 }),
    )
    .unwrap();
    let now = chart(&s);
    assert_eq!(now.chart, ChartType::Pie);
    assert_eq!(now.title, "Share");
    assert_eq!(now.legend, ChartLegend::Right);
    assert_eq!(now.labels, ChartLabels::Percent);
    assert!((now.style.size - 20.0).abs() < f32::EPSILON);
    assert_eq!(now.series[0].values, [Some(1.0), Some(2.0)]);

    run(
        &mut s,
        "chart.set_series",
        json!({ "index": 0, "name": "T" }),
    )
    .unwrap();
    assert_eq!(chart(&s).series[0].name, "T");
    assert!(chart(&s).series[0].color.is_some());
    run(
        &mut s,
        "chart.set_series",
        json!({ "index": 0, "color": null }),
    )
    .unwrap();
    assert_eq!(chart(&s).series[0].color, None);
    assert!(
        run(
            &mut s,
            "chart.set_series",
            json!({ "index": 5, "name": "T" })
        )
        .is_err()
    );
    assert!(run(&mut s, "chart.set_options", json!({ "size": 0 })).is_err());
    assert!(
        s.execute(
            "chart.set_series",
            &json!({ "slide": "slide1", "object": "none", "index": 0 })
        )
        .is_err()
    );
}

#[test]
fn pasted_numbers_are_read_in_the_language_of_the_slides() {
    let pasted = |player: &str, slides: &str| {
        let mut s = session();
        s.course.language = Some(player.to_owned());
        s.course.shown = Some(coursecraft_course::ShownLanguage {
            tag: slides.to_owned(),
            slides: slides.to_owned(),
            captions: slides.to_owned(),
        });
        run(
            &mut s,
            "chart.paste",
            json!({ "text": "\t2025\nNorth\t1,234" }),
        )
        .unwrap();
        chart(&s).series[0].values.clone()
    };
    assert_eq!(pasted("en", "it"), [Some(1.234)]);
    assert_eq!(pasted("it", "en"), [Some(1234.0)]);
}
