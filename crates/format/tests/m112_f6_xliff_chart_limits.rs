//! M112 f6 regression tests: shared chart text length limits across XLIFF targets.

use coursecraft_course::{Course, ObjectKind, Severity};
use coursecraft_format::xliff::{ParsedText, TextSegment, apply_xliff, export_xliff, parse_xliff};

fn plain(s: &str) -> ParsedText {
    ParsedText {
        segments: vec![TextSegment {
            text: s.to_owned(),
            run: None,
        }],
    }
}

#[test]
fn m112_f6_xliff_chart_limits_bank_master_and_layer() {
    let course = Course::from_json(
        &serde_json::json!({
            "schema_version": 1,
            "id": "m112-f6-xliff-limits",
            "title": "Limits",
            "masters": [{
                "id": "m1",
                "title": "Master",
                "objects": [{
                    "id": "mc1",
                    "kind": {
                        "type": "chart",
                        "chart_kind": "column",
                        "title": "Master Chart",
                        "categories": ["Q1"],
                        "series": [{ "name": "S", "values": [1.0], "color": "#2F6FEB" }],
                        "suffix": " kg"
                    },
                    "frame": { "x": 10.0, "y": 10.0, "w": 400.0, "h": 300.0 }
                }]
            }],
            "banks": [{
                "id": "b1",
                "title": "Bank 1",
                "slides": [{
                    "id": "bs1",
                    "title": "Bank Slide",
                    "layers": [{
                        "id": "bly1",
                        "name": "Bank Layer",
                        "objects": [{
                            "id": "bc1",
                            "kind": {
                                "type": "chart",
                                "chart_kind": "column",
                                "title": "Bank Chart",
                                "categories": ["A"],
                                "series": [{ "name": "S", "values": [2.0], "color": "#2F6FEB" }],
                                "prefix": "$"
                            },
                            "frame": { "x": 10.0, "y": 10.0, "w": 400.0, "h": 300.0 }
                        }]
                    }]
                }]
            }],
            "scenes": [{
                "id": "sc1",
                "title": "Scene",
                "slides": [{ "id": "s1", "title": "Slide", "objects": [] }]
            }]
        })
        .to_string(),
    )
    .expect("valid course");

    let exported = export_xliff(&course, "fr").expect("export");
    let mut doc = parse_xliff(exported.as_bytes()).expect("parse");
    for unit in &mut doc.units {
        if unit.id == "master/m1/object/mc1/suffix" {
            unit.target = Some(plain(" kilogrammes"));
        } else if unit.id == "slide/bs1/object/bc1/prefix" {
            unit.target = Some(plain("DOLLARS USD"));
        } else if unit.id == "slide/bs1/object/bc1/title" {
            unit.target = Some(plain(&"B".repeat(260)));
        }
    }
    let (translated, report) = apply_xliff(&course, &doc);
    assert!(
        report
            .too_long
            .contains(&"master/m1/object/mc1/suffix".to_owned()),
        "master chart limit must apply: {report:?}"
    );
    assert!(
        report
            .too_long
            .contains(&"slide/bs1/object/bc1/prefix".to_owned()),
        "bank layer chart prefix limit must apply: {report:?}"
    );
    assert!(
        report
            .too_long
            .contains(&"slide/bs1/object/bc1/title".to_owned()),
        "bank layer chart title limit must apply: {report:?}"
    );
    let ObjectKind::Chart { suffix, .. } = &translated.masters[0].objects[0].kind else {
        panic!("expected master chart");
    };
    assert_eq!(suffix.as_deref(), Some(" kg"));
    let chart_errors: Vec<_> = translated
        .validate()
        .into_iter()
        .filter(|i| {
            i.severity == Severity::Error
                && (i.path.contains("bc1")
                    || i.path.contains("suffix")
                    || i.path.contains("prefix")
                    || i.path.contains("title"))
        })
        .collect();
    assert!(chart_errors.is_empty(), "{chart_errors:?}");
}
