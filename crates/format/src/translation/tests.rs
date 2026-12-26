use std::collections::BTreeMap;

use coursecraft_course::Course;

use super::*;
use crate::review_csv::{RecordParser, ReviewCsvLimits};
use crate::xliff::{
    MAX_UNIT_BYTES, MAX_UNITS, ParsedText, XliffUnit, apply_xliff, translation_units,
};

const FORMATS: [TranslationFormat; 3] = [
    TranslationFormat::Xliff12,
    TranslationFormat::Xliff2,
    TranslationFormat::Csv,
];

/// A course with formula-like, markup-like, multi-line and styled texts.
fn course() -> Course {
    serde_json::from_value(serde_json::json!({
        "schema_version": 1, "id": "c", "title": "=1+1", "language": "en",
        "glossary": [
            {"id": "g1", "term": "-dash", "definition": "'=quoted"},
            {"id": "g2", "term": "@at %name%", "definition": "+plus, \"q\"; a\nb"},
            {"id": "g3", "term": "<g id=\"r0\">x</g>", "definition": " a & b &amp; "}
        ],
        "scenes": [{"id": "sc", "title": "One", "slides": [{"id": "s", "title": "Slide",
            "objects": [{"id": "o", "name": "Text",
                "frame": {"x": 0, "y": 0, "w": 100, "h": 20},
                "kind": {"type": "text", "text": "Big & small",
                    "runs": [{"text": "Big ", "bold": true}, {"text": "& small"}]}}]
        }]}]
    }))
    .expect("course")
}

#[test]
fn every_format_has_the_same_units_and_reads_them_back_unchanged() {
    let course = course();
    let ids: Vec<String> = translation_units(&course, "fr")
        .into_iter()
        .map(|unit| unit.id)
        .collect();
    for format in FORMATS {
        let text = export_translation(&course, "fr", format).expect("export");
        let doc = parse_translation(text.as_bytes()).expect("parse");
        let read: Vec<String> = doc.units.iter().map(|unit| unit.id.clone()).collect();
        assert_eq!(read, ids, "{format:?}");
        let (out, report) = apply_xliff(&course, &doc);
        assert_eq!(report.source_changed, Vec::<String>::new(), "{format:?}");
        assert_eq!(report.unknown_ids, Vec::<String>::new(), "{format:?}");
        assert_eq!(report.missing_target, ids, "{format:?}");
        assert_eq!(out, course, "{format:?}");
    }
}

/// Fill every target with its source and apply: the course stays the same.
#[test]
fn a_target_that_copies_the_source_applies_without_change() {
    let course = course();
    let text = export_translation(&course, "fr", TranslationFormat::Csv).expect("export");
    let mut doc = parse_translation(text.as_bytes()).expect("parse");
    for unit in &mut doc.units {
        unit.target = Some(unit.source.clone());
    }
    let (out, report) = apply_xliff(&course, &doc);
    assert_eq!(report.applied, doc.units.len());
    assert_eq!(out, course);
}

#[test]
fn csv_guards_formula_cells() {
    let text = export_translation(&course(), "fr", TranslationFormat::Csv).expect("export");
    assert!(text.starts_with("\u{feff}id,format,source,target\r\n"));
    assert!(text.contains("\r\ncourse/title,,'=1+1,\r\n"), "{text}");
    assert!(text.contains(",'-dash,"), "{text}");
    assert!(text.contains(",''=quoted,"), "{text}");
}

#[test]
fn csv_applies_semicolon_tab_and_utf16_files() {
    let course = course();
    let csv = "ID;Source;Target\n\ncourse/title;'=1+1;'=2\n";
    let tabs = "id\tsource\ttarget\ncourse/title\t=1+1\t=2\n";
    let utf16: Vec<u8> = std::iter::once(0xfeff_u16)
        .chain(tabs.encode_utf16())
        .flat_map(u16::to_le_bytes)
        .collect();
    for bytes in [csv.as_bytes(), utf16.as_slice()] {
        let (out, report) = apply_xliff(&course, &parse_translation(bytes).expect("parse"));
        assert_eq!(report.applied, 1);
        assert_eq!(out.title, "=2");
    }
}

#[test]
fn csv_runs_are_read_from_their_markers() {
    let csv = "id,format,source,target\r\nx,runs,\"<g id=\"\"r0\"\">Big </g><g id=\"\"r1\"\">&amp; small</g>\",\"<g id=\"\"r1\"\">petit</g> <g id=\"\"r0\"\">Grand</g>\"\r\n";
    let doc = parse_translation(csv.as_bytes()).expect("parse");
    assert_eq!(doc.units[0].source.text(), "Big & small");
    let target = doc.units[0].target.as_ref().expect("target");
    let runs: Vec<Option<usize>> = target.segments.iter().map(|part| part.run).collect();
    assert_eq!(runs, [Some(1), None, Some(0)]);
}

#[test]
fn hostile_csv_is_refused() {
    let long = "a".repeat(MAX_UNIT_BYTES + 1);
    let cases = [
        ("id,source\n".to_owned(), "target column"),
        ("id,source,target\n,a,b\n".to_owned(), "no id"),
        ("id,source,target\nx,\"a,b\n".to_owned(), "never closed"),
        (
            "id,source,target\nx,\u{1},b\n".to_owned(),
            "control character",
        ),
        (String::new(), "header"),
        (format!("id,source,target\nx,{long},\n"), "too large"),
        (format!("id,source,target\nx,{long}{long},\n"), "too large"),
    ];
    for (csv, want) in cases {
        let error = parse_translation(csv.as_bytes()).expect_err(want);
        assert!(error.to_string().contains(want), "{error} / {want}");
    }
    let rows = "x,a,\n".repeat(MAX_UNITS + 1);
    assert_eq!(
        parse_translation(format!("id,source,target\n{rows}").as_bytes()),
        Err(XliffError::TooManyUnits)
    );
}

fn xliff2(body: &str) -> String {
    format!(
        "\u{feff}<?xml version=\"1.0\"?><xliff xmlns=\"urn:oasis:names:tc:xliff:document:2.0\" version=\"2.0\" srcLang=\"en\" trgLang=\"fr\"><file id=\"f\">{body}</file></xliff>"
    )
}

#[test]
fn xliff2_as_a_translation_tool_returns_it() {
    let body = r##"<group id="g"><unit id="u1" name="course/title"><notes><note>n</note></notes>
        <mtc:matches xmlns:mtc="urn:oasis:names:tc:xliff:matches:2.0"><mtc:match ref="#1"><source>no</source><target>no</target></mtc:match></mtc:matches>
        <segment state="translated">
          <source>One. </source>
          <target>Un. </target>
        </segment>
        <ignorable><source> </source></ignorable>
        <segment state="translated"><source>Two<cp hex="0009"/></source><target><mrk id="m">Deux</mrk><cp hex="0009"/></target></segment>
      </unit></group>
      <unit id="slide/s/title"><segment><source>Slide</source><target>Diapo</target></segment><segment><source>more</source></segment></unit>
      <unit id="u3" name="scene/sc/title"><segment state="initial"><source>One</source><target>One</target></segment></unit>"##;
    let doc = parse_translation(xliff2(body).as_bytes()).expect("parse");
    assert_eq!(doc.target_language, "fr");
    let got: BTreeMap<&str, (String, Option<String>)> = doc
        .units
        .iter()
        .map(|unit| {
            (
                unit.id.as_str(),
                (
                    unit.source.text(),
                    unit.target.as_ref().map(ParsedText::text),
                ),
            )
        })
        .collect();
    assert_eq!(
        got["course/title"],
        ("One.  Two\t".to_owned(), Some("Un.  Deux\t".to_owned()))
    );
    assert_eq!(got["slide/s/title"], ("Slidemore".to_owned(), None));
    assert_eq!(got["scene/sc/title"], ("One".to_owned(), None));
}

#[test]
fn xliff2_keeps_runs() {
    let course = course();
    let text = export_translation(&course, "fr", TranslationFormat::Xliff2).expect("export");
    assert!(text.contains(r#"<pc id="r0">Big </pc><pc id="r1">&amp; small</pc>"#));
    let text = text.replace(
        "&amp; small</pc></source>",
        "&amp; small</pc></source><target><pc id=\"r1\">petit</pc> <pc id=\"r0\">Grand</pc></target>",
    );
    let (out, report) = apply_xliff(&course, &parse_translation(text.as_bytes()).expect("parse"));
    assert_eq!(report.applied, 1, "{report:?}");
    let json = serde_json::to_string(&out).expect("json");
    assert!(json.contains("petit Grand"), "{json}");
}

#[test]
fn hostile_xliff2_is_refused() {
    let unit = |inner: &str| xliff2(&format!("<unit id=\"a\"><segment>{inner}</segment></unit>"));
    assert_eq!(
        parse_translation(b"<!DOCTYPE x><xliff version=\"2.0\"/>"),
        Err(XliffError::Doctype)
    );
    let deep = xliff2(&"<group>".repeat(40));
    assert_eq!(parse_translation(deep.as_bytes()), Err(XliffError::TooDeep));
    let long = unit(&format!(
        "<source>{}</source>",
        "a".repeat(MAX_UNIT_BYTES + 1)
    ));
    assert_eq!(
        parse_translation(long.as_bytes()),
        Err(XliffError::UnitTooLarge)
    );
    for bad in [
        xliff2("<unit id=\"a\">"),
        unit("<source>a</source><target order=\"2\">b</target>"),
        unit("<source><cp hex=\"zz\"/></source>"),
        unit("<source><cp hex=\"0001\"/></source>"),
        unit("<source>&nope;</source>"),
    ] {
        assert!(
            matches!(parse_translation(bad.as_bytes()), Err(XliffError::Xml(_))),
            "{bad}"
        );
    }
    assert_eq!(
        parse_translation(xliff2("<unit><segment/></unit>").as_bytes()),
        Err(XliffError::MissingId)
    );
}

/// Texts a spreadsheet could run as a formula once it splits a cell, and texts
/// that already hold the guard character.
const RISKY: [&str; 16] = [
    "x;=1+1;y",
    "a\t=1",
    "a\n=1",
    "a\r\n+1",
    "a;  -1",
    "a; \"@x\"",
    "\t=1",
    "';=1",
    "a;'=1",
    "a;''=1",
    "a;' =1",
    "'",
    "''-x",
    "don't; 'quote'",
    "&;=1",
    " =1",
];

fn risky_course() -> Course {
    let mut course = course();
    let entry = course.glossary[0].clone();
    course.glossary = RISKY
        .iter()
        .enumerate()
        .map(|(index, text)| {
            let mut entry = entry.clone();
            entry.id = format!("r{index}");
            entry.term = (*text).to_owned();
            entry.definition = format!("{text};{text}");
            entry
        })
        .collect();
    course
}

/// What a spreadsheet that splits at `;`, tab and line breaks would see.
fn assert_no_formula(csv: &str) {
    for piece in csv.split([';', '\t', '\r', '\n']) {
        let piece = piece.trim_start_matches([' ', '"']);
        assert!(!piece.starts_with(['=', '+', '-', '@']), "{piece:?}");
    }
}

fn assert_unchanged(course: &Course, csv: &str) {
    let mut doc = parse_translation(csv.as_bytes()).expect("parse");
    for unit in &mut doc.units {
        unit.target = Some(unit.source.clone());
    }
    let (out, report) = apply_xliff(course, &doc);
    assert_eq!(report.source_changed, Vec::<String>::new());
    assert_eq!(report.applied, doc.units.len());
    assert_eq!(&out, course);
}

#[test]
fn csv_leaves_no_formula_for_a_spreadsheet_to_find() {
    let course = risky_course();
    let csv = export_translation(&course, "fr", TranslationFormat::Csv).expect("export");
    assert_no_formula(&csv);
    assert!(csv.contains("x;'=1+1;y"), "{csv}");
    assert_unchanged(&course, &csv);
}

/// The same rows saved again with `;` and with tab, with and without the mark.
#[test]
fn csv_saved_again_with_another_separator_reads_the_same() {
    let course = risky_course();
    let csv = export_translation(&course, "fr", TranslationFormat::Csv).expect("export");
    let mut rows = Vec::new();
    RecordParser::parse(
        csv.trim_start_matches('\u{feff}'),
        ',',
        &ReviewCsvLimits::default(),
        |_, record| {
            rows.push(record.fields);
            Ok(())
        },
    )
    .expect("records");
    for separator in [";", "\t"] {
        for mark in ["", "\u{feff}"] {
            let mut saved = mark.to_owned();
            for row in &rows {
                let cells: Vec<String> = row
                    .iter()
                    .map(|cell| format!("\"{}\"", cell.replace('"', "\"\"")))
                    .collect();
                saved.push_str(&cells.join(separator));
                saved.push_str("\r\n");
            }
            assert_unchanged(&course, &saved);
        }
    }
}

fn xliff2_unit(body: &str) -> XliffUnit {
    let text = format!(
        "<xliff xmlns=\"urn:oasis:names:tc:xliff:document:2.0\" version=\"2.0\" srcLang=\"en\">\
         <file id=\"f\"><unit id=\"u1\" name=\"course/title\">{body}</unit></file></xliff>"
    );
    let mut doc = parse_translation(text.as_bytes()).expect("parse");
    assert_eq!(doc.units.len(), 1);
    doc.units.remove(0)
}

#[test]
fn an_empty_xliff2_target_is_a_missing_target() {
    for empty in ["<target/>", "<target></target>", "<target> </target>"] {
        let unit = xliff2_unit(&format!(
            "<segment><source>One. </source><target>Uno. </target></segment>\
             <segment><source>Two.</source>{empty}</segment>"
        ));
        assert_eq!(unit.source.text(), "One. Two.");
        assert!(unit.target.is_none(), "{empty}");
    }
}

#[test]
fn a_run_split_across_segments_stays_one_run() {
    let unit = xliff2_unit(
        "<segment><source><sc id=\"r0\"/>Read this. </source>\
         <target><sc id=\"r0\"/>Leggi. </target></segment>\
         <segment><source>Then stop.<ec startRef=\"r0\"/> Bye</source>\
         <target>Poi fermati.<ec startRef=\"r0\"/> Ciao</target></segment>",
    );
    let target = unit.target.expect("target");
    let runs: Vec<(&str, Option<usize>)> = target
        .segments
        .iter()
        .map(|part| (part.text.as_str(), part.run))
        .collect();
    assert_eq!(runs, [("Leggi. Poi fermati.", Some(0)), (" Ciao", None)]);
    assert_eq!(unit.source.segments.len(), 2);
}

#[test]
fn unmatched_xliff2_codes_refuse_the_unit() {
    for target in [
        "<sc id=\"r0\"/>Uno",
        "Uno<ec startRef=\"r0\"/>",
        "<sc id=\"r0\"/>Uno<ec startRef=\"r1\"/>",
    ] {
        let unit = xliff2_unit(&format!(
            "<segment><source>One</source><target>{target}</target></segment>"
        ));
        assert!(unit.target.is_none(), "{target}");
    }
}
