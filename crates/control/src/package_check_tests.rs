use std::io::{Cursor, Write};
use std::sync::Arc;

use coursecraft_course::Course;
use coursecraft_publish::{
    PackageFile, PackageInput, PackageStandard, build_package_standard, zip_package,
};
use coursecraft_scorm::Standard;
use coursecraft_xapi::Flavor;

use crate::package_check::{Limits, PackageReport, check_package, check_package_file};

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
    });
    course
}

fn published(standard: PackageStandard) -> Vec<PackageFile> {
    let course = course();
    let json = course.to_json_compact().expect("json");
    let player = player();
    let media = |src: &str| -> Option<Arc<[u8]>> {
        (src == "music.mp3").then(|| Arc::from(b"ID3".as_slice()))
    };
    build_package_standard(
        &PackageInput {
            course: &course,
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
