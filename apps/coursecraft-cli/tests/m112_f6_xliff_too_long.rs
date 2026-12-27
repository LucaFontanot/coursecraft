//! M112 f6: CLI `import-xliff` prints skipped overlong units and exits 1.

use std::process::Command;

#[test]
fn m112_f6_cli_import_xliff_reports_too_long_and_exits_1() {
    let dir =
        std::env::temp_dir().join(format!("coursecraft-m112-f6-xliff-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let course_path = dir.join("course.json");
    let xliff_path = dir.join("long.xlf");
    let out_path = dir.join("out.json");
    std::fs::write(
        &course_path,
        serde_json::json!({
            "schema_version": 1,
            "id": "cli-xliff-long",
            "title": "CLI Long",
            "scenes": [{
                "id": "sc1",
                "title": "Scene",
                "slides": [{
                    "id": "s1",
                    "title": "Slide",
                    "objects": [{
                        "id": "c1",
                        "kind": {
                            "type": "chart",
                            "chart_kind": "column",
                            "title": "Sales",
                            "categories": ["Q1"],
                            "series": [{ "name": "North", "values": [10.0], "color": "#2F6FEB" }],
                            "suffix": " kg"
                        },
                        "frame": { "x": 100.0, "y": 100.0, "w": 600.0, "h": 400.0 }
                    }]
                }]
            }]
        })
        .to_string(),
    )
    .expect("write course");

    let bin = env!("CARGO_BIN_EXE_coursecraft-cli");
    let exported = Command::new(bin)
        .args([
            "export-xliff",
            course_path.to_str().expect("path"),
            "--target-language",
            "fr",
            "-o",
            xliff_path.to_str().expect("path"),
        ])
        .output()
        .expect("export-xliff");
    assert!(
        exported.status.success(),
        "{}",
        String::from_utf8_lossy(&exported.stderr)
    );
    let xml = std::fs::read_to_string(&xliff_path).expect("read xliff");
    let replaced = xml.replace(
        "<source> kg</source>",
        "<source> kg</source><target> kilogrammes</target>",
    );
    std::fs::write(&xliff_path, replaced).expect("write modified xliff");

    let imported = Command::new(bin)
        .args([
            "import-xliff",
            course_path.to_str().expect("path"),
            xliff_path.to_str().expect("path"),
            "-o",
            out_path.to_str().expect("path"),
        ])
        .output()
        .expect("import-xliff");
    assert_eq!(
        imported.status.code(),
        Some(1),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&imported.stdout),
        String::from_utf8_lossy(&imported.stderr)
    );
    let stdout = String::from_utf8_lossy(&imported.stdout);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        stdout.contains("too long: slide/s1/object/c1/suffix"),
        "stdout was: {stdout}"
    );
}
