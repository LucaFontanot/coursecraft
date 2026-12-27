//! Chart commands: replaced data, pasted cells, and their translations.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use coursecraft_course::{CHART_MAX_CATEGORIES, ChartSeries, Color, ObjectKind};
use serde_json::{Value as Json, json};

use crate::Session;

fn session() -> Session {
    let mut s = Session::blank("Charts");
    s.execute(
        "chart.insert",
        &json!({
            "slide": "slide1", "id": "c1",
            "categories": ["A", "B"],
            "series": [{ "name": "S", "values": [1, 2], "color": "#0B7F72" }]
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

fn data(s: &Session) -> (Vec<String>, Vec<ChartSeries>) {
    match &s
        .course
        .slide("slide1")
        .unwrap()
        .object("c1")
        .unwrap()
        .0
        .kind
    {
        ObjectKind::Chart {
            categories, series, ..
        } => (categories.clone(), series.clone()),
        other => panic!("expected a chart, got {other:?}"),
    }
}

#[test]
fn set_data_replaces_the_numbers_and_undoes() {
    let mut s = session();
    let before = data(&s);
    run(
        &mut s,
        "chart.set_data",
        json!({
            "categories": ["X", "Y"],
            "series": [{ "name": "N", "values": [1.5, null] }]
        }),
    )
    .unwrap();
    let (categories, series) = data(&s);
    assert_eq!(categories, ["X", "Y"]);
    assert_eq!(series[0].values, [Some(1.5), None]);
    s.undo().unwrap();
    assert_eq!(data(&s), before);
}

#[test]
fn data_past_the_limits_is_refused_and_changes_nothing() {
    let mut s = session();
    let before = data(&s);
    let many: Vec<String> = (0..=CHART_MAX_CATEGORIES)
        .map(|i| format!("C{i}"))
        .collect();
    let values = vec![1; many.len()];
    let series: Vec<Json> = (0..13)
        .map(|_| json!({ "name": "", "values": [1] }))
        .collect();
    for extra in [
        json!({ "categories": many, "series": [{ "name": "", "values": values }] }),
        json!({ "categories": ["A"], "series": series }),
        json!({ "categories": ["A"], "series": [{ "name": "", "values": [1, 2] }] }),
        json!({ "categories": ["A"], "series": [{ "name": "", "values": [1], "color": "red" }] }),
    ] {
        assert!(
            run(&mut s, "chart.set_data", extra.clone()).is_err(),
            "{extra}"
        );
        assert_eq!(data(&s), before);
    }
}

#[test]
fn paste_reads_cells_keeps_colours_and_reports_what_it_dropped() {
    let mut s = session();
    let before = data(&s);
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
    let (categories, series) = data(&s);
    assert_eq!(categories, ["North", "South"]);
    assert_eq!(series[0].name, "2025");
    assert_eq!(series[0].values, [Some(1250.5), Some(3.0)]);
    assert_eq!(series[0].color, Some(Color("#0B7F72".into())));
    assert_eq!(series[1].values, [None, Some(4.0)]);
    assert_ne!(series[1].color, series[0].color);
    s.undo().unwrap();
    assert_eq!(data(&s), before);
    assert!(run(&mut s, "chart.paste", json!({ "text": "no numbers here" })).is_err());
}

#[test]
fn paste_takes_a_full_chart_and_has_a_limit() {
    let mut s = session();
    let row = |name: String| format!("{name}{}\n", "\t1234.567".repeat(12));
    let rows =
        |count: usize| -> String { (0..count).map(|i| row(format!("Category {i}"))).collect() };
    let out = run(
        &mut s,
        "chart.paste",
        json!({ "text": rows(CHART_MAX_CATEGORIES) }),
    )
    .unwrap();
    assert_eq!(out["categories"], CHART_MAX_CATEGORIES);
    assert_eq!(out["series"], 12);
    assert_eq!(out["truncated"], false);
    let out = run(
        &mut s,
        "chart.paste",
        json!({ "text": rows(CHART_MAX_CATEGORIES + 1) }),
    )
    .unwrap();
    assert_eq!(out["categories"], CHART_MAX_CATEGORIES);
    assert_eq!(out["truncated"], true);
    let text = "1\n".repeat(200_000);
    assert!(run(&mut s, "chart.paste", json!({ "text": text })).is_err());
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
        data(&s).1[0].values.clone()
    };
    assert_eq!(pasted("en", "it"), [Some(1.234)]);
    assert_eq!(pasted("it", "en"), [Some(1234.0)]);
}

/// The French text of `field` of the chart when it is up to date.
fn french(s: &Session, field: &str) -> Option<String> {
    coursecraft_format::languages::language_texts(&s.course, "fr")
        .unwrap()
        .into_iter()
        .find(|text| text.id.ends_with(&format!("c1/{field}")))
        .filter(|text| text.state == coursecraft_format::languages::TextState::Translated)
        .and_then(|text| text.text)
}

#[test]
fn translations_follow_categories_and_series_that_move() {
    let moved = json!({
        "categories": ["New", "B", "A"],
        "series": [
            { "name": "Added", "values": [1, 2, 3] },
            { "name": "S", "values": [4, 5, 6] }
        ]
    });
    for (command, extra) in [
        ("chart.set_data", moved),
        (
            "chart.paste",
            json!({ "text": "\tAdded\tS\nNew\t1\t4\nB\t2\t5\nA\t3\t6" }),
        ),
    ] {
        let mut s = session();
        s.execute("language.add", &json!({ "language": "fr" }))
            .unwrap();
        for (field, text) in [
            ("categories/0", "Un"),
            ("categories/1", "Deux"),
            ("series/0/name", "Ventes"),
        ] {
            let id = coursecraft_format::languages::language_texts(&s.course, "fr")
                .unwrap()
                .into_iter()
                .map(|text| text.id)
                .find(|id| id.ends_with(&format!("c1/{field}")))
                .unwrap();
            s.execute(
                "language.set_text",
                &json!({ "language": "fr", "id": id, "text": text }),
            )
            .unwrap();
        }
        let before = s.course.clone();
        run(&mut s, command, extra).unwrap();
        assert_eq!(french(&s, "categories/0"), None, "{command}");
        assert_eq!(french(&s, "categories/1").as_deref(), Some("Deux"));
        assert_eq!(french(&s, "categories/2").as_deref(), Some("Un"));
        assert_eq!(french(&s, "series/0/name"), None);
        assert_eq!(french(&s, "series/1/name").as_deref(), Some("Ventes"));
        s.undo().unwrap();
        assert_eq!(s.course, before, "{command}");
    }
}

#[test]
fn the_format_painter_carries_a_chart_s_text_look_to_a_freeform_shape() {
    let mut s = session();
    run(
        &mut s,
        "chart.set_options",
        json!({ "font": "Georgia", "text_color": "#CC3344" }),
    )
    .unwrap();
    let (slide, chart) = ("slide1", "c1");
    let path = s
        .execute(
            "object.add",
            &json!({
                "slide": slide,
                "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 },
                "kind": {
                    "type": "path",
                    "points": [{ "x": 0.0, "y": 0.0 }, { "x": 1.0, "y": 1.0 }],
                    "outline": { "color": "#1F1F1F", "width": 2.0 },
                    "text": { "text": "Go", "style": { "font": "Inter", "color": "#222222" } }
                }
            }),
        )
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    s.execute(
        "object.apply_style",
        &json!({ "slide": slide, "source_slide": slide, "source": chart, "objects": [path] }),
    )
    .unwrap();
    let ObjectKind::Path { path } = &s.course.slide(slide).unwrap().object(&path).unwrap().0.kind
    else {
        panic!("a freeform shape")
    };
    let style = &path.text.as_ref().unwrap().style;
    assert_eq!(style.font, "Georgia");
    assert_eq!(style.color.0, "#CC3344");
}

#[test]
fn a_colour_goes_back_to_automatic_and_undo_brings_it_back() {
    for automatic in [json!("auto"), json!(null)] {
        let mut s = session();
        let before = data(&s);
        run(
            &mut s,
            "chart.set_series_color",
            json!({ "series": 0, "color": automatic }),
        )
        .unwrap();
        assert_eq!(data(&s).1[0].color, None);
        s.undo().unwrap();
        assert_eq!(data(&s), before);
    }
}

#[test]
fn one_slice_of_an_automatic_pie_takes_a_colour_and_gives_it_back() {
    let mut s = session();
    run(&mut s, "chart.set_options", json!({ "chart_kind": "pie" })).unwrap();
    let color = |s: &mut Session, extra: Json| {
        run(s, "chart.set_series_color", extra).unwrap();
        data(s).1[0].point_colors.clone()
    };
    // The colour of the series is that of its first slice, and stays when another
    // slice gets one.
    let red = Some(Color("#C02020".into()));
    let points = color(
        &mut s,
        json!({ "series": 0, "point": 1, "color": "#C02020" }),
    );
    assert_eq!(points, [Some(Color("#0B7F72".into())), red.clone()]);

    color(&mut s, json!({ "series": 0, "color": "auto" }));
    color(&mut s, json!({ "series": 0, "point": 0, "color": "auto" }));
    assert_eq!(data(&s).1[0].point_colors, [None, red]);
    let points = color(&mut s, json!({ "series": 0, "point": 1, "color": null }));
    assert!(points.is_empty());
    assert!(run(&mut s, "chart.set_series_color", json!({ "series": 0 })).is_err());
}

#[test]
fn new_data_keeps_colours_that_are_not_named() {
    let mut s = session();
    let two = |first: Json| {
        let mut first = first;
        first["name"] = json!("A");
        first["values"] = json!([1, 2]);
        json!({
            "categories": ["A", "B"],
            "series": [first, { "name": "B", "values": [3, 4] }]
        })
    };
    run(&mut s, "chart.set_data", two(json!({}))).unwrap();
    let series = data(&s).1;
    assert_eq!(series[0].color, Some(Color("#0B7F72".into())));
    assert_eq!(series[1].color, None);
    let automatic = json!({ "color": "auto", "point_colors": [null, "#112233"] });
    run(&mut s, "chart.set_data", two(automatic)).unwrap();
    let series = data(&s).1;
    assert_eq!(series[0].color, None);
    assert_eq!(
        series[0].point_colors,
        [None, Some(Color("#112233".into()))]
    );
}

#[test]
fn what_a_pie_says_is_stored_in_as_few_fields_as_it_takes() {
    let labels = |s: &Session| {
        let kind = &s
            .course
            .slide("slide1")
            .unwrap()
            .object("c1")
            .unwrap()
            .0
            .kind;
        let kind = serde_json::to_value(kind).unwrap();
        (
            kind.get("slice_labels").cloned(),
            kind.get("show_values").cloned(),
        )
    };
    let mut s = session();
    run(&mut s, "chart.set_options", json!({ "chart_kind": "pie" })).unwrap();
    let before = labels(&s);
    for (labels_param, stored) in [
        ("none", (Some(json!("none")), None)),
        ("value", (Some(json!("value")), Some(json!(true)))),
        ("percent", (None, None)),
        ("value_percent", (None, Some(json!(true)))),
    ] {
        run(
            &mut s,
            "chart.set_options",
            json!({ "slice_labels": labels_param }),
        )
        .unwrap();
        assert_eq!(labels(&s), stored, "{labels_param}");
    }
    // The option of earlier releases alone means what it meant in them.
    run(
        &mut s,
        "chart.set_options",
        json!({ "slice_labels": "none" }),
    )
    .unwrap();
    run(&mut s, "chart.set_options", json!({ "show_values": false })).unwrap();
    assert_eq!(labels(&s), before);
    assert!(
        run(
            &mut s,
            "chart.set_options",
            json!({ "slice_labels": "all" })
        )
        .is_err()
    );
}

#[test]
fn bold_and_italic_are_set_and_undone() {
    let mut s = session();
    let before = s.course.clone();
    run(
        &mut s,
        "chart.set_options",
        json!({ "bold": true, "italic": true }),
    )
    .unwrap();
    let kind = &s
        .course
        .slide("slide1")
        .unwrap()
        .object("c1")
        .unwrap()
        .0
        .kind;
    assert!(matches!(
        kind,
        ObjectKind::Chart {
            bold: true,
            italic: true,
            ..
        }
    ));
    s.undo().unwrap();
    assert_eq!(s.course, before);
}

#[test]
fn a_colour_for_the_series_leaves_the_slices_of_an_automatic_pie_automatic() {
    let mut s = session();
    run(&mut s, "chart.set_options", json!({ "chart_kind": "pie" })).unwrap();
    let clear = json!({ "series": 0, "color": "auto" });
    run(&mut s, "chart.set_series_color", clear).unwrap();
    assert!(data(&s).1[0].point_colors.is_empty());
    let red = json!({ "series": 0, "color": "#C02020" });
    run(&mut s, "chart.set_series_color", red).unwrap();
    let series = data(&s).1;
    assert_eq!(series[0].color, Some(Color("#C02020".into())));
    assert_eq!(series[0].point_colors, [None, None]);
}
