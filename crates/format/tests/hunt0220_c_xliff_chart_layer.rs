//! Hunt 0220 area C: XLIFF chart length limits for a chart on a layer.

use coursecraft_course::{Course, ObjectKind, Severity};
use coursecraft_format::xliff::{ParsedText, TextSegment, apply_xliff, export_xliff, parse_xliff};

fn course_with_layer_chart() -> Course {
    Course::from_json(
        &serde_json::json!({
            "schema_version": 1,
            "id": "xliff-layer-chart",
            "title": "Layer chart",
            "scenes": [{
                "id": "sc1",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "Slide",
                    "layers": [{
                        "id": "ly1",
                        "name": "Layer 1",
                        "objects": [{
                            "id": "c1",
                            "kind": {
                                "type": "chart",
                                "chart_kind": "column",
                                "title": "Sales",
                                "categories": ["Q1", "Q2"],
                                "series": [{ "name": "North", "values": [10.0, 20.0], "color": "#2F6FEB" }],
                                "prefix": "$",
                                "suffix": " kg"
                            },
                            "frame": { "x": 100.0, "y": 100.0, "w": 600.0, "h": 400.0 }
                        }]
                    }]
                }]
            }]
        })
        .to_string(),
    )
    .expect("valid course")
}

#[test]
fn hunt0220_c_xliff_chart_on_layer_ignores_length_limit() {
    let course = course_with_layer_chart();
    let exported = export_xliff(&course, "fr").expect("export");
    let mut doc = parse_xliff(exported.as_bytes()).expect("parse");
    assert!(
        doc.units.iter().any(|u| u.id == "slide/s1/object/c1/title"),
        "layer chart title unit must be exported"
    );
    let plain = |s: &str| ParsedText {
        segments: vec![TextSegment {
            text: s.to_owned(),
            run: None,
        }],
    };
    for unit in &mut doc.units {
        if unit.id == "slide/s1/object/c1/title" {
            unit.target = Some(plain(&"L".repeat(300)));
        } else if unit.id == "slide/s1/object/c1/suffix" {
            unit.target = Some(plain(" kilogrammes"));
        }
    }
    let (translated, report) = apply_xliff(&course, &doc);
    assert_eq!(
        report.too_long.len(),
        2,
        "both overlong layer chart fields must be skipped: {report:?}"
    );
    let ObjectKind::Chart { title, suffix, .. } =
        &translated.scenes[0].slides[0].layers[0].objects[0].kind
    else {
        panic!("expected chart");
    };
    assert_eq!(title.as_deref(), Some("Sales"));
    assert_eq!(suffix.as_deref(), Some(" kg"));
    let errors: Vec<_> = translated
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(
        errors.is_empty(),
        "translated course must stay valid: {errors:?}"
    );
}
