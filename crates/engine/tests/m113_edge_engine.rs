//! Changing and deleting questions other things point at.

#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::useless_format
)]

use coursecraft_course::{Course, Severity};
use coursecraft_engine::Session;
use serde_json::json;

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| format!("{}: {}", i.path, i.message))
        .collect()
}

#[test]
fn engine_01_set_kind_mc_with_choice_selected_to_sequence_leaves_dead_trigger() {
    let mut s = Session::blank("SetKind Seq");
    let sid = s.course.scenes[0].slides[0].id.clone();
    s.execute(
        "question.insert",
        &json!({ "slide": sid, "kind": "multiple_choice", "prompt": "Pick" }),
    )
    .expect("insert mc");
    let first_choice = s
        .course
        .slide(&sid)
        .unwrap()
        .question
        .as_ref()
        .unwrap()
        .choices[0]
        .id
        .clone();
    s.execute("variable.add", &json!({ "name": "flag", "value": false }))
        .expect("var");
    // Add a choice_selected trigger on specific choice AND on any choice (choice: None)
    s.execute(
        "trigger.add",
        &json!({
            "slide": sid,
            "trigger": {
                "when": { "event": "choice_selected", "choice": first_choice },
                "action": { "action": "set_variable", "variable": "flag", "op": "assign", "value": true }
            }
        }),
    )
    .expect("trig1");
    s.execute(
        "trigger.add",
        &json!({
            "slide": sid,
            "trigger": {
                "when": { "event": "choice_selected" },
                "action": { "action": "set_variable", "variable": "flag", "op": "assign", "value": true }
            }
        }),
    )
    .expect("trig2");

    // Switch to Sequence: Sequence never fires ChoiceSelected!
    s.execute(
        "question.set_kind",
        &json!({ "slide": sid, "kind": "sequence" }),
    )
    .expect("set_kind sequence");
    let remaining: Vec<_> = s
        .course
        .slide(&sid)
        .unwrap()
        .triggers
        .iter()
        .filter(|t| matches!(t.when, coursecraft_course::Event::ChoiceSelected { .. }))
        .collect();
    println!("MC_TO_SEQUENCE_REMAINING_CHOICE_SELECTED_TRIGGERS: {remaining:?}");
    assert!(
        remaining.is_empty(),
        "question.set_kind -> sequence left dead ChoiceSelected triggers behind: {remaining:?}"
    );
}

#[test]
fn engine_02_set_kind_undo_and_banks_and_shared_layers() {
    // 1. Undo/redo of set_kind on a bank slide (MC -> Hotspot, MC -> DragDrop, MC -> Likert)
    let mut s = Session::blank("Bank SetKind");
    let b = s
        .execute("bank.create", &json!({ "title": "B1" }))
        .expect("bank");
    let bid = b["id"].as_str().unwrap().to_owned();
    let added = s
        .execute(
            "bank.add_question",
            &json!({ "bank": bid, "kind": "multiple_choice", "prompt": "Bank Q" }),
        )
        .expect("bank q");
    let bsid = added["id"].as_str().unwrap().to_owned();
    let before = s.course.clone();
    for target in ["hotspot", "drag_drop", "likert", "freeform", "fill_in"] {
        let u0 = s.undo_len();
        s.execute(
            "question.set_kind",
            &json!({ "slide": bsid, "kind": target }),
        )
        .unwrap_or_else(|e| panic!("bank set_kind -> {target} failed: {e}"));
        assert!(
            errors(&s.course).is_empty(),
            "bank set_kind -> {target} invalid: {:?}",
            errors(&s.course)
        );
        assert_eq!(
            s.undo_len(),
            u0 + 1,
            "bank set_kind -> {target} should push 1 undo step"
        );
        s.execute("edit.undo", &json!({})).expect("undo");
        assert_eq!(
            s.course, before,
            "bank set_kind -> {target} undo did not restore course!"
        );
    }
    // Same kind should be a no-op (0 undo steps)
    let u0 = s.undo_len();
    s.execute(
        "question.set_kind",
        &json!({ "slide": bsid, "kind": "multiple_choice" }),
    )
    .expect("same kind");
    println!("SET_KIND_SAME_KIND_UNDO_DELTA: {}", s.undo_len() - u0);

    // 2. question.delete when an untouched generated feedback layer is used by PauseTimeline trigger!
    let mut s2 = Session::blank("Shared Layer");
    let sid = s2.course.scenes[0].slides[0].id.clone();
    s2.execute(
        "question.insert",
        &json!({ "slide": sid, "kind": "multiple_choice", "prompt": "Q" }),
    )
    .expect("insert");
    let correct_layer = s2
        .course
        .slide(&sid)
        .unwrap()
        .question
        .as_ref()
        .unwrap()
        .correct_layer
        .clone()
        .unwrap();
    // Add a trigger that pauses the Correct layer's timeline!
    s2.execute(
        "trigger.add",
        &json!({
            "slide": sid,
            "trigger": {
                "when": { "event": "timeline_starts" },
                "action": { "action": "pause_timeline", "timeline": { "layer": correct_layer } }
            }
        }),
    )
    .expect("pause layer trigger");
    let del_res = s2.execute("question.delete", &json!({ "slide": sid }));
    println!("QUESTION_DELETE_WITH_PAUSE_TIMELINE_ON_CORRECT_LAYER: {del_res:?}");

    // 3. question.set_kind -> likert when correct_layer is shared with another trigger (e.g. a
    //    custom button showing the layer) — check whether match_feedback_wording rewrites it or
    //    whether untouched check holds.
    let mut s3 = Session::blank("Survey Delete");
    let sid3 = s3.course.scenes[0].slides[0].id.clone();
    s3.execute(
        "question.insert",
        &json!({ "slide": sid3, "kind": "likert", "prompt": "Rate" }),
    )
    .expect("insert likert");
    let layers_before = s3.course.slide(&sid3).unwrap().layers.len();
    s3.execute("question.delete", &json!({ "slide": sid3 }))
        .expect("delete likert");
    let layers_after = s3.course.slide(&sid3).unwrap().layers.len();
    println!("LIKERT_DELETE_LAYERS: before={layers_before} after={layers_after}");

    // 5. question.set_kind -> likert when correct_layer is ALSO shown by an author button!
    let mut s5 = Session::blank("Shared Correct Layer");
    let sid5 = s5.course.scenes[0].slides[0].id.clone();
    s5.execute(
        "question.insert",
        &json!({ "slide": sid5, "kind": "multiple_choice", "prompt": "Q" }),
    )
    .expect("ins5");
    let cl5 = s5
        .course
        .slide(&sid5)
        .unwrap()
        .question
        .as_ref()
        .unwrap()
        .correct_layer
        .clone()
        .unwrap();
    let btn5 = s5
        .execute(
            "object.add",
            &json!({
                "slide": sid5,
                "id": "show_cl",
                "name": "Show CL",
                "kind": { "type": "button", "label": "Show", "fill": "#2f6feb" },
                "frame": { "x": 40, "y": 600, "w": 100, "h": 40 }
            }),
        )
        .expect("btn5");
    let _ = btn5;
    s5.execute(
        "trigger.add",
        &json!({
            "slide": sid5,
            "trigger": {
                "when": { "event": "click", "object": "show_cl" },
                "action": { "action": "show_layer", "layer": cl5 }
            }
        }),
    )
    .expect("trig5");
    s5.execute(
        "question.set_kind",
        &json!({ "slide": sid5, "kind": "likert" }),
    )
    .expect("to likert");
    let heading_after = s5
        .course
        .slide(&sid5)
        .unwrap()
        .layer(&cl5)
        .unwrap()
        .objects
        .iter()
        .find_map(|o| match &o.kind {
            coursecraft_course::ObjectKind::Text { text, .. }
                if text == "Correct!" || text == "Thank you!" =>
            {
                Some(text.clone())
            }
            _ => None,
        });
    println!("SHARED_CORRECT_LAYER_HEADING_AFTER_SET_KIND_LIKERT: {heading_after:?}");

    assert!(
        del_res.is_ok(),
        "question.delete failed when a PauseTimeline trigger referenced the untouched Correct layer: {del_res:?}"
    );
}
