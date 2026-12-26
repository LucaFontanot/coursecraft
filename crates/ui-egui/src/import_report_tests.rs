//! The Import report window: rows by area, the way to a slide and object, the filter, the
//! text copy and the notes.

use coursecraft_course::Course;

use crate::import_report::{ImportAdvice, ImportArea, ImportRow};
use crate::test_harness::TestHarness;

fn course() -> Course {
    let raw = serde_json::json!({
        "schema_version": 1,
        "id": "c-import",
        "title": "Imported course",
        "slide_size": { "w": 960, "h": 540 },
        "scenes": [{
            "id": "scene1",
            "title": "Scene",
            "slides": [
                { "id": "slide1", "title": "One", "duration_ms": 5000, "objects": [] },
                { "id": "slide2", "title": "Two", "duration_ms": 5000, "objects": [{
                    "id": "obj1",
                    "name": "Box",
                    "frame": { "x": 100.0, "y": 50.0, "w": 200.0, "h": 100.0 },
                    "kind": { "type": "shape", "shape": "rectangle", "fill": "#ffffff" }
                }] }
            ]
        }]
    });
    Course::from_json(&raw.to_string()).expect("course parses")
}

fn row(area: ImportArea, text: &str, slide: Option<&str>, object: Option<&str>) -> ImportRow {
    ImportRow {
        area,
        text: text.to_owned(),
        slide: slide.map(str::to_owned),
        object: object.map(str::to_owned),
        advice: (area == ImportArea::Triggers).then_some(ImportAdvice::MakeTrigger),
    }
}

fn harness() -> TestHarness {
    let mut h = TestHarness::new_with_size(course(), (1280.0, 800.0));
    h.editor.set_import_rows(
        "The whole report.",
        "Imported 2 slides.",
        vec![
            row(ImportArea::Course, "A setting", None, None),
            row(
                ImportArea::Triggers,
                "Slide 2: event left out",
                Some("slide2"),
                Some("obj1"),
            ),
            row(ImportArea::Objects, "Slide 1: dial", Some("slide1"), None),
        ],
    );
    h.idle_frame();
    h.idle_frame();
    h
}

#[test]
fn a_row_leads_to_its_slide_and_object() {
    let mut h = harness();
    assert!(h.find_text("Imported 2 slides.").is_some());
    assert!(
        h.find_text("Make the trigger again in the Triggers panel.")
            .is_some()
    );
    let at = h.find_text("Slide 2: event left out").expect("the row");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.selection.slide, "slide2");
    assert_eq!(h.editor.selection.object.as_deref(), Some("obj1"));
    assert!(
        h.editor.ui.pptx_import_report.is_none(),
        "the window makes way for the slide"
    );
    h.editor.open_import_report();
    assert!(h.editor.ui.pptx_import_report.is_some());
}

#[test]
fn a_new_object_with_an_old_id_is_not_the_one_the_row_is_about() {
    let mut h = harness();
    h.editor
        .run(
            "object.update",
            serde_json::json!({ "slide": "slide2", "object": "obj1", "name": "New" }),
        )
        .expect("renamed");
    h.editor.keep_import_rows_as_notes();
    let comments = &h.editor.session.course.comments;
    assert_eq!(comments[1].slide_id, "slide2");
    assert_eq!((comments[1].x, comments[1].y), (None, None));
    let at = h.find_text("Slide 2: event left out").expect("the row");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.selection.slide, "slide2");
    assert_eq!(h.editor.selection.object, None);
}

#[test]
fn an_object_that_is_gone_leads_to_its_slide() {
    let mut h = harness();
    h.editor.ui.import_report.rows[1].object = Some("gone".to_owned());
    let at = h.find_text("Slide 2: event left out").expect("the row");
    h.click_at(at);
    h.idle_frame();
    assert_eq!(h.editor.selection.slide, "slide2");
    assert_eq!(h.editor.selection.object, None);
}

#[test]
fn the_filter_leaves_the_rows_that_hold_the_words() {
    let mut h = harness();
    h.editor.ui.import_report.filter = "DIAL".to_owned();
    h.idle_frame();
    assert!(h.find_text("Slide 1: dial").is_some());
    assert!(h.find_text("Slide 2: event left out").is_none());
    h.editor.ui.import_report.filter = "nothing like it".to_owned();
    h.idle_frame();
    assert!(h.find_text("No row matches the filter.").is_some());
}

#[test]
fn rows_kept_as_notes_are_comments_on_their_slides_once_and_in_one_step() {
    let mut h = harness();
    let before = h.editor.session.undo_len();
    h.editor.keep_import_rows_as_notes();
    let comments = h.editor.session.course.comments.clone();
    assert_eq!(comments.len(), 3);
    assert_eq!(h.editor.session.undo_len(), before + 1);
    // Without a slide of its own a row goes on the first slide.
    assert_eq!(comments[0].slide_id, "slide1");
    assert_eq!(comments[1].slide_id, "slide2");
    assert_eq!((comments[1].x, comments[1].y), (Some(200.0), Some(100.0)));
    assert!(comments[1].text.starts_with("Slide 2: event left out\n"));

    h.editor.keep_import_rows_as_notes();
    assert_eq!(h.editor.session.course.comments.len(), 3);
    assert_eq!(h.editor.session.undo_len(), before + 1);

    h.editor.run("edit.undo", serde_json::json!({}));
    assert!(h.editor.session.course.comments.is_empty());
    h.editor.ui.import_report.filter = "dial".to_owned();
    h.editor.keep_import_rows_as_notes();
    assert_eq!(h.editor.session.course.comments.len(), 1);
}

#[test]
fn the_window_opens_again_until_the_course_is_replaced() {
    let mut h = harness();
    h.editor.ui.pptx_import_report = None;
    h.idle_frame();
    assert!(h.find_text("Imported 2 slides.").is_none());
    h.editor.open_import_report();
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Slide 1: dial").is_some());

    h.editor.replace_course(course());
    assert!(!h.editor.ui.import_report.available());
    h.editor.open_import_report();
    assert!(h.editor.ui.pptx_import_report.is_none());
}

#[test]
fn a_very_long_report_is_cut_and_says_so() {
    let mut h = TestHarness::new_with_size(course(), (1280.0, 800.0));
    let rows = (0..10_005)
        .map(|n| row(ImportArea::Objects, &format!("Item {n}"), None, None))
        .collect();
    h.editor.set_import_rows("All", "Intro", rows);
    let state = &h.editor.ui.import_report;
    assert_eq!(state.rows.len(), 10_001);
    assert_eq!(state.rows[10_000].text, "…and 5 more.");
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Item 0").is_some());
}
