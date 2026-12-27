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

fn chart_object(id: &str, kind: &Value) -> Value {
    json!({
        "id": id,
        "name": id,
        "frame": { "x": 10.0, "y": 10.0, "w": 600.0, "h": 400.0 },
        "kind": kind,
    })
}

fn chart_course(kind: &Value) -> Value {
    course_json(json!({
        "scenes": [{ "id": "sc", "title": "Main", "slides": [
            { "id": "s1", "title": "One", "objects": [chart_object("o1", kind)] },
        ]}],
    }))
}

/// The chart as the course writes it after reading `kind`.
fn chart_saved(kind: &Value) -> Value {
    let course = read(&chart_course(kind));
    assert_eq!(errors(&course), Vec::<String>::new());
    let saved: Value = serde_json::from_str(&settled(&course)).expect("json");
    saved["scenes"][0]["slides"][0]["objects"][0]["kind"].clone()
}

#[test]
fn a_column_chart_keeps_its_data_and_look() {
    let saved = chart_saved(&json!({
        "type": "chart",
        "chart": "column",
        "title": "Visits",
        "categories": ["North", "South", "East"],
        "series": [
            { "name": "First", "values": [12.0, 8.5] },
            { "name": "Second", "values": [15.0, null, -2.0], "color": "#0B7F72" },
        ],
        "legend": "right",
        "labels": "value",
        "style": { "font": "Inter", "size": 16.0, "color": "#1D1D1F", "bold": false },
    }));
    assert_eq!(
        saved,
        json!({
            "type": "chart",
            "chart_kind": "column",
            "title": "Visits",
            "categories": ["North", "South", "East"],
            "series": [
                { "name": "First", "values": [12.0, 8.5, null] },
                { "name": "Second", "values": [15.0, null, -2.0], "color": "#0B7F72" },
            ],
            "legend": "right",
            "show_values": true,
            "font": "Inter",
            "text_size": 16.0,
            "text_color": "#1D1D1F",
        })
    );
}

#[test]
fn a_pie_keeps_its_labels_colours_and_names() {
    let pie = |more: Value| {
        let mut kind = json!({
            "type": "chart",
            "chart": "pie",
            "categories": ["A", "B", "C"],
            "series": [{ "name": "Share", "values": [1.0, 2.0] }],
            "style": { "font": "Open Sans", "size": 20.0, "color": "#1F1F1F", "bold": false },
        });
        if let (Some(kind), Value::Object(more)) = (kind.as_object_mut(), more) {
            kind.extend(more);
        }
        chart_saved(&kind)
    };
    // The name of the old default font meant the font of the theme.
    assert_eq!(
        pie(json!({})),
        json!({
            "type": "chart",
            "chart_kind": "pie",
            "categories": ["A", "B", "C"],
            "series": [{ "name": "Share", "values": [1.0, 2.0, null] }],
            "slice_labels": "none",
            "text_size": 20.0,
            "text_color": "#1F1F1F",
        })
    );
    let value = pie(json!({ "labels": "value" }));
    assert_eq!(value["show_values"], true);
    assert_eq!(value["slice_labels"], "value");
    let percent = pie(json!({ "labels": "percent" }));
    assert_eq!(percent.get("show_values"), None);
    assert_eq!(percent.get("slice_labels"), None);
    // The names were on the slices; they are in the legend now.
    assert_eq!(pie(json!({ "legend": "none" })).get("legend"), None);
    assert_eq!(pie(json!({ "legend": "right" }))["legend"], "right");

    // The slices stay automatic, and the colour is there for another chart type.
    let own = pie(json!({
        "series": [{ "name": "Share", "values": [1.0, 2.0, 3.0], "color": "#0B7F72" }],
    }));
    assert_eq!(own["series"][0]["color"], "#0B7F72");
    assert_eq!(own["series"][0]["point_colors"], json!([null, null, null]));
}

#[test]
fn the_other_choices_of_a_chart_are_read() {
    let line = |more: Value| {
        let mut kind = json!({
            "type": "chart",
            "chart": "line",
            "categories": ["A"],
            "series": [{ "name": "One", "values": [1.0] }],
        });
        if let (Some(kind), Value::Object(more)) = (kind.as_object_mut(), more) {
            kind.extend(more);
        }
        chart_saved(&kind)
    };
    // A chart that is no pie wrote the value; one series never had a legend.
    let percent = line(json!({ "labels": "percent", "legend": "top" }));
    assert_eq!(percent["show_values"], true);
    assert_eq!(percent.get("slice_labels"), None);
    assert_eq!(percent["legend"], "none");
    assert_eq!(percent["text_size"], 20.0);

    let bold = line(json!({ "style": { "bold": true, "italic": true } }));
    assert_eq!(
        (&bold["bold"], &bold["italic"]),
        (&json!(true), &json!(true))
    );
    let heavy = line(json!({ "style": { "weight": 800 } }));
    assert_eq!(heavy["bold"], true);
    let light = line(json!({ "style": { "bold": true, "weight": 300 } }));
    assert_eq!(light.get("bold"), None);

    let values: Vec<f64> = (0..100).map(f64::from).collect();
    let names: Vec<String> = values.iter().map(f64::to_string).collect();
    let long = line(json!({
        "categories": names,
        "series": [{ "name": "One", "values": values }],
    }));
    assert_eq!(long["categories"].as_array().map(Vec::len), Some(100));
}

#[test]
fn a_real_open_sans_of_the_course_stays_the_font() {
    let mut course = chart_course(&json!({
        "type": "chart",
        "chart": "bar",
        "categories": ["A"],
        "series": [{ "name": "One", "values": [1.0] }],
        "style": { "font": "Open Sans" },
    }));
    course["fonts"] = json!([{ "family": "Open Sans", "style": "regular", "src": "fonts/a.ttf" }]);
    let saved = read(&course).to_json().expect("writes");
    let saved: Value = serde_json::from_str(&saved).expect("json");
    let kind = &saved["scenes"][0]["slides"][0]["objects"][0]["kind"];
    assert_eq!(kind["font"], "Open Sans");
}

#[test]
fn charts_are_read_on_layers_banks_and_components() {
    let kind = json!({
        "type": "chart",
        "chart": "bar",
        "categories": ["A"],
        "series": [{ "name": "One", "values": [1.0] }],
    });
    let slide = |id: &str| json!({ "id": id, "title": id, "objects": [chart_object("o", &kind)] });
    let course = read(&course_json(json!({
        "scenes": [{ "id": "sc", "title": "Main", "slides": [{
            "id": "s1",
            "title": "One",
            "layers": [{ "id": "l", "name": "Layer", "objects": [chart_object("o", &kind)] }],
        }]}],
        "banks": [{ "id": "b", "title": "Bank", "slides": [slide("b1")] }],
        "templates": [slide("t1")],
        "components": [slide("k1")],
    })));
    let saved = settled(&course);
    assert_eq!(saved.matches("\"chart_kind\": \"bar\"").count(), 4);
}

#[test]
fn what_is_not_allowed_any_more_stays_and_is_reported() {
    let title = "\u{4e16}".repeat(200);
    let course = read(&chart_course(&json!({
        "type": "chart",
        "chart": "bar",
        "title": title,
        "categories": ["A"],
        "series": [{ "name": "One", "values": [1.0] }],
    })));
    assert!(course.to_json().expect("writes").contains(&title));
    assert_eq!(errors(&course).len(), 1);

    let course = read(&course_json(json!({
        "masters": [{ "id": "m", "title": "Master", "objects": [chart_object("o", &json!({
            "type": "chart",
            "chart": "bar",
            "categories": ["A"],
            "series": [{ "name": "One", "values": [1.0] }],
        }))] }],
    })));
    assert_eq!(course.masters[0].objects.len(), 1);
    assert_eq!(errors(&course).len(), 1);
}

#[test]
fn half_old_and_hostile_charts_do_not_panic() {
    for kind in [
        json!({ "type": "chart", "chart": "column", "chart_kind": "bar" }),
        json!({ "type": "chart", "chart": "radar" }),
        json!({ "type": "chart", "chart": 3 }),
        json!({ "type": "chart", "chart": "pie", "labels": "all" }),
        json!({ "type": "chart", "chart": "pie", "labels": 1 }),
        json!({ "type": "chart", "chart": "pie", "legend": "left side" }),
        json!({ "type": "chart", "chart": "pie", "style": 1 }),
        json!({ "type": "chart", "chart": "pie", "style": { "size": "big" } }),
        json!({ "type": "chart", "chart": "pie", "categories": 1 }),
        json!({ "type": "chart", "chart": "pie", "series": [1] }),
        json!({ "type": "chart", "chart": "pie", "series": { "name": "x" } }),
        json!({ "type": "chart", "chart": "pie", "series": [{ "values": 1 }] }),
        json!({ "type": "chart", "chart": "pie", "wrong": 1 }),
    ] {
        let text = chart_course(&kind).to_string();
        assert!(Course::from_json(&text).is_err(), "{kind}");
    }
    // Empty, or with more values than names: read, and an error of the course.
    for kind in [
        json!({ "type": "chart", "chart": "pie" }),
        json!({ "type": "chart", "chart": "line", "categories": ["A"], "series": [{}, {
            "name": "Long", "values": [1.0, 2.0],
        }] }),
    ] {
        assert!(!errors(&read(&chart_course(&kind))).is_empty(), "{kind}");
    }
}

#[test]
fn gaps_written_out_have_an_end() {
    // 1,200 gaps a chart: a file of some hundred kilobytes would ask for millions.
    let chart = json!({
        "type": "chart",
        "chart": "bar",
        "categories": vec![""; 100],
        "series": vec![json!({}); 12],
    });
    let mut value = json!(vec![chart; 1_000]);
    assert!(update_old_json(&mut value));
    let gaps: usize = value
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|chart| chart["series"].as_array().into_iter().flatten())
        .map(|series| series["values"].as_array().map_or(0, Vec::len))
        .sum();
    assert_eq!(gaps, 1_000_000);
}
