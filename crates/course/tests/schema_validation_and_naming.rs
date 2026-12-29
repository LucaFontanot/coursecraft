//! Regression tests for schema versioning, player preset version compatibility,
//! legacy chart translation key migration, hostile-number validation, and object
//! naming consistency.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{
    Course, ENGLISH_NAME_WORDS, Guide, MAX_COMPONENT_COPY_TRIGGERS, MAX_PASSING_POINTS,
    MAX_PHONE_ORDER, MAX_QUIZ_ATTEMPTS, Narration, Object, ObjectKind, PLAYER_PRESET_VERSION,
    PhoneLayout, PhoneObject, PlayerPreset, Severity, SpeechEngine, object_name_in, object_words,
};
use serde_json::json;

fn minimal_course() -> Course {
    Course::from_json(
        &json!({
            "schema_version": 1,
            "id": "course_test",
            "title": "Sample Course",
            "scenes": [{
                "id": "sc1",
                "title": "Scene One",
                "slides": [{
                    "id": "s1",
                    "title": "Slide One",
                    "duration_ms": 5000,
                    "objects": []
                }]
            }]
        })
        .to_string(),
    )
    .expect("minimal course parses")
}

fn error_messages(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| format!("{}: {}", i.path, i.message))
        .collect()
}

#[test]
fn old_chart_language_keys_migrate_when_chart_uses_present_format() {
    let raw = json!({
        "schema_version": 2,
        "id": "c",
        "title": "Course",
        "scenes": [{
            "id": "sc1",
            "title": "Main",
            "slides": [{
                "id": "s1",
                "title": "One",
                "objects": [{
                    "id": "ch1",
                    "frame": { "x": 0.0, "y": 0.0, "w": 400.0, "h": 300.0 },
                    "kind": {
                        "type": "chart",
                        "chart_kind": "column",
                        "categories": ["North", "South"],
                        "series": [{ "name": "Sales", "values": [1.0, 2.0] }]
                    }
                }]
            }]
        }],
        "languages": [{
            "tag": "de",
            "texts": {
                "slide/s1/object/ch1/chart/category/0": { "source": "North", "text": "Norden" },
                "slide/s1/object/ch1/chart/series/0": { "source": "Sales", "text": "Umsatz" }
            }
        }]
    });
    let course = Course::from_json(&raw.to_string()).expect("course parses");
    let texts = &course.languages[0].texts;
    assert!(
        texts.contains_key("slide/s1/object/ch1/categories/0")
            && texts.contains_key("slide/s1/object/ch1/series/0/name"),
        "expected legacy chart translation keys to migrate to present form, got: {:?}",
        texts.keys().collect::<Vec<_>>()
    );
}

#[test]
fn v2_fields_raise_saved_schema_version_while_v1_courses_stay_v1() {
    let mut course = minimal_course();
    let v1_saved: serde_json::Value =
        serde_json::from_str(&course.to_json().expect("serializes")).expect("json");
    assert_eq!(v1_saved["schema_version"], 1);

    course.player.phone_layout = PhoneLayout::Column;
    let v2_saved: serde_json::Value =
        serde_json::from_str(&course.to_json().expect("serializes")).expect("json");
    assert_eq!(v2_saved["schema_version"], 2);
}

#[test]
fn default_player_preset_writes_version_2_with_expanded_fields() {
    let course = minimal_course();
    let preset = PlayerPreset::from_course(&course);
    let json = preset.to_json().expect("preset json");
    let version = json["version"].as_u64().unwrap_or(0);
    assert_eq!(version, u64::from(PLAYER_PRESET_VERSION));
    assert_eq!(version, 2);
    assert!(json["player"].get("phone_layout").is_some());
}

#[test]
fn validation_rejects_out_of_range_narration_speed() {
    for bad_json_speed in ["-5.0", "0.0", "0.1", "4.5", "1e30"] {
        let raw = format!(
            r#"{{ "schema_version": 2, "id": "c", "title": "C",
                 "scenes": [{{ "id": "sc1", "title": "S", "slides": [{{
                     "id": "s1", "title": "One", "objects": [{{
                         "id": "a1",
                         "frame": {{ "x": 10.0, "y": 10.0, "w": 40.0, "h": 40.0 }},
                         "kind": {{
                             "type": "audio", "src": "voice.mp3",
                             "narration": {{ "text": "Hi", "engine": "kokoro", "speed": {bad_json_speed} }}
                         }}
                     }}]
                 }}] }}] }}"#
        );
        let c = Course::from_json(&raw).expect("parses");
        let errs = error_messages(&c);
        assert!(
            !errs.is_empty(),
            "Course::validate accepted hostile JSON narration.speed = {bad_json_speed}"
        );
    }
    for bad_speed in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -5.0, 0.0, 1e30] {
        let mut course = minimal_course();
        let mut audio: Object = serde_json::from_value(json!({
            "id": "a1",
            "frame": { "x": 10.0, "y": 10.0, "w": 40.0, "h": 40.0 },
            "kind": { "type": "audio", "src": "voice.mp3" }
        }))
        .expect("audio");
        if let ObjectKind::Audio { narration, .. } = &mut audio.kind {
            *narration = Some(Box::new(Narration {
                text: "Hello".into(),
                engine: SpeechEngine::Kokoro,
                voice: String::new(),
                voice_name: String::new(),
                speed: bad_speed,
                from_notes: false,
            }));
        }
        course.scenes[0].slides[0].objects.push(audio);
        let errs = error_messages(&course);
        assert!(
            !errs.is_empty(),
            "Course::validate accepted narration.speed = {bad_speed:?}"
        );
    }
}

#[test]
fn validation_rejects_out_of_range_question_defaults_and_question_bounds() {
    let mut course = minimal_course();
    course.question_defaults.points = Some(MAX_PASSING_POINTS + 1);
    course.question_defaults.attempts = Some(MAX_QUIZ_ATTEMPTS + 1);
    let errs = error_messages(&course);
    assert!(
        errs.iter().any(|e| e.contains("question_defaults/points"))
            && errs
                .iter()
                .any(|e| e.contains("question_defaults/attempts")),
        "expected errors for both question_defaults.points and attempts, got: {errs:?}"
    );

    let mut q_course = minimal_course();
    q_course.scenes[0].slides[0].question = Some(
        serde_json::from_value(json!({
            "kind": "true_false",
            "prompt": "True?",
            "choices": [
                { "id": "t", "text": "True", "correct": true },
                { "id": "f", "text": "False", "correct": false }
            ],
            "points": MAX_PASSING_POINTS + 1,
            "attempts": MAX_QUIZ_ATTEMPTS + 1
        }))
        .expect("question"),
    );
    let q_errs = error_messages(&q_course);
    assert!(
        q_errs.iter().any(|e| e.contains("question/points"))
            && q_errs.iter().any(|e| e.contains("question/attempts")),
        "expected errors for question points and attempts, got: {q_errs:?}"
    );
}

#[test]
fn validation_rejects_out_of_range_phone_order() {
    for bad_order in [0u16, MAX_PHONE_ORDER + 1, u16::MAX] {
        let mut course = minimal_course();
        let mut obj: Object = serde_json::from_value(json!({
            "id": "t1",
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 60.0 },
            "kind": { "type": "text", "text": "Hello" }
        }))
        .expect("text");
        obj.phone = Some(PhoneObject {
            hide: false,
            keep_with_next: false,
            order: Some(bad_order),
        });
        course.scenes[0].slides[0].objects.push(obj);
        let errs = error_messages(&course);
        assert!(
            !errs.is_empty(),
            "Course::validate accepted phone.order = {bad_order}"
        );
    }
}

#[test]
fn validation_rejects_out_of_range_guides_and_slide_guides() {
    for bad_json_at in ["1e38", "-1e38"] {
        let raw = format!(
            r#"{{ "schema_version": 2, "id": "c", "title": "C",
                 "editor": {{ "slide_guides": {{ "s1": [{{ "vertical": true, "at": {bad_json_at} }}] }} }},
                 "scenes": [{{ "id": "sc1", "title": "S", "slides": [{{ "id": "s1", "title": "One", "objects": [] }}] }}] }}"#
        );
        let c = Course::from_json(&raw).expect("parses");
        assert!(
            !error_messages(&c).is_empty(),
            "Course::validate accepted slide_guides at = {bad_json_at}"
        );
    }
    for bad_at in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e20, -1e20] {
        let mut course = minimal_course();
        course.editor.slide_guides.insert(
            "s1".into(),
            vec![Guide {
                vertical: true,
                at: bad_at,
            }],
        );
        assert!(
            !error_messages(&course).is_empty(),
            "Course::validate accepted slide_guides at = {bad_at:?}"
        );

        let mut course_global = minimal_course();
        course_global.editor.guides.push(Guide {
            vertical: false,
            at: bad_at,
        });
        assert!(
            !error_messages(&course_global).is_empty(),
            "Course::validate accepted global guides at = {bad_at:?}"
        );
    }
}

#[test]
fn validation_rejects_excessive_component_copy_triggers() {
    let mut course = minimal_course();
    let comp = serde_json::from_value(json!({
        "id": "comp1",
        "title": "Comp",
        "duration_ms": 5000,
        "objects": [{
            "id": "b1",
            "frame": { "x": 0.0, "y": 0.0, "w": 100.0, "h": 40.0 },
            "kind": { "type": "button", "label": "Go", "fill": "#2F6FEB" }
        }]
    }))
    .expect("comp");
    course.components.push(comp);
    let copy: coursecraft_course::ComponentCopy = serde_json::from_value(json!({
        "group": "g1",
        "component": "comp1",
        "parts": { "b1": "o1" },
        "triggers": vec![serde_json::Value::Null; MAX_COMPONENT_COPY_TRIGGERS + 1]
    }))
    .expect("copy");
    course.scenes[0].slides[0]
        .component_copies
        .push(copy.clone());
    assert!(
        !error_messages(&course).is_empty(),
        "Course::validate accepted ComponentCopy exceeding MAX_COMPONENT_COPY_TRIGGERS"
    );

    // Even with no declared components, excessive copy triggers must be rejected.
    let mut orphan = minimal_course();
    orphan.scenes[0].slides[0].component_copies.push(copy);
    assert!(
        !error_messages(&orphan).is_empty(),
        "Course::validate accepted orphan ComponentCopy exceeding MAX_COMPONENT_COPY_TRIGGERS"
    );
}

#[test]
fn object_name_uses_runs_and_path_text() {
    let mut course = minimal_course();
    let slide = &mut course.scenes[0].slides[0];
    slide.objects = vec![
        serde_json::from_value(json!({
            "id": "t_runs",
            "frame": { "x": 0.0, "y": 0.0, "w": 200.0, "h": 50.0 },
            "kind": {
                "type": "text",
                "text": "",
                "runs": [{ "text": "Hello from runs", "bold": true }]
            }
        }))
        .expect("t_runs"),
        serde_json::from_value(json!({
            "id": "p_text",
            "frame": { "x": 0.0, "y": 60.0, "w": 200.0, "h": 50.0 },
            "kind": {
                "type": "path",
                "points": [{ "x": 0.0, "y": 0.0 }, { "x": 100.0, "y": 0.0 }, { "x": 100.0, "y": 50.0 }],
                "closed": true,
                "outline": { "color": "#000000", "width": 1.0 },
                "text": { "text": "Hello from path" }
            }
        }))
        .expect("p_text"),
    ];
    assert_eq!(
        object_words(&slide.objects[0].kind).as_deref(),
        Some("Hello from runs")
    );
    assert_eq!(
        object_words(&slide.objects[1].kind).as_deref(),
        Some("Hello from path")
    );
    assert_eq!(
        object_name_in(slide, "t_runs", &ENGLISH_NAME_WORDS).as_deref(),
        Some("Hello from runs")
    );
    assert_eq!(
        object_name_in(slide, "p_text", &ENGLISH_NAME_WORDS).as_deref(),
        Some("Hello from path")
    );
}
