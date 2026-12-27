//! Files of development builds before 0.22.0 through the ways a project is read.

use std::io::Write;

use coursecraft_course::{Course, NextRequirement, ObjectKind, TrackingMode};
use coursecraft_format::languages::course_in_language;
use coursecraft_format::xliff::{apply_xliff, parse_xliff};

const OLD: &str = r#"{
  "schema_version": 1, "id": "c", "title": "Course",
  "tracking": { "slides_viewed": { "mode": "all" }, "variable": "done", "rule": "all" },
  "player": { "next_requires": { "kind": "media_ends" } },
  "variables": [{ "name": "done", "value": false }],
  "scenes": [{ "id": "sc", "title": "Main", "slides": [{ "id": "s1", "title": "One" }] }]
}"#;

#[test]
fn every_way_to_open_a_project_reads_it_and_saves_the_present_form() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("course.json", zip::write::SimpleFileOptions::default())
        .expect("entry");
    zip.write_all(OLD.as_bytes()).expect("written");
    let archive = zip.finish().expect("archive").into_inner();

    let course = coursecraft_format::open_project(&archive)
        .expect("opens")
        .course;
    assert_eq!(course.tracking.mode, TrackingMode::All);
    assert_eq!(course.player.next_requires, NextRequirement::VideosWatched);
    let peeked = coursecraft_format::read_course(std::io::Cursor::new(&archive[..]));
    assert_eq!(peeked.expect("reads"), course);
    coursecraft_format::verify_project(std::io::Cursor::new(&archive[..])).expect("whole");

    let dir = std::env::temp_dir().join(format!("coursecraft-old-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    let path = dir.join("course.json");
    std::fs::write(&path, OLD).expect("written");
    let folder = coursecraft_format::open_project_folder(&dir).expect("opens");
    assert_eq!(folder.project.course, course);

    let media: Vec<(String, Vec<u8>)> = Vec::new();
    coursecraft_format::write_course_json_atomic(&path, &course, &media).expect("saved");
    let saved = std::fs::read_to_string(&path).expect("text");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(!saved.contains("media_ends") && !saved.contains("\"rule\""));
    assert_eq!(Course::from_json(&saved).expect("reads again"), course);
}

#[test]
fn an_older_translation_file_finds_the_words_of_an_older_chart() {
    let mut json: serde_json::Value = serde_json::from_str(OLD).expect("json");
    json["scenes"][0]["slides"][0]["objects"] = serde_json::json!([{
        "id": "o1",
        "frame": { "x": 0.0, "y": 0.0, "w": 400.0, "h": 300.0 },
        "kind": {
            "type": "chart",
            "chart": "column",
            "categories": ["North", "South"],
            "series": [{ "name": "First", "values": [1.0] }],
        },
    }]);
    json["languages"] = serde_json::json!([{ "tag": "de", "texts": {
        "slide/s1/object/o1/chart/category/0": { "source": "North", "text": "Norden" },
        "slide/s1/object/o1/chart/series/0": { "source": "First", "text": "Erste" },
    }}]);
    let course = Course::from_json(&json.to_string()).expect("the course reads");
    let file = r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2"><file source-language="en" target-language="fr"><body>
<trans-unit id="slide/s1/object/o1/chart/category/1"><source>South</source><target>Sud</target></trans-unit>
<trans-unit id="slide/s1/object/o1/chart/series/0"><source>First</source><target>Premier</target></trans-unit>
</body></file></xliff>"#;
    let doc = parse_xliff(file.as_bytes()).expect("the file reads");
    let (french, report) = apply_xliff(&course, &doc);
    assert_eq!(report.applied, 2, "{report:?}");
    assert_eq!(chart_words(&french), ["North", "Sud", "Premier"]);
    let german = course_in_language(&course, "de").expect("the language");
    assert_eq!(chart_words(&german), ["Norden", "South", "Erste"]);
}

/// The names in the only chart.
fn chart_words(course: &Course) -> Vec<&str> {
    let object = course.slides().flat_map(|slide| &slide.objects).next();
    let Some(ObjectKind::Chart {
        categories, series, ..
    }) = object.map(|object| &object.kind)
    else {
        panic!("a chart");
    };
    let series = series.iter().map(|one| &one.name);
    categories
        .iter()
        .chain(series)
        .map(String::as_str)
        .collect()
}
