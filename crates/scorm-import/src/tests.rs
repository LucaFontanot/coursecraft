#![allow(clippy::unwrap_used, clippy::expect_used)]

use craft_zip::{Compression, Writer};

use crate::package::{Package, resolve};
use crate::{Limits, ScormImportError, import_scorm, looks_like_scorm};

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
        import_scorm(b"hello").unwrap_err(),
        ScormImportError::NotAZip
    );
}

#[test]
fn zip_without_manifest_is_refused() {
    let bytes = zip(&[("index.html", b"<p>x</p>")]);
    assert_eq!(
        import_scorm(&bytes).unwrap_err(),
        ScormImportError::NoManifest
    );
}

#[test]
fn manifest_only_package_is_empty_for_now() {
    let bytes = zip(&[("imsmanifest.xml", b"<manifest/>")]);
    assert_eq!(import_scorm(&bytes).unwrap_err(), ScormImportError::Empty);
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
        import_scorm(&bytes).unwrap_err(),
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
