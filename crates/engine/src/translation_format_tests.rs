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

#[test]
fn a_file_for_a_further_language_leaves_the_main_texts_alone() {
    let mut session = Session::blank("Hello");
    session
        .execute("language.add", &json!({ "language": "fr" }))
        .expect("add");
    let title = session.course.title.clone();
    let targets = [("course/title".to_owned(), "Bonjour".to_owned())].into();
    let xliff =
        coursecraft_format::xliff::fill_xliff(&session.course, "fr", &targets).expect("fill");
    let report = session
        .execute("course.import_xliff", &json!({ "xliff": xliff }))
        .expect("import");
    assert_eq!(report["language"], "fr");
    assert_eq!(report["applied"], 1);
    assert_eq!(session.course.title, title);
    assert_eq!(
        session.course.languages[0].texts["course/title"].text,
        "Bonjour"
    );
    session.execute("edit.undo", &json!({})).expect("undo");
    assert!(session.course.languages[0].texts.is_empty());
}

#[test]
fn a_file_that_would_not_play_in_its_language_is_refused_with_the_text() {
    let mut course = Session::blank("Hello").course;
    let slide = &mut course.scenes[0].slides[0];
    slide.id = "q1".to_owned();
    slide.question = Some(
        serde_json::from_value(json!({
            "kind": "fill_in", "prompt": "Name it", "choices": [], "accepted": ["dog"]
        }))
        .expect("question"),
    );
    course.start_slide = None;
    let mut session = Session::new(course);
    session
        .execute("language.add", &json!({ "language": "fr" }))
        .expect("add");
    assert!(session.course.first_error().is_none());
    let before = session.course.clone();
    let id = "slide/q1/question/accepted/0";
    let file = format!(
        r#"<?xml version="1.0"?><xliff version="1.2"><file source-language="en" target-language="fr" datatype="plaintext" original="course"><body>
<trans-unit id="{id}"><source>dog</source><target>{}</target></trans-unit>
</body></file></xliff>"#,
        "x".repeat(501)
    );
    let error = session
        .execute("course.import_xliff", &json!({ "xliff": file }))
        .expect_err("too long for an answer")
        .to_string();
    assert!(error.contains("fr"), "{error}");
    assert!(error.contains(id) && error.contains("xxx"), "{error}");
    assert_eq!(session.course, before);
}
