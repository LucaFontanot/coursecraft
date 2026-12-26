//! Headless UI tests for the All triggers window.

use coursecraft_engine::Session;
use serde_json::{Value as Json, json};

use crate::test_harness::TestHarness;
use crate::triggers::ActionTag;

fn add(session: &mut Session, id: &str, params: Json) {
    session
        .execute(id, &params)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"));
}

fn set_variable(value: i64) -> Json {
    json!({
        "action": { "action": "set_variable", "variable": "v", "value": value },
        "when": { "event": "timeline_starts" },
    })
}

/// Triggers on two slides, a layer and a master, one of another kind.
fn harness() -> TestHarness {
    let mut s = Session::blank("Triggers");
    add(&mut s, "variable.add", json!({ "name": "v", "value": 0 }));
    add(
        &mut s,
        "slide.add",
        json!({ "id": "two", "title": "Second" }),
    );
    add(
        &mut s,
        "layer.add",
        json!({ "slide": "two", "id": "help", "name": "Help" }),
    );
    add(&mut s, "master.add", json!({}));
    for (slide, layer, trigger) in [
        ("slide1", None, set_variable(1)),
        ("two", None, set_variable(2)),
        (
            "two",
            None,
            json!({ "action": { "action": "exit_course" }, "when": { "event": "timeline_starts" } }),
        ),
        ("two", Some("help"), set_variable(3)),
        ("master1", None, set_variable(4)),
    ] {
        add(
            &mut s,
            "trigger.add",
            json!({ "slide": slide, "layer": layer, "trigger": trigger }),
        );
    }
    let mut h = TestHarness::new(s.course);
    super::all_triggers::open(&mut h.editor);
    h.idle_frame();
    h.idle_frame();
    h
}

fn key(slide: &str, layer: Option<&str>, index: usize) -> (String, Option<String>, usize) {
    (slide.to_owned(), layer.map(str::to_owned), index)
}

#[test]
fn lists_the_triggers_of_slides_layers_and_masters() {
    let mut h = harness();
    assert_eq!(h.editor.ui.all_triggers.drawn_rows, 5);
    assert!(h.find_text("5 triggers").is_some());
}

#[test]
fn filters_by_words_and_by_kind() {
    let mut h = harness();
    h.editor.ui.all_triggers.filter = "second".to_owned();
    h.idle_frame();
    assert_eq!(h.editor.ui.all_triggers.drawn_rows, 3);
    h.editor.ui.all_triggers.kind = Some(ActionTag::ExitCourse);
    h.idle_frame();
    assert_eq!(h.editor.ui.all_triggers.drawn_rows, 1);
    h.editor.ui.all_triggers.only_problems = true;
    h.editor.ui.trigger_issues_by_path.clear();
    h.idle_frame();
    assert_eq!(h.editor.ui.all_triggers.drawn_rows, 0);
}

#[test]
fn a_row_the_filter_hides_is_no_longer_selected() {
    let mut h = harness();
    h.editor.ui.all_triggers.selected = [key("slide1", None, 0), key("two", None, 1)]
        .into_iter()
        .collect();
    h.editor.ui.all_triggers.kind = Some(ActionTag::ExitCourse);
    h.idle_frame();
    let selected: Vec<_> = h.editor.ui.all_triggers.selected.iter().cloned().collect();
    assert_eq!(selected, [key("two", None, 1)]);
}

#[test]
fn turn_off_and_delete_are_one_undo_step_each() {
    let mut h = harness();
    let picked = [key("slide1", None, 0), key("two", Some("help"), 0)];
    h.editor.ui.all_triggers.selected = picked.iter().cloned().collect();
    h.idle_frame();
    let steps = h.editor.session.undo_len();
    let at = *h.find_texts("Turn off").last().expect("Turn off button");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.session.undo_len(), steps + 1);
    assert!(
        h.editor
            .session
            .course
            .slide("slide1")
            .expect("slide")
            .triggers[0]
            .disabled
    );
    assert_eq!(h.editor.ui.all_triggers.selected.len(), 2, "still selected");

    let at = *h.find_texts("Delete").last().expect("Delete button");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.session.undo_len(), steps + 2);
    let course = &h.editor.session.course;
    assert!(course.slide("slide1").expect("slide").triggers.is_empty());
    assert!(
        course.slide("two").expect("slide").layers[0]
            .triggers
            .is_empty()
    );
    assert!(h.editor.ui.all_triggers.selected.is_empty());
}

#[test]
fn opening_a_row_shows_its_owner_with_the_trigger_selected() {
    let mut h = harness();
    super::all_triggers::open_trigger(&mut h.editor, &key("two", Some("help"), 0), false);
    assert_eq!(h.editor.selection.slide, "two");
    assert_eq!(h.editor.selection.layer.as_deref(), Some("help"));
    assert!(!h.editor.ui.master_view);
    h.idle_frame();
    assert!(h.editor.ui.triggers.selected_rows.contains(&0));

    super::all_triggers::open_trigger(&mut h.editor, &key("master1", None, 0), true);
    assert!(h.editor.ui.master_view);
    assert_eq!(h.editor.selection.slide, "master1");
    assert!(h.editor.ui.trigger_form.is_some());
}

#[test]
fn two_thousand_triggers_draw_only_the_rows_in_view() {
    let mut s = Session::blank("Long");
    add(&mut s, "variable.add", json!({ "name": "v", "value": 0 }));
    let mut course = s.course;
    let one: coursecraft_course::Trigger =
        serde_json::from_value(set_variable(1)).expect("trigger");
    course.slide_mut("slide1").expect("slide").triggers = vec![one; 2000];
    let mut h = TestHarness::new(course);
    super::all_triggers::open(&mut h.editor);
    h.idle_frame();
    h.idle_frame();
    let drawn = h.editor.ui.all_triggers.drawn_rows;
    assert!(drawn > 5 && drawn < 100, "{drawn} rows drawn");
}
