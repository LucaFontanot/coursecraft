use std::io::{Cursor, Write};
use std::sync::Arc;

use coursecraft_course::Course;
use coursecraft_publish::{
    PackageFile, PackageInput, PackageStandard, build_package_standard, zip_package,
};
use coursecraft_scorm::Standard;
use coursecraft_xapi::Flavor;

use crate::package_check::{Limits, PackageReport, Severity, check_package, check_package_file};

const HELLO: &str = include_str!("../../../examples/hello-course/course.json");

fn file(path: &str, bytes: &[u8]) -> PackageFile {
    PackageFile {
        path: path.to_owned(),
        bytes: Arc::from(bytes),
    }
}

fn player() -> Vec<PackageFile> {
    vec![
        file(
            "index.html",
            b"<!DOCTYPE html><html lang=\"en\"><head><title>Player</title><script type=\"module\">import init from './app.js';</script></head><body><script src=\"loading_guard.js\"></script></body></html>",
        ),
        file(
            "app.js",
            b"const fallback = new URL('app_bg.wasm', import.meta.url);\nfunction initSync(module) { return module; }\nasync function __wbg_init(module) { return module; }\nexport { initSync, __wbg_init as default };\n",
        ),
        file("loading_guard.js", b"window.guard = true;\n"),
        file("app_bg.wasm", b"\0asm test bytes"),
    ]
}

/// The hello course with a narration clip, so a package carries media.
fn course() -> Course {
    let mut course = Course::from_json(HELLO).expect("hello-course");
    course.background_audio = Some(coursecraft_course::BackgroundAudio {
        src: "music.mp3".to_owned(),
        volume: 0.5,
        looping: false,
        duck_to: None,
    });
    course
}

fn published(standard: PackageStandard) -> Vec<PackageFile> {
    published_course(&course(), standard)
}

fn published_course(course: &Course, standard: PackageStandard) -> Vec<PackageFile> {
    let json = course.to_json_compact().expect("json");
    let player = player();
    let media = |src: &str| -> Option<Arc<[u8]>> {
        (src == "music.mp3").then(|| Arc::from(b"ID3".as_slice()))
    };
    build_package_standard(
        &PackageInput {
            course,
            course_json: &json,
            player_files: &player,
            media: &media,
            transcoder: None,
            progress: None,
            cancel: None,
        },
        standard,
    )
    .expect("publish")
}

fn check(files: &[PackageFile]) -> PackageReport {
    let zip = zip_package(files).expect("zip");
    check_package(Cursor::new(zip), &Limits::default())
}

fn rules(report: &PackageReport) -> Vec<&str> {
    report.findings.iter().map(|f| f.rule.as_str()).collect()
}

fn without(mut files: Vec<PackageFile>, path: &str) -> Vec<PackageFile> {
    let before = files.len();
    files.retain(|f| f.path != path);
    assert_eq!(files.len(), before - 1, "{path} was not in the package");
    files
}

#[test]
fn every_published_standard_is_ready() {
    for (standard, name) in [
        (PackageStandard::Scorm(Standard::Scorm12), "scorm12"),
        (PackageStandard::Scorm(Standard::Scorm2004), "scorm2004"),
        (PackageStandard::Xapi(Flavor::Cmi5), "cmi5"),
        (PackageStandard::Xapi(Flavor::Xapi), "xapi"),
        (PackageStandard::Lti, "lti"),
        (PackageStandard::Web, "web"),
        (PackageStandard::Cartridge, "cartridge"),
        (PackageStandard::Review, "review"),
    ] {
        let report = check(&published(standard));
        assert_eq!(report.findings, [], "{name}");
        assert!(report.ready, "{name}");
        assert_eq!(report.standard.as_deref(), Some(name));
    }
}

#[test]
fn a_missing_file_is_named() {
    let scorm = published(PackageStandard::Scorm(Standard::Scorm12));
    let report = check(&without(scorm, "loading_guard.js"));
    assert_eq!(rules(&report), ["MANIFEST-MISSING-FILE"]);
    assert!(!report.ready);

    let web = published(PackageStandard::Web);
    for gone in ["course.json", "media/music.mp3"] {
        let report = check(&without(web.clone(), gone));
        assert_eq!(rules(&report), ["PKG-MISSING-FILE"], "{gone}");
        assert_eq!(report.findings[0].element, gone);
    }
}

#[test]
fn a_path_that_leaves_the_folder_is_refused() {
    let mut files = published(PackageStandard::Web);
    files.push(file("../outside.txt", b"x"));
    let report = check(&files);
    assert_eq!(rules(&report), ["PKG-UNSAFE-PATH"]);
    assert_eq!(report.findings[0].element, "../outside.txt");
}

#[test]
fn a_wrong_launch_page_is_named() {
    let mut scorm = published(PackageStandard::Scorm(Standard::Scorm12));
    for f in &mut scorm {
        if f.path == "imsmanifest.xml" {
            let xml = String::from_utf8(f.bytes.to_vec()).expect("utf8");
            let wrong = xml.replacen(
                "adlcp:scormtype=\"sco\" href=\"index.html\"",
                "adlcp:scormtype=\"sco\" href=\"start.html\"",
                1,
            );
            assert_ne!(xml, wrong, "manifest changed shape: {xml}");
            f.bytes = Arc::from(wrong.into_bytes());
        }
    }
    let report = check(&scorm);
    assert_eq!(rules(&report), ["PKG-LAUNCH"]);
    assert_eq!(report.findings[0].element, "start.html");

    let report = check(&without(published(PackageStandard::Web), "index.html"));
    assert_eq!(rules(&report), ["PKG-LAUNCH"]);
}

#[test]
fn something_that_is_not_a_zip_is_said_so() {
    let report = check_package(Cursor::new(b"not a zip".to_vec()), &Limits::default());
    assert_eq!(rules(&report), ["PKG-NOT-ZIP"]);
    assert!(!report.ready);

    let dir = std::env::temp_dir();
    assert_eq!(rules(&check_package_file(&dir)), ["PKG-NOT-READABLE"]);
}

#[test]
fn a_zip_without_a_standard_is_said_so() {
    let report = check(&[file("notes.txt", b"x")]);
    assert_eq!(rules(&report), ["PKG-NO-STANDARD"]);
    assert_eq!(report.standard, None);
}

#[test]
fn size_and_count_limits_hold_while_reading() {
    let zip = {
        let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for name in ["a.bin", "b.bin"] {
            writer.start_file(name, options).expect("start");
            writer.write_all(&[0u8; 1000]).expect("write");
        }
        writer.finish().expect("finish").into_inner()
    };
    let limited = |limits: Limits| check_package(Cursor::new(zip.clone()), &limits);
    let base = Limits::default();
    assert_eq!(
        rules(&limited(Limits {
            max_entries: 1,
            ..base
        })),
        ["PKG-TOO-MANY-FILES"]
    );
    assert_eq!(
        rules(&limited(Limits {
            max_entry_bytes: 999,
            ..base
        })),
        ["PKG-FILE-TOO-LARGE"]
    );
    assert_eq!(
        rules(&limited(Limits {
            max_total_bytes: 1999,
            ..base
        })),
        ["PKG-TOO-LARGE"]
    );
}

fn errors(report: &PackageReport) -> Vec<&str> {
    report
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Error)
        .map(|f| f.rule.as_str())
        .collect()
}

/// A manifest as another tool might write it: 3rd Edition, sequencing, a
/// heading item, an asset with no page, a query on the launch page.
fn other_tool_manifest(version: &str, href: &str) -> String {
    format!(
        r#"<?xml version="1.0"?>
<manifest identifier="m1" xmlns="http://www.imsglobal.org/xsd/imscp_v1p1" xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_v1p3" xmlns:imsss="http://www.imsglobal.org/xsd/imsss">
  <metadata><schema>ADL SCORM</schema><schemaversion>{version}</schemaversion></metadata>
  <organizations default="o1">
    <organization identifier="o1">
      <item identifier="head">
        <item identifier="i1" identifierref="r1"/>
      </item>
      <imsss:sequencing/>
    </organization>
  </organizations>
  <resources>
    <resource identifier="r1" type="webcontent" adlcp:scormType="sco" href="{href}"><file href="start.html"/></resource>
    <resource identifier="r2" type="webcontent" adlcp:scormType="asset"><file href="shared.css"/></resource>
  </resources>
</manifest>"#
    )
}

fn other_tool_package(version: &str, href: &str) -> Vec<PackageFile> {
    vec![
        file(
            "imsmanifest.xml",
            other_tool_manifest(version, href).as_bytes(),
        ),
        file("start.html", b"<html/>"),
        file("shared.css", b"p{}"),
        file("imscp_v1p1.xsd", b"<schema/>"),
    ]
}

#[test]
fn another_tools_package_is_ready_with_notes() {
    for version in ["2004 3rd Edition", "CAM 1.3"] {
        let report = check(&other_tool_package(version, "start.html?mode=x"));
        assert_eq!(errors(&report), Vec::<&str>::new(), "{version}");
        assert!(report.ready, "{version}");
        assert_eq!(report.standard.as_deref(), Some("scorm2004"), "{version}");
        for rule in [
            "PKG-MARKER-MISSING",
            "MANIFEST-SCHEMAVERSION",
            "MANIFEST-ITEM-NO-REF",
            "MANIFEST-ASSET-RESOURCE",
            "MANIFEST-HREF-QUERY",
            "MANIFEST-UNLISTED-FILE",
        ] {
            assert!(rules(&report).contains(&rule), "{version}: {rule}");
        }
    }
}

#[test]
fn an_unlisted_file_is_only_a_note_in_our_own_package() {
    let mut files = published(PackageStandard::Scorm(Standard::Scorm12));
    files.push(file("extra.txt", b"x"));
    let report = check(&files);
    assert!(report.ready);
    assert_eq!(rules(&report), ["MANIFEST-UNLISTED-FILE"]);
    assert_eq!(report.findings[0].severity, Severity::Note);
    assert!(report.to_text().contains("note MANIFEST-UNLISTED-FILE"));
}

#[test]
fn a_manifest_with_no_readable_launch_page_is_not_ready() {
    let empty = "<manifest><resources/></manifest>";
    let report = check(&[file("imsmanifest.xml", empty.as_bytes())]);
    assert!(errors(&report).contains(&"PKG-LAUNCH"), "{report:?}");

    let report = check(&other_tool_package("2004 4th Edition", "start page.html"));
    assert!(errors(&report).contains(&"PKG-LAUNCH"), "{report:?}");
    assert!(!report.ready);
}

#[test]
fn the_picture_of_the_default_shape_is_not_asked_for() {
    let mut value = serde_json::to_value(course()).expect("value");
    value["editor"]["default_shape"] = serde_json::json!({
        "fill": "#FF0000",
        "fill_style": { "type": "picture", "src": "unused.png" }
    });
    let course = Course::from_json(&value.to_string()).expect("course");
    for standard in [
        PackageStandard::Web,
        PackageStandard::Scorm(Standard::Scorm12),
    ] {
        let report = check(&published_course(&course, standard));
        assert_eq!(report.findings, []);
    }
}

#[test]
fn a_manifest_over_two_megabytes_is_not_read() {
    let big = vec![b' '; 2 * 1024 * 1024 + 1];
    let report = check(&[file("cmi5.xml", &big)]);
    assert_eq!(rules(&report), ["PKG-FILE-TOO-LARGE"]);
}

#[test]
fn a_zip_over_the_size_limit_is_not_opened() {
    let limits = Limits {
        max_zip_bytes: 3,
        ..Limits::default()
    };
    let report = check_package(Cursor::new(b"not a zip".to_vec()), &limits);
    assert_eq!(rules(&report), ["PKG-ZIP-TOO-LARGE"]);
}

/// A web package plus `extra`.
fn web_with(extra: &str) -> Vec<PackageFile> {
    let mut files = published(PackageStandard::Web);
    files.push(file(extra, b"x"));
    files
}

#[test]
fn unsafe_names_are_refused() {
    for name in ["a\\b.txt", "C:x.txt", "/abs.txt", "a/../../b.txt"] {
        let report = check(&web_with(name));
        assert_eq!(rules(&report), ["PKG-UNSAFE-PATH"], "{name}");
    }
}

#[test]
fn a_link_is_refused() {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default();
    writer
        .add_symlink("index.html", "/etc/hostname", options)
        .expect("link");
    let zip = writer.finish().expect("finish").into_inner();
    let report = check_package(Cursor::new(zip), &Limits::default());
    assert!(rules(&report).contains(&"PKG-UNSAFE-PATH"), "{report:?}");
}

/// `zip` with every run of bytes `from` overwritten by `to`, of the same length:
/// names and sizes a zip writer would not write.
fn patched(mut zip: Vec<u8>, from: &[u8], to: &[u8]) -> Vec<u8> {
    assert_eq!(from.len(), to.len());
    let mut hits = 0;
    for at in 0..=zip.len().saturating_sub(from.len()) {
        if &zip[at..at + from.len()] == from {
            zip[at..at + from.len()].copy_from_slice(to);
            hits += 1;
        }
    }
    assert!(hits >= 2, "expected the local and the central header");
    zip
}

#[test]
fn names_that_replace_each_other_are_reported() {
    let zip = zip_package(&web_with("index.htmX")).expect("zip");
    let report = check_package(
        Cursor::new(patched(zip, b"index.htmX", b"index.html")),
        &Limits::default(),
    );
    assert!(
        errors(&report).contains(&"PKG-DUPLICATE-NAME"),
        "{report:?}"
    );
}

#[test]
fn names_that_differ_only_in_case_are_a_note() {
    let report = check(&web_with("INDEX.html"));
    assert_eq!(rules(&report), ["PKG-NAME-CASE"]);
    assert!(report.ready);
}

#[test]
fn a_name_that_is_not_utf8_is_read_as_the_zip_format_says() {
    let zip = zip_package(&web_with("qq.txt")).expect("zip");
    let report = check_package(
        Cursor::new(patched(zip, b"qq.txt", b"\x80q.txt")),
        &Limits::default(),
    );
    assert_eq!(report.findings, []);
}

#[test]
fn a_header_that_states_a_smaller_size_is_caught() {
    let zip = zip_package(&[file("a.txt", &[0u8; 1000])]).expect("zip");
    let zip = patched(zip, &1000u32.to_le_bytes(), &10u32.to_le_bytes());
    let report = check_package(Cursor::new(zip), &Limits::default());
    assert!(rules(&report).contains(&"PKG-BAD-ENTRY"), "{report:?}");
}

#[test]
fn package_text_cannot_steer_the_terminal() {
    let cmi5 = r#"<courseStructure><au id="a" moveOn="left&#x202E;right"/></courseStructure>"#;
    let report = check(&[
        file("cmi5.xml", cmi5.as_bytes()),
        file("bad\u{1b}[2J\u{202e}.txt", b"x"),
    ]);
    let text = report.to_text();
    assert!(!text.contains(['\u{1b}', '\u{202e}']), "{text:?}");
    assert!(text.contains("left\\u{202e}right"), "{text}");
    assert!(text.contains("bad\\u{1b}"), "{text}");
    assert!(rules(&report).contains(&"PKG-UNSAFE-PATH"));
}

#[test]
fn an_asset_an_item_opens_is_a_launch_page() {
    let manifest = other_tool_manifest("2004 4th Edition", "start.html")
        .replace("identifierref=\"r1\"", "identifierref=\"r2\"")
        .replace("adlcp:scormType=\"sco\"", "adlcp:scormType=\"asset\"")
        .replace(
            "adlcp:scormType=\"asset\"><file",
            "adlcp:scormType=\"asset\" href=\"page.html\"><file",
        );
    let report = check(&[
        file("imsmanifest.xml", manifest.as_bytes()),
        file("start.html", b"<html/>"),
        file("shared.css", b"p{}"),
    ]);
    let launch: Vec<&str> = report
        .findings
        .iter()
        .filter(|f| f.rule == "PKG-LAUNCH")
        .map(|f| f.element.as_str())
        .collect();
    assert_eq!(launch, ["page.html"], "{report:?}");
}

#[test]
fn an_address_in_the_query_does_not_make_a_page_remote() {
    let report = check(&other_tool_package(
        "2004 4th Edition",
        "missing.html?u=http://example.test",
    ));
    let missing =
        |f: &crate::package_check::Finding| f.rule == "PKG-LAUNCH" && f.element == "missing.html";
    assert!(report.findings.iter().any(missing), "{report:?}");
}

#[test]
fn another_tools_unencoded_hrefs_and_cmi5_defaults_are_accepted() {
    let manifest = other_tool_manifest("2004 4th Edition", "start.html").replace(
        "<file href=\"shared.css\"/>",
        "<file href=\"photo(1).png\"/><file href=\"a+b.js\"/>",
    );
    let report = check(&[
        file("imsmanifest.xml", manifest.as_bytes()),
        file("start.html", b"<html/>"),
        file("photo(1).png", b"x"),
        file("a+b.js", b"x"),
    ]);
    assert!(report.ready, "{report:?}");
    assert!(rules(&report).contains(&"MANIFEST-HREF-UNENCODED"));

    let cmi5 = r#"<courseStructure xmlns="https://w3id.org/xapi/profiles/cmi5/v1/CourseStructure.xsd"><course id="urn:x:course"/><au id="urn:x:au"><url>index.html</url></au></courseStructure>"#;
    let report = check(&[
        file("cmi5.xml", cmi5.as_bytes()),
        file("index.html", b"<html/>"),
    ]);
    assert!(report.ready, "{report:?}");
    assert!(rules(&report).contains(&"MANIFEST-CMI5-MOVEON-DEFAULT"));
}
