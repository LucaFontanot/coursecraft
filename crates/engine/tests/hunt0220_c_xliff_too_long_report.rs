//! Hunt 0220 area C: overlong chart translations are skipped but not reported.

use coursecraft_course::Course;
use coursecraft_engine::Session;
use serde_json::json;

#[test]
fn hunt0220_c_import_xliff_reports_too_long_chart_units() {
    let course = Course::from_json(
        &serde_json::json!({
            "schema_version": 1,
            "id": "xliff-too-long-report",
            "title": "Chart Report",
            "scenes": [{
                "id": "sc1",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "Slide",
                    "objects": [{
                        "id": "c1",
                        "kind": {
                            "type": "chart",
                            "chart_kind": "column",
                            "title": "Sales",
                            "categories": ["Q1"],
                            "series": [{ "name": "North", "values": [10.0], "color": "#2F6FEB" }],
                            "suffix": " kg"
                        },
                        "frame": { "x": 100.0, "y": 100.0, "w": 600.0, "h": 400.0 }
                    }]
                }]
            }]
        })
        .to_string(),
    )
    .expect("valid course");
    let mut s = Session::new(course);

    let exported = s
        .execute("course.export_xliff", &json!({ "target_language": "fr" }))
        .expect("export");
    let xml = exported.as_str().expect("xliff string");
    let needle = "<source> kg</source>";
    assert_eq!(xml.matches(needle).count(), 1, "one suffix unit");
    let translated = xml.replace(needle, "<source> kg</source><target> kilogrammes</target>");

    let reply = s
        .execute("course.import_xliff", &json!({ "xliff": translated }))
        .expect("import");
    let too_long = reply
        .get("too_long")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| {
            panic!("import reply must report skipped overlong chart units: {reply}")
        });
    assert!(
        too_long
            .iter()
            .any(|v| v.as_str() == Some("slide/s1/object/c1/suffix")),
        "too_long must name the skipped suffix unit: {too_long:?}"
    );
}
