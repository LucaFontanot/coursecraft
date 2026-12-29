//! Theme pack `.cctheme` format versioning (versions 1 and 2).

use std::io::{Cursor, Read as _, Write as _};

use coursecraft_course::{
    Course, PACK_FORMAT_VERSION, PackDescription, required_pack_format_version,
};
use coursecraft_format::{PackError, ThemePack, read_theme_pack, write_theme_pack};
use serde_json::{Value, json};

fn v1_course() -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "pack-course",
            "title": "Plain Pack",
            "scenes": [],
            "masters": [
                {
                    "id": "m1",
                    "title": "Master",
                    "objects": [
                        {
                            "id": "title",
                            "placeholder": "title",
                            "kind": { "type": "text", "text": "" },
                            "frame": { "x": 10, "y": 10, "w": 300, "h": 40 }
                        }
                    ]
                }
            ]
        })
        .to_string(),
    )
    .expect("v1 course")
}

fn description(version: u32) -> PackDescription {
    serde_json::from_value(json!({
        "format_version": version,
        "id": "pack-ver-test",
        "name": "Version Test"
    }))
    .expect("description")
}

fn entry_json(zip_bytes: &[u8], name: &str) -> Value {
    let mut zip = zip::ZipArchive::new(Cursor::new(zip_bytes)).expect("zip");
    let mut entry = zip.by_name(name).expect("entry");
    let mut text = String::new();
    entry.read_to_string(&mut text).expect("utf8");
    serde_json::from_str(&text).expect("json")
}

fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut writer = zip::ZipWriter::new(Cursor::new(&mut out));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, bytes) in entries {
        writer.start_file(*name, opts).expect("start");
        writer.write_all(bytes).expect("write");
    }
    writer.finish().expect("finish");
    out
}

#[test]
fn v1_compatible_pack_writes_format_version_1_and_reads_back() {
    assert_eq!(PACK_FORMAT_VERSION, 2);
    let course = v1_course();
    assert_eq!(required_pack_format_version(&course), 1);

    // Even when the in-memory description carries PACK_FORMAT_VERSION (2),
    // writing lowers it to 1 because 0.22.1 can read the pack.
    let pack = ThemePack {
        description: description(PACK_FORMAT_VERSION),
        course,
        media: Vec::new(),
    };
    let bytes = write_theme_pack(&pack).expect("write v1 pack");
    assert_eq!(entry_json(&bytes, "theme.json")["format_version"], json!(1));
    assert_eq!(
        entry_json(&bytes, "course.json")["schema_version"],
        json!(1)
    );

    let back = read_theme_pack(&bytes).expect("read v1 pack");
    assert_eq!(back.description.format_version, 1);
    assert_eq!(back.course.schema_version, 1);
}

#[test]
fn pack_with_v2_template_or_theme_writes_format_version_2_and_reads_back() {
    // 1. A template using a v2 trigger action (`stop_all_media`).
    let mut course = v1_course();
    course.templates.push(
        serde_json::from_value(json!({
            "id": "tpl1",
            "title": "Template",
            "master": "m1",
            "objects": [],
            "triggers": [{
                "when": { "event": "timeline_starts" },
                "action": { "action": "stop_all_media" }
            }]
        }))
        .expect("template"),
    );
    assert_eq!(required_pack_format_version(&course), 2);

    let pack = ThemePack {
        description: description(1),
        course,
        media: Vec::new(),
    };
    let bytes = write_theme_pack(&pack).expect("write v2 template pack");
    assert_eq!(entry_json(&bytes, "theme.json")["format_version"], json!(2));
    assert_eq!(
        entry_json(&bytes, "course.json")["schema_version"],
        json!(2)
    );

    let back = read_theme_pack(&bytes).expect("read v2 template pack");
    assert_eq!(back.description.format_version, 2);
    assert_eq!(back.course.schema_version, 2);

    // 2. A design using a v2 theme field (`player.radius`).
    let mut theme_course = v1_course();
    theme_course.theme.player.radius = Some(8);
    assert_eq!(required_pack_format_version(&theme_course), 2);
    let theme_pack = ThemePack {
        description: description(1),
        course: theme_course,
        media: Vec::new(),
    };
    let bytes = write_theme_pack(&theme_pack).expect("write v2 theme pack");
    assert_eq!(entry_json(&bytes, "theme.json")["format_version"], json!(2));
    assert_eq!(
        entry_json(&bytes, "course.json")["schema_version"],
        json!(2)
    );
    let back = read_theme_pack(&bytes).expect("read v2 theme pack");
    assert_eq!(back.description.format_version, 2);
}

#[test]
fn newer_pack_format_version_is_refused_in_plain_words() {
    let bytes = zip_of(&[
        (
            "theme.json",
            br#"{ "format_version": 3, "id": "pack-future", "name": "Future" }"#,
        ),
        (
            "course.json",
            br#"{ "schema_version": 3, "new_field": true }"#,
        ),
    ]);
    let err = read_theme_pack(&bytes).expect_err("format_version 3 must be refused");
    assert!(matches!(err, PackError::NewerVersion(3)), "got: {err:?}");
    let msg = err.to_string();
    assert!(
        msg.contains("newer version of CourseCraft") && msg.contains('3'),
        "message should explain in plain words: {msg}"
    );
}
