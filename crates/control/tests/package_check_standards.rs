//! Package checker regression tests for Common Cartridge, broken Web/LTI/xAPI/cmi5
//! and corrupt Review packages.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{Cursor, Write};
use std::sync::Arc;

use coursecraft_control::{Limits, check_package};
use coursecraft_course::Course;
use coursecraft_publish::{
    PackageFile, PackageInput, PackageStandard, ReviewOptions, build_package_standard,
    build_review_files,
};
use serde_json::json;

fn zip_files(files: &[PackageFile]) -> Vec<u8> {
    let mut buf = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts = zip::write::SimpleFileOptions::default();
        for f in files {
            zip.start_file(&f.path, opts).expect("start");
            zip.write_all(&f.bytes).expect("write");
        }
        zip.finish().expect("finish");
    }
    buf.into_inner()
}

fn minimal_course() -> Course {
    serde_json::from_value(json!({
        "schema_version": 1,
        "id": "pkg-check-course",
        "title": "Check Package Test",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 3000,
                "objects": [{
                    "id": "t1",
                    "kind": { "type": "text", "text": "Hello", "style": { "font": "Inter", "size": 20, "color": "#111111" } },
                    "frame": { "x": 10, "y": 10, "w": 200, "h": 50 }
                }],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Pick one",
                    "points": 10,
                    "choices": [
                        { "id": "c1", "text": "Alpha", "correct": true },
                        { "id": "c2", "text": "Beta", "correct": false }
                    ]
                }
            }]
        }]
    }))
    .expect("course")
}

fn player_files() -> Vec<PackageFile> {
    vec![
        PackageFile {
            path: "index.html".to_owned(),
            bytes: Arc::from(
                include_bytes!("../../../apps/coursecraft-player/index.html").as_slice(),
            ),
        },
        PackageFile {
            path: "loading_guard.js".to_owned(),
            bytes: Arc::from(
                include_bytes!("../../../apps/coursecraft-player/loading_guard.js").as_slice(),
            ),
        },
        PackageFile {
            path: "coursecraft-player.js".to_owned(),
            bytes: Arc::from(b"export function run() {}\n".as_slice()),
        },
        PackageFile {
            path: "coursecraft-player_bg.wasm".to_owned(),
            bytes: Arc::from(b"\0asm\x01\0\0\0".as_slice()),
        },
    ]
}

#[test]
fn check_package_accepts_valid_common_cartridge_and_catches_broken_ones() {
    let course = minimal_course();
    let json_text = course.to_json_compact().expect("json");
    let player = player_files();
    let no_media = |_: &str| -> Option<Arc<[u8]>> { None };
    let input = PackageInput {
        course: &course,
        course_json: &json_text,
        player_files: &player,
        media: &no_media,
        transcoder: None,
        progress: None,
        cancel: None,
    };

    let files = build_package_standard(&input, PackageStandard::Cartridge).expect("cartridge");
    let report = check_package(Cursor::new(zip_files(&files)), &Limits::default());
    assert!(report.ready, "{}", report.to_text());
    assert_eq!(report.standard.as_deref(), Some("cartridge"));
    assert_eq!(report.findings, []);

    // Removing a referenced quiz XML file makes the cartridge not ready.
    let mut missing_qti = files.clone();
    missing_qti.retain(|f| !f.path.ends_with("assessment.xml"));
    assert!(missing_qti.len() < files.len());
    let missing_report = check_package(Cursor::new(zip_files(&missing_qti)), &Limits::default());
    assert!(!missing_report.ready, "{}", missing_report.to_text());
    assert_eq!(missing_report.standard.as_deref(), Some("cartridge"));

    // Corrupting the QTI XML makes the cartridge not ready.
    let mut bad_qti = files;
    for f in &mut bad_qti {
        if f.path.ends_with("assessment.xml") {
            f.bytes = Arc::from(b"<questestinterop><unclosed>".as_slice());
        }
    }
    let bad_qti_report = check_package(Cursor::new(zip_files(&bad_qti)), &Limits::default());
    assert!(!bad_qti_report.ready, "{}", bad_qti_report.to_text());
}

#[test]
fn check_package_catches_missing_player_files_and_empty_or_corrupt_pages() {
    let course = minimal_course();
    let json_text = course.to_json_compact().expect("json");
    let player = player_files();
    let no_media = |_: &str| -> Option<Arc<[u8]>> { None };
    let input = PackageInput {
        course: &course,
        course_json: &json_text,
        player_files: &player,
        media: &no_media,
        transcoder: None,
        progress: None,
        cancel: None,
    };

    // Web, LTI, xAPI and cmi5 packages without player .wasm/.js must not be ready.
    for std in [
        PackageStandard::Web,
        PackageStandard::Lti,
        PackageStandard::Xapi(coursecraft_xapi::Flavor::Xapi),
        PackageStandard::Xapi(coursecraft_xapi::Flavor::Cmi5),
    ] {
        let mut files = build_package_standard(&input, std).expect("build");
        files.retain(|f| !f.path.ends_with(".wasm") && !f.path.ends_with(".js"));
        let report = check_package(Cursor::new(zip_files(&files)), &Limits::default());
        assert!(!report.ready, "{std:?}: {}", report.to_text());
    }

    // Empty 0-byte index.html must not be ready.
    let mut empty_index = build_package_standard(&input, PackageStandard::Web).expect("web");
    for f in &mut empty_index {
        if f.path == "index.html" {
            f.bytes = Arc::from(b"".as_slice());
        }
    }
    let empty_report = check_package(Cursor::new(zip_files(&empty_index)), &Limits::default());
    assert!(!empty_report.ready, "{}", empty_report.to_text());

    // Review package with 0-byte review.html and invalid marker JSON must not be ready.
    let broken_review = vec![
        PackageFile {
            path: "coursecraft-review.json".to_owned(),
            bytes: Arc::from(b"not json at all {{{".as_slice()),
        },
        PackageFile {
            path: "review.html".to_owned(),
            bytes: Arc::from(b"".as_slice()),
        },
    ];
    let review_report = check_package(Cursor::new(zip_files(&broken_review)), &Limits::default());
    assert!(!review_report.ready, "{}", review_report.to_text());

    // Valid review package remains ready.
    let good_review =
        build_review_files(&input, &|_| None, &ReviewOptions::default()).expect("review");
    let good_report = check_package(
        Cursor::new(zip_files(&good_review.files)),
        &Limits::default(),
    );
    assert!(good_report.ready, "{}", good_report.to_text());
    assert_eq!(good_report.standard.as_deref(), Some("review"));
}

#[test]
fn a_page_of_another_tool_may_use_any_encoding_but_not_be_empty() {
    let manifest = r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest identifier="other" version="1.0" xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
<metadata><schema>ADL SCORM</schema><schemaversion>1.2</schemaversion></metadata>
<organizations default="o1"><organization identifier="o1"><title>Other</title>
<item identifier="i1" identifierref="r1"><title>Page</title></item></organization></organizations>
<resources><resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="index.html"><file href="index.html"/></resource></resources>
</manifest>"#;
    let launch_findings = |page: &[u8]| {
        let zip = zip_files(&[
            PackageFile {
                path: "imsmanifest.xml".to_owned(),
                bytes: Arc::from(manifest.as_bytes()),
            },
            PackageFile {
                path: "index.html".to_owned(),
                bytes: Arc::from(page),
            },
        ]);
        let report = check_package(Cursor::new(zip), &Limits::default());
        report
            .findings
            .iter()
            .filter(|f| f.rule == "PKG-LAUNCH")
            .count()
    };
    // "caf\u{e9}" as Windows-1252 writes it.
    assert_eq!(launch_findings(b"<html><body>caf\xe9</body></html>"), 0);
    assert_eq!(launch_findings(b""), 1);
}
