//! Files as development builds before 0.22.0 saved them.

use serde_json::{Value, json};

use coursecraft_course::{
    CmpOp, Condition, Course, NextRequirement, Severity, TrackingMode, present_text_id,
    update_old_json,
};

/// A course with `extra` laid over its top level.
fn course_json(extra: Value) -> Value {
    let mut course = json!({
        "schema_version": 1,
        "id": "c",
        "title": "Course",
        "variables": [{ "name": "done", "value": false }],
        "scenes": [{ "id": "sc", "title": "Main", "slides": [
            { "id": "s1", "title": "One", "objects": [] },
            { "id": "s2", "title": "Two", "objects": [] },
        ]}],
    });
    if let (Some(course), Value::Object(extra)) = (course.as_object_mut(), extra) {
        course.extend(extra);
    }
    course
}

fn read(course: &Value) -> Course {
    Course::from_json(&course.to_string()).expect("the course reads")
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| format!("{issue:?}"))
        .collect()
}

/// Written once and read again, a course stays the same text.
fn settled(course: &Course) -> String {
    let saved = course.to_json().expect("writes");
    let again = Course::from_json(&saved).expect("reads again");
    assert_eq!(again.to_json().expect("writes"), saved);
    saved
}

#[test]
fn completion_rules_keep_their_meaning() {
    let course = read(&course_json(json!({
        "tracking": {
            "slides_viewed": { "mode": "at_least", "count": 2 },
            "variable": "done",
            "rule": "all",
        },
    })));
    assert_eq!(course.tracking.mode, TrackingMode::All);
    assert!(matches!(
        &course.tracking.variable,
        Some(Condition::Compare { variable, op: CmpOp::Eq, .. }) if variable == "done"
    ));
    assert_eq!(errors(&course), Vec::<String>::new());
    let saved: Value = serde_json::from_str(&settled(&course)).expect("json");
    assert_eq!(
        saved["tracking"],
        json!({
            "mode": "all",
            "slides_viewed": { "mode": "at_least", "count": 2 },
            "variable": { "compare": { "variable": "done", "op": "eq", "value": true } },
        })
    );

    // The default rule was never written.
    let course = read(&course_json(json!({ "tracking": { "variable": "done" } })));
    assert_eq!(course.tracking.mode, TrackingMode::Any);
    assert!(course.tracking.variable.is_some());
}

#[test]
fn a_completion_variable_that_is_missing_is_reported_as_before() {
    let course = read(&course_json(json!({ "tracking": { "variable": "gone" } })));
    assert_eq!(errors(&course).len(), 1);
}

#[test]
fn next_waits_for_the_videos_wherever_the_rule_stands() {
    let waits = json!({ "next_requires": { "kind": "media_ends" } });
    let slide = |id: &str| json!({ "id": id, "title": id, "objects": [], "player": waits });
    let course = read(&course_json(json!({
        "player": waits,
        "scenes": [{ "id": "sc", "title": "Main", "slides": [slide("s1")] }],
        "banks": [{ "id": "b", "title": "Bank", "slides": [slide("b1")] }],
        "masters": [slide("m1")],
        "templates": [slide("t1")],
        "feedback_layouts": slide("f1"),
        "components": [slide("k1")],
    })));
    assert_eq!(course.player.next_requires, NextRequirement::VideosWatched);
    let slides: Vec<_> = course
        .slides()
        .chain(course.banks.iter().flat_map(|bank| &bank.slides))
        .chain(&course.masters)
        .chain(&course.templates)
        .chain(&course.feedback_layouts)
        .chain(&course.components)
        .collect();
    assert_eq!(slides.len(), 6);
    for slide in slides {
        let rule = slide.player.as_ref().and_then(|p| p.next_requires.as_ref());
        assert_eq!(rule, Some(&NextRequirement::VideosWatched), "{}", slide.id);
    }
    assert!(!settled(&course).contains("media_ends"));
}

#[test]
fn a_trigger_on_the_end_of_a_clip_is_no_old_rule() {
    let trigger = json!({
        "when": { "event": "media_ends", "object": "v" },
        "action": { "action": "next_slide" },
    });
    let mut value = json!({ "triggers": [trigger] });
    let before = value.clone();
    assert!(!update_old_json(&mut value));
    assert_eq!(value, before);
}

#[test]
fn present_files_are_not_changed() {
    for text in [
        include_str!("../../../examples/hello-course/course.json"),
        include_str!("../../../examples/completion-and-charts/course.json"),
    ] {
        let mut value: Value = serde_json::from_str(text).expect("json");
        let before = value.clone();
        assert!(!update_old_json(&mut value));
        assert_eq!(value, before);
    }
}

#[test]
fn half_old_and_hostile_files_are_refused_or_read() {
    for tracking in [
        json!({ "rule": "all", "mode": "any" }),
        json!({ "rule": "sometimes" }),
        json!({ "rule": 3 }),
        json!({ "variable": 3 }),
        json!({ "variable": ["done"] }),
        json!("all"),
    ] {
        let text = course_json(json!({ "tracking": tracking })).to_string();
        assert!(Course::from_json(&text).is_err(), "{text}");
    }
    let half = read(&course_json(json!({
        "tracking": { "mode": "all", "quiz": {}, "variable": "done" },
    })));
    assert_eq!(half.tracking.mode, TrackingMode::All);
    assert!(half.tracking.variable.is_some());

    let deep = format!(
        r#"{{"tracking":{{"rule":"all"}},"x":{}{}}}"#,
        "[".repeat(100_000),
        "]".repeat(100_000)
    );
    assert!(Course::from_json(&deep).is_err());
}

#[test]
fn errors_name_what_is_wrong_and_a_newer_file_says_so() {
    let mut course = course_json(json!({ "tracking": { "rule": "all" }, "colour": 1 }));
    let error = Course::from_json(&course.to_string()).expect_err("unknown field");
    assert!(error.to_string().contains("colour"), "{error}");

    course["schema_version"] = json!(99);
    let error = Course::from_json(&course.to_string()).expect_err("newer");
    assert!(error.to_string().contains("newer CourseCraft"), "{error}");
}

#[test]
fn ids_of_chart_words_are_the_present_ones() {
    for (old, present) in [
        (
            "slide/s1/object/o1/chart/category/0",
            "slide/s1/object/o1/categories/0",
        ),
        (
            "component/k1/object/o1/chart/series/11",
            "component/k1/object/o1/series/11/name",
        ),
        ("slide/s1/object/o1/title", "slide/s1/object/o1/title"),
        (
            "slide/s1/object/o1/categories/0",
            "slide/s1/object/o1/categories/0",
        ),
        (
            "slide/s1/object/o1/chart/category/x",
            "slide/s1/object/o1/chart/category/x",
        ),
        ("slide/chart/category/1", "slide/chart/category/1"),
        ("/", "/"),
        ("", ""),
    ] {
        assert_eq!(present_text_id(old), present);
    }
}

#[test]
fn translated_chart_words_move_and_a_present_one_stays() {
    let course = read(&course_json(json!({
        "tracking": { "rule": "all", "quiz": {} },
        "languages": [{ "tag": "fr", "texts": {
            "slide/s1/object/o1/chart/category/0": { "source": "North", "text": "Nord" },
            "slide/s1/object/o1/chart/series/0": { "source": "First", "text": "old" },
            "slide/s1/object/o1/series/0/name": { "source": "First", "text": "Premier" },
        }}],
    })));
    let texts: Vec<(&str, &str)> = course.languages[0]
        .texts
        .iter()
        .map(|(id, text)| (id.as_str(), text.text.as_str()))
        .collect();
    assert_eq!(
        texts,
        [
            ("slide/s1/object/o1/categories/0", "Nord"),
            ("slide/s1/object/o1/series/0/name", "Premier"),
        ]
    );
}
