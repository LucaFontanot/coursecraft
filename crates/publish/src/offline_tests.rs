//! Tests for packages that work offline.

use super::*;
use crate::{PackageInput, Standard, build_package_standard};
use coursecraft_course::PublishSettings;

fn hello(offline: bool) -> Course {
    let json = include_str!("../../../examples/hello-course/course.json");
    let mut course = Course::from_json(json).expect("hello course");
    course.editor.last_publish = Some(PublishSettings {
        offline,
        ..PublishSettings::default()
    });
    course
}

fn build(course: &Course, standard: PackageStandard) -> Vec<PackageFile> {
    let json = course.to_json().expect("json");
    let player = [
        (
            "index.html",
            "<!DOCTYPE html><html><head></head><body></body></html>",
        ),
        ("app.js", "// app"),
        ("app_bg.wasm", "wasm"),
    ]
    .map(|(path, text)| PackageFile {
        path: path.to_owned(),
        bytes: Arc::from(text.as_bytes()),
    });
    let resolve = |_: &str| Some(Arc::from(b"media".as_slice()));
    let input = PackageInput {
        course,
        course_json: &json,
        player_files: &player,
        media: &resolve,
        transcoder: None,
        progress: None,
        cancel: None,
    };
    build_package_standard(&input, standard).expect("package")
}

fn text(files: &[PackageFile], path: &str) -> String {
    let file = files.iter().find(|f| f.path == path).expect(path);
    String::from_utf8(file.bytes.to_vec()).expect("UTF-8")
}

/// The build the launch page names.
fn version(files: &[PackageFile]) -> String {
    let html = text(files, "index.html");
    let (_, rest) = html
        .split_once("name=\"coursecraft-offline\" content=\"")
        .expect("tag");
    rest.split_once('"').expect("end of tag").0.to_owned()
}

/// The files the worker lists, with their sizes.
fn listed(files: &[PackageFile]) -> BTreeMap<String, usize> {
    let js = text(files, WORKER_PATH);
    let (_, rest) = js.split_once("const FILES = ").expect("list");
    serde_json::from_str(rest.split_once(";\n").expect("end of list").0).expect("JSON")
}

#[test]
fn off_by_default_and_never_in_a_cartridge() {
    for (offline, standard) in [
        (false, PackageStandard::Web),
        (false, PackageStandard::Scorm(Standard::Scorm12)),
        (true, PackageStandard::Cartridge),
    ] {
        let files = build(&hello(offline), standard);
        assert!(files.iter().all(|f| f.path != WORKER_PATH));
        assert!(files.iter().all(|f| {
            !String::from_utf8_lossy(&f.bytes).contains("name=\"coursecraft-offline\"")
        }));
    }
    assert!(!wanted(&hello(true), PackageStandard::Web, true));
    assert!(!wanted(&hello(true), PackageStandard::Review, false));
}

#[test]
fn the_worker_lists_the_packages_own_files_and_their_sizes() {
    let files = build(&hello(true), PackageStandard::Web);
    let expected: BTreeMap<String, usize> = files
        .iter()
        .filter(|f| f.path != WORKER_PATH && f.path != crate::PACKAGE_MARKER)
        .map(|f| (f.path.clone(), f.bytes.len()))
        .collect();
    assert_eq!(listed(&files), expected);
    let js = text(&files, WORKER_PATH);
    assert!(js.contains(&format!("const VERSION = \"{}\"", version(&files))));
    assert!(!js.contains("/*COURSE*/"));
    assert!(!js.contains("/*VERSION*/"));
    assert!(!js.contains("/*FILES*/"));
    assert!(!js.contains("/*IDENTITY*/"));
}

/// The course's identity without its title, as the worker names it.
fn identity(course: &Course) -> String {
    let js = text(&build(course, PackageStandard::Web), WORKER_PATH);
    let (_, rest) = js.split_once("const IDENTITY = \"").expect("identity");
    rest.split_once('"').expect("end of identity").0.to_owned()
}

#[test]
fn a_new_title_keeps_the_identity_and_a_translation_does_not() {
    let course = hello(true);
    let mut renamed = course.clone();
    renamed.title.push_str(" again");
    assert_eq!(identity(&course), identity(&renamed));
    let mut translated = course.clone();
    translated.language = Some("it".to_owned());
    assert_ne!(identity(&course), identity(&translated));
}

#[test]
fn a_scorm_manifest_lists_the_worker() {
    let files = build(&hello(true), PackageStandard::Scorm(Standard::Scorm12));
    assert!(text(&files, "imsmanifest.xml").contains(WORKER_PATH));
    assert!(!listed(&files).contains_key("imsmanifest.xml"));
}

#[test]
fn a_changed_course_is_another_build_and_a_translated_one_another_course() {
    let course = hello(true);
    let first = build(&course, PackageStandard::Web);
    assert_eq!(
        version(&first),
        version(&build(&course, PackageStandard::Web))
    );
    let mut changed = course.clone();
    changed.scenes[0].slides[0].notes.push_str(" More.");
    let second = build(&changed, PackageStandard::Web);
    assert_ne!(version(&first), version(&second));
    assert_eq!(course_key(&course), course_key(&changed));

    let mut translated = course.clone();
    translated.language = Some("it".to_owned());
    assert_ne!(course_key(&course), course_key(&translated));
    let mut duplicated = course.clone();
    duplicated.title.push_str(" (copy)");
    assert_ne!(course_key(&course), course_key(&duplicated));
}

/// Runs the worker against a pretend host and browser. Needs Node; without it there is
/// nothing to run, and the test says so.
#[test]
fn the_worker_does_what_it_says() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/src/");
    let run = std::process::Command::new("node")
        .arg(format!("{dir}offline_worker_test.js"))
        .arg(format!("{dir}offline.js"))
        .output();
    match run {
        Ok(out) => assert!(
            out.status.success(),
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ),
        Err(e) => eprintln!("skipped, Node did not start: {e}"),
    }
}

#[test]
fn a_file_name_is_never_taken_for_a_place_to_fill() {
    let mut files = build(&hello(false), PackageStandard::Web);
    files.push(PackageFile {
        path: "media/\"; /*VERSION*/ \"\".png".to_owned(),
        bytes: Arc::from(b"x".as_slice()),
    });
    add(&hello(true), PackageStandard::Web, &mut files).expect("worker");
    assert_eq!(
        listed(&files).get("media/\"; /*VERSION*/ \"\".png"),
        Some(&1)
    );
}

#[test]
fn a_launch_page_without_a_head_is_refused() {
    let mut files = vec![PackageFile {
        path: "index.html".to_owned(),
        bytes: Arc::from(b"<p>".as_slice()),
    }];
    assert!(matches!(
        add(&hello(true), PackageStandard::Web, &mut files),
        Err(PublishError::Offline(_))
    ));
}
