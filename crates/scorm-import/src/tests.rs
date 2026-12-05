#![allow(clippy::unwrap_used, clippy::expect_used)]

use craft_zip::{Compression, Writer};

use crate::package::{Package, resolve};
use crate::{ImportKind, Limits, ScormImportError, import_scorm, looks_like_scorm};
use coursecraft_course::media_references;

const HELLO: &str = include_str!("../../../examples/hello-course/course.json");
const REFERENCE: &str = include_str!("../../../examples/reference-course/course.json");

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, data) in files {
        w.add(name, data, Compression::Deflated).unwrap();
    }
    w.finish().unwrap()
}

#[test]
fn not_a_zip_is_refused() {
    assert_eq!(
        import_scorm(b"hello", "T").unwrap_err(),
        ScormImportError::NotAZip
    );
}

#[test]
fn zip_without_manifest_is_refused() {
    let bytes = zip(&[("index.html", b"<p>x</p>")]);
    assert_eq!(
        import_scorm(&bytes, "T").unwrap_err(),
        ScormImportError::NoManifest
    );
}

#[test]
fn manifest_only_package_is_empty_for_now() {
    let bytes = zip(&[("imsmanifest.xml", b"<manifest/>")]);
    assert_eq!(
        import_scorm(&bytes, "T").unwrap_err(),
        ScormImportError::Empty
    );
}

#[test]
fn looks_like_scorm_needs_a_root_manifest() {
    assert!(looks_like_scorm(&zip(&[(
        "imsmanifest.xml",
        b"<manifest/>"
    )])));
    assert!(!looks_like_scorm(&zip(&[(
        "sub/imsmanifest.xml",
        b"<manifest/>"
    )])));
    assert!(!looks_like_scorm(b"hello"));
}

#[test]
fn highly_compressible_package_is_refused() {
    let zeros = vec![0u8; 40 * 1024 * 1024];
    let bytes = zip(&[("imsmanifest.xml", b"<manifest/>"), ("big.bin", &zeros)]);
    assert!(bytes.len() < 1024 * 1024);
    assert_eq!(
        import_scorm(&bytes, "T").unwrap_err(),
        ScormImportError::Limit("expansion ratio")
    );
}

#[test]
fn part_and_entry_limits_are_enforced() {
    let bytes = zip(&[("a.txt", &[1u8; 5000]), ("b.txt", b"x")]);
    let small_part = Limits {
        max_part_bytes: 100,
        ..Limits::default()
    };
    assert!(matches!(
        Package::open(&bytes, &small_part),
        Err(ScormImportError::Limit("part size"))
    ));
    let few = Limits {
        max_entries: 1,
        ..Limits::default()
    };
    assert!(matches!(
        Package::open(&bytes, &few),
        Err(ScormImportError::Limit("entry count"))
    ));
}

#[test]
fn package_reads_entries() {
    let bytes = zip(&[("a/b.txt", b"hi")]);
    let p = Package::open(&bytes, &Limits::default()).unwrap();
    assert_eq!(p.get("a/b.txt"), Some(&b"hi"[..]));
    assert_eq!(p.get("a/c.txt"), None);
    assert_eq!(p.paths().collect::<Vec<_>>(), vec!["a/b.txt"]);
}

#[test]
fn resolve_stays_inside_the_package() {
    assert_eq!(resolve("a/b.html", "../c.png").as_deref(), Some("c.png"));
    assert_eq!(resolve("a/b.html", "../../c.png"), None);
    assert_eq!(
        resolve("a/b.html", "d/e.png?x=1#y").as_deref(),
        Some("a/d/e.png")
    );
    assert_eq!(resolve("b.html", "./c.png").as_deref(), Some("c.png"));
    assert_eq!(resolve("a/b.html", "https://x/y.png"), None);
    assert_eq!(resolve("a/b.html", "C:/x"), None);
    assert_eq!(resolve("a/b.html", "/x.png"), None);
    assert_eq!(resolve("a/b.html", "a\\b.png"), None);
    assert_eq!(resolve("a/b.html", "a\u{0}b.png"), None);
    assert_eq!(resolve("a/b.html", ""), None);
}

#[test]
fn find_falls_back_to_case_insensitive() {
    let bytes = zip(&[("Index.HTML", b"x")]);
    let p = Package::open(&bytes, &Limits::default()).unwrap();
    assert_eq!(p.find("index.html?x=1"), Some("Index.HTML"));
    assert_eq!(p.find("Index.HTML#top"), Some("Index.HTML"));
    assert_eq!(p.find("other.html"), None);
}

/// A published package, built by hand: manifest, `course.json`, and every media file.
fn published(course_json: &str) -> Vec<u8> {
    let course = coursecraft_course::Course::from_json(course_json).unwrap();
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (
            "imsmanifest.xml".into(),
            b"<manifest><schemaversion>1.2</schemaversion></manifest>".to_vec(),
        ),
        ("course.json".into(), course_json.as_bytes().to_vec()),
    ];
    for r in media_references(&course) {
        if r.src.ends_with('/') {
            files.push((format!("media/{}index.html", r.src), b"<p>w</p>".to_vec()));
        } else if !files.iter().any(|(n, _)| *n == format!("media/{}", r.src)) {
            files.push((format!("media/{}", r.src), r.src.as_bytes().to_vec()));
        }
    }
    let refs: Vec<(&str, &[u8])> = files
        .iter()
        .map(|(n, d)| (n.as_str(), d.as_slice()))
        .collect();
    zip(&refs)
}

#[test]
fn published_package_is_restored_exactly() {
    let imported = import_scorm(&published(HELLO), "T").unwrap();
    assert_eq!(imported.report.kind, ImportKind::Restored);
    assert_eq!(
        imported.report.scorm_version,
        Some(crate::ScormVersion::V12)
    );
    let source = coursecraft_course::Course::from_json(HELLO).unwrap();
    assert_eq!(
        serde_json::to_value(&imported.course).unwrap(),
        serde_json::to_value(&source).unwrap()
    );
    assert!(imported.report.notes.is_empty());
}

#[test]
fn published_media_comes_back_under_the_course_names() {
    let imported = import_scorm(&published(REFERENCE), "T").unwrap();
    let course = coursecraft_course::Course::from_json(REFERENCE).unwrap();
    let mut want: Vec<String> = media_references(&course)
        .into_iter()
        .filter(|r| !r.src.ends_with('/'))
        .map(|r| r.src)
        .collect();
    want.sort();
    want.dedup();
    assert!(!want.is_empty());
    let mut got: Vec<String> = imported
        .media
        .iter()
        .filter(|(k, _)| !k.starts_with("web/"))
        .map(|(k, _)| k.clone())
        .collect();
    got.sort();
    assert_eq!(got, want);
    assert!(
        imported.report.notes.is_empty(),
        "{:?}",
        imported.report.notes
    );
    for (k, bytes) in &imported.media {
        if !k.starts_with("web/") {
            assert_eq!(bytes, k.as_bytes());
        }
    }
    assert_eq!(imported.report.media, imported.media.len());
}

#[test]
fn restore_uses_the_names_the_package_course_names() {
    let renamed = REFERENCE.replace("logo.png", "logo-720.png");
    let imported = import_scorm(&published(&renamed), "T").unwrap();
    assert_eq!(imported.report.kind, ImportKind::Restored);
    assert!(imported.media.iter().any(|(k, _)| k == "logo-720.png"));
    assert!(!imported.media.iter().any(|(k, _)| k == "logo.png"));
    assert!(imported.report.notes.is_empty());
}

#[test]
fn missing_media_is_a_note_and_the_reference_stays() {
    let course = coursecraft_course::Course::from_json(REFERENCE).unwrap();
    let bytes = zip(&[
        ("imsmanifest.xml", b"<manifest/>"),
        ("course.json", REFERENCE.as_bytes()),
    ]);
    let imported = import_scorm(&bytes, "T").unwrap();
    assert_eq!(imported.report.kind, ImportKind::Restored);
    assert!(imported.media.is_empty());
    assert!(!imported.report.notes.is_empty());
    assert_eq!(
        serde_json::to_value(&imported.course).unwrap(),
        serde_json::to_value(&course).unwrap()
    );
}

#[test]
fn broken_course_json_falls_back_to_conversion() {
    let bytes = zip(&[
        ("imsmanifest.xml", b"<manifest/>"),
        ("course.json", b"{}"),
        ("sco.html", b"<p>x</p>"),
    ]);
    // Task 5: assert Converted once conversion lands; the note must then be in the report.
    assert_eq!(
        import_scorm(&bytes, "T").unwrap_err(),
        ScormImportError::Empty
    );
}

fn with_course(course: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
    let mut files: Vec<(&str, &[u8])> = vec![
        ("imsmanifest.xml", b"<manifest/>"),
        ("course.json", course.as_bytes()),
    ];
    files.extend_from_slice(extra);
    zip(&files)
}

#[test]
fn unsafe_media_paths_are_not_restored() {
    // craft_zip refuses to write `..` entry names, so the hostile entry cannot be
    // built here; the course path alone must be rejected and noted.
    let evil = REFERENCE.replace("alt-state.png", "../x");
    let bytes = with_course(&evil, &[]);
    let imported = import_scorm(&bytes, "T").unwrap();
    assert!(imported.media.iter().all(|(k, _)| !k.contains("..")));
    assert!(
        imported
            .report
            .notes
            .iter()
            .any(|n| n.detail.contains("../x"))
    );

    // An unsafe web folder is a validation error: the course is not restored.
    let evil = REFERENCE.replace("web/mini", "web/../y");
    let bytes = with_course(&evil, &[]);
    assert_eq!(
        import_scorm(&bytes, "T").unwrap_err(),
        ScormImportError::Empty
    );
}

#[test]
fn web_folder_files_come_back_with_bytes() {
    let imported = import_scorm(&published(REFERENCE), "T").unwrap();
    let page = imported
        .media
        .iter()
        .find(|(k, _)| k == "web/mini/index.html");
    assert_eq!(page.map(|(_, b)| b.as_slice()), Some(&b"<p>w</p>"[..]));
}

#[test]
fn case_variant_references_copy_one_entry_once() {
    let letters: Vec<char> = "abcdefghij".chars().collect();
    let states: Vec<String> = (0..1000u32)
        .map(|i| {
            let stem: String = letters
                .iter()
                .enumerate()
                .map(|(j, c)| {
                    if i >> j & 1 == 1 {
                        c.to_ascii_uppercase()
                    } else {
                        *c
                    }
                })
                .collect();
            let name = if i == 0 {
                "alt".to_owned()
            } else {
                format!("v{i}")
            };
            format!(r#"{{ "name": "{name}", "src": "{stem}.png" }}"#)
        })
        .collect();
    let course = REFERENCE.replace(
        r#"{ "name": "alt", "src": "alt-state.png" }"#,
        &states.join(","),
    );
    let big = vec![7u8; 900 * 1024];
    let bytes = with_course(&course, &[("media/abcdefghij.png", &big)]);
    let imported = import_scorm(&bytes, "T").unwrap_or_else(|e| panic!("{e}"));
    let total: usize = imported
        .media
        .iter()
        .filter(|(k, _)| k.to_lowercase() == "abcdefghij.png")
        .map(|(_, b)| b.len())
        .sum();
    assert!(total <= 900 * 1024, "{total}");
}

#[test]
fn query_in_a_media_path_is_missing() {
    let course = REFERENCE.replace("alt-state.png", "alt-state.png?x=1");
    let bytes = with_course(&course, &[("media/alt-state.png", b"x")]);
    let imported = import_scorm(&bytes, "T").unwrap();
    assert!(imported.media.iter().all(|(k, _)| !k.contains('?')));
    assert!(
        imported
            .report
            .notes
            .iter()
            .any(|n| n.detail.contains("x=1"))
    );
}
