use serde_json::json;

use crate::Session;

#[test]
fn every_translation_format_exports_and_imports() {
    for (format, root) in [
        ("xliff", "version=\"1.2\""),
        ("xliff2", "version=\"2.0\""),
        ("csv", "id,format,source,target"),
    ] {
        let mut session = Session::blank("Hello");
        let text = session
            .execute(
                "course.export_xliff",
                &json!({ "target_language": "fr", "format": format }),
            )
            .expect("export");
        let text = text.as_str().expect("text");
        assert!(text.contains(root), "{format}: {text}");
        let report = session
            .execute("course.import_xliff", &json!({ "xliff": text }))
            .expect("import");
        assert_eq!(report["applied"], 0, "{format}");
        assert_eq!(report["source_changed"], json!([]), "{format}");
    }
}

#[test]
fn an_unknown_translation_format_is_refused() {
    let mut session = Session::blank("Hello");
    let result = session.execute(
        "course.export_xliff",
        &json!({ "target_language": "fr", "format": "po" }),
    );
    assert!(result.is_err());
}
