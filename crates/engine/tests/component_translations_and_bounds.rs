//! Regression tests for component translation handoffs, command input bounds,
//! player preset versioning, chart schema versioning, and single-language XLIFF
//! word-bank validation.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use coursecraft_course::{Course, ObjectKind, PLAYER_PRESET_VERSION};
use coursecraft_engine::Session;
use coursecraft_format::languages::course_in_language;
use serde_json::{Value as Json, json};

fn exec(s: &mut Session, cmd: &str, params: Json) -> Json {
    s.execute(cmd, &params)
        .unwrap_or_else(|e| panic!("{cmd}({params}) failed: {e}"))
}

fn assert_refused_unchanged(s: &mut Session, cmd: &str, params: Json) {
    let before_course = s.course.clone();
    let before_rev = s.revision;
    let before_undo = s.undo_len();
    let res = s.execute(cmd, &params);
    assert!(
        res.is_err(),
        "expected {cmd}({params}) to be refused, but it succeeded with {res:?}"
    );
    assert_eq!(s.course, before_course, "{cmd} mutated course on failure");
    assert_eq!(s.revision, before_rev, "{cmd} bumped revision on failure");
    assert_eq!(s.undo_len(), before_undo, "{cmd} pushed undo on failure");
}

fn text_of(course: &Course, slide_id: &str, obj_id: &str) -> String {
    let (obj, _) = course
        .slide(slide_id)
        .expect("slide")
        .object(obj_id)
        .expect("object");
    match &obj.kind {
        ObjectKind::Text { text, .. } => text.clone(),
        ObjectKind::Button { label, .. } => label.clone(),
        _ => panic!("not text/button"),
    }
}

#[test]
fn component_detach_delete_and_create_keep_translations_when_other_slide_differs() {
    let mut s = Session::blank("Comp Trans");
    let t_comp = exec(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "text", "text": "Continue" },
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 40.0 }
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let s2 = exec(&mut s, "slide.add", json!({ "title": "Slide 2" }))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let t_other = exec(
        &mut s,
        "object.add",
        json!({
            "slide": s2,
            "kind": { "type": "text", "text": "Continue" },
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 40.0 }
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();

    exec(&mut s, "language.add", json!({ "language": "fr" }));
    exec(
        &mut s,
        "language.set_text",
        json!({
            "language": "fr",
            "id": format!("slide/slide1/object/{t_comp}/text"),
            "text": "Continuer"
        }),
    );
    exec(
        &mut s,
        "language.set_text",
        json!({
            "language": "fr",
            "id": format!("slide/{s2}/object/{t_other}/text"),
            "text": "Poursuivre"
        }),
    );

    // Creating a component from a translated slide object keeps its specific translation.
    let created = exec(
        &mut s,
        "component.create",
        json!({ "slide": "slide1", "objects": [t_comp], "name": "Cta" }),
    );
    let comp_id = created["id"].as_str().unwrap().to_owned();
    let group_id = created["group"].as_str().unwrap().to_owned();
    let fr_after_create = course_in_language(&s.course, "fr").unwrap();
    assert_eq!(text_of(&fr_after_create, "slide1", &t_comp), "Continuer");
    assert_eq!(text_of(&fr_after_create, &s2, &t_other), "Poursuivre");

    // Detaching keeps the component's translation even though slide2 translates "Continue" differently.
    let mut s_delete = Session::new(s.course.clone());
    exec(
        &mut s,
        "component.detach",
        json!({ "slide": "slide1", "group": group_id }),
    );
    let fr_after_detach = course_in_language(&s.course, "fr").unwrap();
    assert_eq!(text_of(&fr_after_detach, "slide1", &t_comp), "Continuer");

    // Deleting the component with copies="keep" also keeps its translation.
    exec(
        &mut s_delete,
        "component.delete",
        json!({ "component": comp_id, "copies": "keep" }),
    );
    let fr_after_del = course_in_language(&s_delete.course, "fr").unwrap();
    assert_eq!(text_of(&fr_after_del, "slide1", &t_comp), "Continuer");
}

#[test]
fn course_set_question_defaults_refuses_out_of_range_points_and_attempts() {
    let mut s = Session::blank("Defaults");
    assert_refused_unchanged(
        &mut s,
        "course.set_question_defaults",
        json!({ "points": u32::MAX }),
    );
    assert_refused_unchanged(
        &mut s,
        "course.set_question_defaults",
        json!({ "attempts": u32::MAX }),
    );
}

#[test]
fn object_set_backdrop_and_background_layers_refuse_out_of_range_values() {
    let mut s = Session::blank("Backdrop");
    let sh = exec(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "kind": { "type": "shape", "shape": "rectangle", "fill": "#2F6FEB" },
            "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 100.0 }
        }),
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_refused_unchanged(
        &mut s,
        "object.set_backdrop",
        json!({ "slide": "slide1", "object": sh, "backdrop": { "blur": 9999.0 } }),
    );
    assert_refused_unchanged(
        &mut s,
        "object.set_backdrop",
        json!({ "slide": "slide1", "object": sh, "backdrop": { "blur": -10.0 } }),
    );
    assert_refused_unchanged(
        &mut s,
        "slide.set_background",
        json!({ "slide": "slide1", "layers": [{ "color": "#112233", "opacity": 5.0 }] }),
    );
    assert_refused_unchanged(
        &mut s,
        "slide.set_background",
        json!({ "slide": "slide1", "layers": [{ "color": "#112233", "opacity": -0.5 }] }),
    );
}

#[test]
fn course_import_xliff_refuses_word_bank_with_dropped_blank() {
    let mut s = Session::blank("WB Import");
    exec(
        &mut s,
        "question.insert",
        json!({ "slide": "slide1", "kind": "word_bank", "prompt": "Fill" }),
    );
    exec(
        &mut s,
        "question.set_word_bank_text",
        json!({ "slide": "slide1", "text": "The cat {sat} on the {mat}." }),
    );
    let bad_xliff = r#"<?xml version="1.0" encoding="UTF-8"?>
<xliff version="1.2"><file source-language="en" target-language="fr"><body>
<trans-unit id="slide/slide1/question/word_bank_text">
  <source>The cat {sat} on the {mat}.</source>
  <target>Le chat {s'est assis} sur le tapis.</target>
</trans-unit>
</body></file></xliff>"#;
    let res = exec(&mut s, "course.import_xliff", json!({ "xliff": bad_xliff }));
    assert_eq!(res["applied"].as_u64(), Some(0), "{res}");
    assert_eq!(
        res["placeholder_mismatch"],
        json!(["slide/slide1/question/word_bank_text"])
    );
}

#[test]
fn chart_insert_writes_schema_version_2_when_series_uses_auto_colors() {
    let mut s = Session::blank("Chart Version");
    let before: Json = serde_json::from_str(&s.course.to_json().unwrap()).unwrap();
    assert_eq!(before["schema_version"], 1);

    exec(
        &mut s,
        "chart.insert",
        json!({ "slide": "slide1", "chart_kind": "column" }),
    );
    let after: Json = serde_json::from_str(&s.course.to_json().unwrap()).unwrap();
    assert_eq!(after["schema_version"], 2);
}

#[test]
fn player_preset_reads_v1_and_v2_and_refuses_future_version_plainly() {
    let mut s = Session::blank("Preset");
    let exported = exec(&mut s, "course.export_player", json!({}));
    assert_eq!(exported["version"], u64::from(PLAYER_PRESET_VERSION));
    exec(&mut s, "course.import_player", json!({ "json": exported }));

    // A version-1 preset from an older release still imports cleanly.
    let v1_preset = json!({
        "version": 1,
        "player": { "show_nav": false },
        "theme": { "bar": "#1B1B1B", "bar_text": "#FFFFFF", "mode": "dark" }
    });
    exec(&mut s, "course.import_player", json!({ "json": v1_preset }));
    assert!(!s.course.player.show_nav);

    // A future version with unknown fields reports unsupported version, not a raw unknown-field error.
    let future = json!({
        "version": PLAYER_PRESET_VERSION + 1,
        "player": { "from_future": true },
        "theme": { "bar": "#1B1B1B", "bar_text": "#FFFFFF" }
    });
    let err = s
        .execute("course.import_player", &json!({ "json": future }))
        .unwrap_err()
        .to_string();
    assert!(err.contains("unsupported player preset version"), "{err}");
    assert!(!err.contains("unknown field"), "{err}");
}
