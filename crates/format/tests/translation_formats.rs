//! Regression tests for XLIFF 1.2, XLIFF 2.0, and CSV translation parsing,
//! export, security checks, legacy chart IDs, and path object text.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;

use coursecraft_course::{Course, CourseLanguage, ObjectKind};
use coursecraft_format::languages::import_language;
use coursecraft_format::translation::parse_translation;
use coursecraft_format::translation_csv::{
    export_translation_csv, fill_translation_csv, parse_translation_csv,
};
use coursecraft_format::xliff::{
    MAX_UNIT_BYTES, apply_xliff, export_xliff, fill_xliff, parse_xliff, translation_units,
};
use coursecraft_format::xliff2::{export_xliff2, parse_xliff2};
use serde_json::json;

fn sample_course() -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "tr_test",
            "title": "Sample Course",
            "language": "en",
            "variables": [{ "name": "score", "value": 0 }],
            "scenes": [{
                "id": "sc1",
                "title": "Scene 1",
                "slides": [{
                    "id": "s1",
                    "title": "Slide 1",
                    "objects": [
                        {
                            "id": "t_runs",
                            "frame": { "x": 10.0, "y": 10.0, "w": 400.0, "h": 80.0 },
                            "kind": {
                                "type": "text",
                                "text": "Read this %score%!",
                                "runs": [
                                    { "text": "Read ", "bold": true },
                                    { "text": "this %score%!" }
                                ]
                            }
                        },
                        {
                            "id": "t_formula",
                            "frame": { "x": 10.0, "y": 100.0, "w": 400.0, "h": 80.0 },
                            "kind": {
                                "type": "text",
                                "text": "=SUM(A1:A2)"
                            }
                        }
                    ],
                    "question": {
                        "kind": "word_bank",
                        "prompt": "Complete the sentence.",
                        "choices": [],
                        "word_bank_text": "The cat {sat} on the {mat}.",
                        "word_bank_distractors": ["ran"]
                    }
                }]
            }]
        })
        .to_string(),
    )
    .expect("sample course parses")
}

#[test]
fn parse_translation_formats_accept_leading_utf8_bom() {
    let course = sample_course();

    let csv = export_translation_csv(&course).expect("csv");
    assert!(csv.starts_with('\u{feff}'));
    assert!(
        parse_translation_csv(&csv).is_ok(),
        "parse_translation_csv must accept its own UTF-8 BOM output"
    );

    let x12 = format!("\u{feff}{}", export_xliff(&course, "fr").expect("x12"));
    assert!(
        parse_xliff(x12.as_bytes()).is_ok(),
        "parse_xliff must accept leading UTF-8 BOM"
    );

    let x20 = format!("\u{feff}{}", export_xliff2(&course, "fr").expect("x20"));
    assert!(
        parse_xliff2(&x20).is_ok(),
        "parse_xliff2 must accept leading UTF-8 BOM"
    );
}

#[test]
fn xml_control_chars_via_numeric_char_ref_are_refused() {
    for entity in ["&#1;", "&#x0B;", "&#x1F;", "&#xFFFF;"] {
        let x12 = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2"><file source-language="en" target-language="fr"><body>
<trans-unit id="course/title"><source>A</source><target>Bad{entity}Text</target></trans-unit>
</body></file></xliff>"#
        );
        assert!(
            parse_xliff(x12.as_bytes()).is_err(),
            "XLIFF 1.2 accepted illegal control/nonchar via {entity}"
        );

        let x20 = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="2.0" srcLang="en" trgLang="fr"><file id="f1">
<unit id="u1" name="course/title"><segment><source>A</source><target>Bad{entity}Text</target></segment></unit>
</file></xliff>"#
        );
        assert!(
            parse_xliff2(&x20).is_err(),
            "XLIFF 2.0 accepted illegal control/nonchar via {entity}"
        );

        let csv_runs = format!(
            "id,format,source,target\r\nslide/s1/object/t_runs/text,runs,<g id=\"r0\">A</g>,<g id=\"r0\">Bad{entity}Text</g>\r\n"
        );
        assert!(
            parse_translation_csv(&csv_runs).is_err(),
            "CSV runs cell accepted illegal control/nonchar via {entity}"
        );
    }
}

#[test]
fn single_language_xliff_refuses_word_bank_with_dropped_or_broken_blanks() {
    let course = sample_course();
    for bad_target in [
        "Le chat {s'est assis} sur le tapis.",
        "Le chat {s'est assis} sur le {tapis.",
        "Le chat {} sur le {tapis}.",
    ] {
        let x12 = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2"><file source-language="en" target-language="fr"><body>
<trans-unit id="slide/s1/question/word_bank_text">
  <source>The cat {{sat}} on the {{mat}}.</source>
  <target>{bad_target}</target>
</trans-unit>
</body></file></xliff>"#
        );
        let doc = parse_translation(x12.as_bytes()).expect("parses");

        let mut multi = course.clone();
        multi.languages.push(CourseLanguage::new("fr"));
        let multi_report = import_language(&mut multi, "fr", &doc).expect("multi");
        assert_eq!(multi_report.applied, 0);
        assert_eq!(
            multi_report.placeholder_mismatch,
            vec!["slide/s1/question/word_bank_text"]
        );

        let (_, single_report) = apply_xliff(&course, &doc);
        assert_eq!(
            single_report.applied, 0,
            "accepted bad target {bad_target:?}"
        );
        assert_eq!(
            single_report.placeholder_mismatch,
            vec!["slide/s1/question/word_bank_text"]
        );
    }
}

#[test]
fn legacy_chart_ids_rewrite_in_xliff2_and_csv() {
    let course = Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "c",
            "title": "Course",
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [{
                    "id": "s1",
                    "title": "One",
                    "objects": [{
                        "id": "ch1",
                        "frame": { "x": 0.0, "y": 0.0, "w": 400.0, "h": 300.0 },
                        "kind": {
                            "type": "chart",
                            "chart_kind": "column",
                            "categories": ["North", "South"],
                            "series": [{ "name": "Sales", "values": [1.0, 2.0], "color": "#2F6FEB" }]
                        }
                    }]
                }]
            }]
        })
        .to_string(),
    )
    .expect("course");

    let x20 = r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="2.0" srcLang="en" trgLang="fr"><file id="f1">
<unit id="u1" name="slide/s1/object/ch1/chart/category/0"><segment><source>North</source><target>Nord</target></segment></unit>
</file></xliff>"#;
    let doc20 = parse_translation(x20.as_bytes()).expect("x20");
    let (_, rep20) = apply_xliff(&course, &doc20);
    assert_eq!(rep20.applied, 1, "XLIFF 2.0: {rep20:?}");

    let csv = "id,format,source,target\r\nslide/s1/object/ch1/chart/category/0,,North,Nord\r\n";
    let doc_csv = parse_translation(csv.as_bytes()).expect("csv");
    let (_, rep_csv) = apply_xliff(&course, &doc_csv);
    assert_eq!(rep_csv.applied, 1, "CSV: {rep_csv:?}");
}

#[test]
fn path_object_and_state_extra_text_are_translatable() {
    let course = Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "c",
            "title": "Course",
            "scenes": [{
                "id": "sc1",
                "title": "Main",
                "slides": [{
                    "id": "s1",
                    "title": "One",
                    "objects": [{
                        "id": "p1",
                        "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 100.0 },
                        "kind": {
                            "type": "path",
                            "points": [{ "x": 0.0, "y": 0.0 }, { "x": 100.0, "y": 0.0 }, { "x": 100.0, "y": 50.0 }],
                            "closed": true,
                            "outline": { "color": "#000000", "width": 1.0 },
                            "text": { "text": "Path label text" }
                        },
                        "states": [{
                            "name": "hover",
                            "extras": [{
                                "id": "ex1",
                                "frame": { "x": 0.0, "y": 0.0, "w": 50.0, "h": 50.0 },
                                "kind": {
                                    "type": "path",
                                    "points": [{ "x": 0.0, "y": 0.0 }, { "x": 50.0, "y": 0.0 }, { "x": 50.0, "y": 50.0 }],
                                    "closed": true,
                                    "outline": { "color": "#000000", "width": 1.0 },
                                    "text": { "text": "Extra path text" }
                                }
                            }]
                        }]
                    }]
                }]
            }]
        })
        .to_string(),
    )
    .expect("course");

    let units = translation_units(&course, "fr");
    assert!(
        units
            .iter()
            .any(|u| u.id == "slide/s1/object/p1/text" && u.source == "Path label text")
    );
    assert!(
        units
            .iter()
            .any(|u| u.id == "slide/s1/object/p1/state/hover/extra/ex1/text"
                && u.source == "Extra path text")
    );

    let x12 = r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2"><file source-language="en" target-language="fr"><body>
<trans-unit id="slide/s1/object/p1/text"><source>Path label text</source><target>Texte du dessin</target></trans-unit>
<trans-unit id="slide/s1/object/p1/state/hover/extra/ex1/text"><source>Extra path text</source><target>Texte additionnel</target></trans-unit>
</body></file></xliff>"#;
    let doc = parse_xliff(x12.as_bytes()).expect("xliff");
    let (translated, rep) = apply_xliff(&course, &doc);
    assert_eq!(rep.applied, 2, "{rep:?}");
    let obj = &translated.scenes[0].slides[0].objects[0];
    if let ObjectKind::Path { path } = &obj.kind {
        assert_eq!(path.text.as_ref().unwrap().text, "Texte du dessin");
    } else {
        panic!("expected path");
    }
    if let coursecraft_course::StateExtraKind::Path { path } = &obj.states[0].extras[0].kind {
        assert_eq!(path.text.as_ref().unwrap().text, "Texte additionnel");
    } else {
        panic!("expected path extra");
    }
}

#[test]
fn csv_export_with_heavy_formula_guards_reimports_cleanly() {
    let mut course = sample_course();
    let guarded_heavy = ";=".repeat(90_000);
    assert!(guarded_heavy.len() < MAX_UNIT_BYTES);
    if let ObjectKind::Text { text, .. } = &mut course.scenes[0].slides[0].objects[1].kind {
        *text = guarded_heavy.clone();
    }
    let csv = export_translation_csv(&course).expect("csv export");
    let parsed = parse_translation(csv.as_bytes()).expect("exported CSV parses");
    let unit = parsed
        .units
        .iter()
        .find(|u| u.id == "slide/s1/object/t_formula/text")
        .expect("unit");
    assert_eq!(unit.source.text(), guarded_heavy);
}

#[test]
fn fill_translation_csv_rejects_malformed_target_markers() {
    let course = sample_course();
    let mut targets = BTreeMap::new();
    targets.insert(
        "slide/s1/object/t_runs/text".to_owned(),
        "<g id=\"r0\">unclosed".to_owned(),
    );
    assert!(fill_translation_csv(&course, "fr", &targets).is_err());
}

/// A course title with all three kinds of line end.
fn line_end_course() -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1, "id": "c", "title": "one\r\ntwo\rthree\nfour",
            "scenes": [{ "id": "sc", "title": "S", "slides": [{
                "id": "s1", "title": "Slide",
                "objects": [{
                    "id": "t", "frame": { "x": 0, "y": 0, "w": 100, "h": 50 },
                    "kind": { "type": "text", "text": "a\r\nb", "runs": [
                        { "text": "a\r\n" }, { "text": "b" }
                    ] }
                }]
            }] }]
        })
        .to_string(),
    )
    .expect("course")
}

fn further_languages(course: &mut Course) {
    course.languages.push(CourseLanguage::new("fr"));
}

#[test]
fn xliff_1_2_keeps_carriage_returns_through_a_parser_that_normalizes_line_ends() {
    let course = line_end_course();
    let targets = BTreeMap::from([("course/title".to_owned(), "un\r\ndeux".to_owned())]);
    let file = fill_xliff(&course, "fr", &targets).expect("export");
    // XML 1.0 makes every written carriage return a line feed before it is read.
    assert!(!file.contains('\r'), "{file:?}");
    assert!(file.contains("one&#13;\ntwo&#13;three"), "{file}");
    let doc = parse_xliff(file.as_bytes()).expect("parse");
    let title = doc
        .units
        .iter()
        .find(|unit| unit.id == "course/title")
        .expect("title");
    assert_eq!(title.source.text(), course.title);
    assert_eq!(title.target.as_ref().expect("target").text(), "un\r\ndeux");
}

#[test]
fn a_source_that_differs_only_in_line_ends_is_unchanged() {
    let course = line_end_course();
    let targets: BTreeMap<String, String> = [
        ("course/title", "un"),
        (
            "slide/s1/object/t/text",
            "<g id=\"r0\">x</g><g id=\"r1\">y</g>",
        ),
    ]
    .into_iter()
    .map(|(id, text)| (id.to_owned(), text.to_owned()))
    .collect();
    // As a parser reads a file that wrote the line ends as they were.
    let flattened = |file: String| {
        file.replace("&#13;\n", "\n")
            .replace("&#13;", "\n")
            .replace("\r\n", "\n")
            .replace('\r', "\n")
    };
    let old_1_2 = flattened(fill_xliff(&course, "fr", &targets).expect("1.2"));
    let old_2_0 = flattened(export_xliff2(&course, "fr").expect("2.0"))
        .replace("</source>", "</source><target>un</target>");
    let old_csv = flattened(fill_translation_csv(&course, "fr", &targets).expect("csv"));
    for doc in [
        parse_xliff(old_1_2.as_bytes()).expect("1.2"),
        parse_xliff2(&old_2_0).expect("2.0"),
        parse_translation_csv(&old_csv).expect("csv"),
    ] {
        let (_, report) = apply_xliff(&course, &doc);
        assert_eq!(report.source_changed, Vec::<String>::new());
        assert!(report.applied > 0);

        let mut further = course.clone();
        further_languages(&mut further);
        let report = import_language(&mut further, "fr", &doc).expect("import");
        assert_eq!(report.source_changed, Vec::<String>::new());
        assert!(report.applied > 0);
        // The stored source is the course's own text, so nothing reads as out of date.
        let stored = &further.languages[0].texts["course/title"];
        assert_eq!(stored.source, course.title);
    }
}
