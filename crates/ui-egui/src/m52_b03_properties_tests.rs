//! Regression tests for M52 B-03 (Part 1): flush buffered Inspector and Notes
//! text edits before selection/state sync and before save/undo, without
//! re-committing stale buffers after an external undo/redo.

use crate::properties::InspectorTab;
use crate::test_harness::TestHarness;
use coursecraft_course::{Course, CropRect, ObjectKind};
use serde_json::json;

fn two_slide_course() -> Course {
    let raw = json!({
        "schema_version": 1,
        "id": "m52-b03",
        "title": "M52 B-03",
        "slide_size": { "w": 1280, "h": 720 },
        "masters": [{ "id": "m1", "title": "Default", "objects": [] }],
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [
                {
                    "id": "s1",
                    "title": "Slide 1",
                    "notes": "Initial notes",
                    "objects": [
                        {
                            "id": "img1",
                            "name": "Hero Photo",
                            "description": "Old description",
                            "frame": { "x": 40, "y": 40, "w": 200, "h": 150 },
                            "kind": {
                                "type": "image",
                                "src": "media/hero.png",
                                "alt": "Old alt",
                                "crop": { "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.8 },
                                "outline": { "color": "#112233", "width": 2.0 }
                            }
                        },
                        {
                            "id": "txt1",
                            "name": "Heading",
                            "frame": { "x": 300, "y": 40, "w": 240, "h": 60 },
                            "kind": {
                                "type": "text",
                                "text": "Original text"
                            }
                        }
                    ]
                },
                {
                    "id": "s2",
                    "title": "Slide 2",
                    "notes": "Slide 2 notes",
                    "objects": []
                }
            ]
        }]
    });
    serde_json::from_value(raw).expect("valid course")
}

#[test]
fn m52_b03_slide_notes_preserved_when_clicking_another_slide_or_object() {
    let mut h = TestHarness::new(two_slide_course());
    h.editor.ui.inspector_tab = InspectorTab::Slide;
    h.frame(vec![]);

    h.editor.ui.properties.slide_notes = "Edited notes on slide 1".to_owned();
    h.editor.ui.properties.slide_title = "Renamed Slide 1".to_owned();
    h.editor.selection.slide = "s2".to_owned();
    h.editor.selection.object = None;
    h.frame(vec![]);

    let slide1 = h.editor.session.course.slide("s1").expect("slide 1");
    assert_eq!(slide1.notes, "Edited notes on slide 1");
    assert_eq!(slide1.title, "Renamed Slide 1");
}

#[test]
fn m52_b03_object_inspector_fields_preserved_when_selecting_another_object() {
    let mut h = TestHarness::new(two_slide_course());
    h.editor.ui.inspector_tab = InspectorTab::Format;
    h.editor.selection.object = Some("img1".to_owned());
    h.frame(vec![]);

    h.editor.ui.properties.name = "Updated Photo".to_owned();
    h.editor.ui.properties.description = "Accessible description".to_owned();
    h.editor.ui.properties.image_alt = "Updated alt text".to_owned();

    // Switch selection to txt1 without losing focus on the previous fields.
    h.editor.selection.object = Some("txt1".to_owned());
    h.frame(vec![]);

    let slide1 = h.editor.session.course.slide("s1").expect("slide 1");
    let (img, _) = slide1.object("img1").expect("img1");
    assert_eq!(img.name, "Updated Photo");
    assert_eq!(img.description.as_deref(), Some("Accessible description"));
    match &img.kind {
        ObjectKind::Image {
            alt, crop, outline, ..
        } => {
            assert_eq!(alt, "Updated alt text");
            assert_eq!(
                *crop,
                Some(CropRect {
                    x: 0.1,
                    y: 0.1,
                    w: 0.8,
                    h: 0.8,
                })
            );
            assert_eq!(
                outline.as_ref().map(|o| o.color.0.as_str()),
                Some("#112233")
            );
        }
        other => panic!("expected image, got {other:?}"),
    }

    // Also test text_body preservation when switching from txt1 back to img1.
    h.editor.ui.properties.text_body = "Updated text body".to_owned();
    h.editor.selection.object = Some("img1".to_owned());
    h.frame(vec![]);

    let slide1 = h.editor.session.course.slide("s1").expect("slide 1");
    let (txt, _) = slide1.object("txt1").expect("txt1");
    match &txt.kind {
        ObjectKind::Text { text, .. } => assert_eq!(text, "Updated text body"),
        other => panic!("expected text, got {other:?}"),
    }
}

#[test]
fn m52_b03_undo_does_not_recommit_stale_properties_buffer() {
    let mut h = TestHarness::new(two_slide_course());
    h.editor.ui.inspector_tab = InspectorTab::Slide;
    h.frame(vec![]);

    // Commit an edit to slide 1 notes.
    h.editor
        .run(
            "slide.update",
            json!({ "slide": "s1", "notes": "Committed notes" }),
        )
        .expect("commit notes");
    h.frame(vec![]);
    assert_eq!(
        h.editor.session.course.slide("s1").expect("s1").notes,
        "Committed notes"
    );

    // Put an uncommitted edit in the buffer, then run edit.undo directly
    // (advancing session.revision without going through flush_pending_edits).
    h.editor.ui.properties.slide_notes = "Stale buffered notes".to_owned();
    h.editor.run("edit.undo", json!({})).expect("undo");
    assert_eq!(
        h.editor.session.course.slide("s1").expect("s1").notes,
        "Initial notes"
    );

    // Switching selection or flushing must NOT re-commit the stale buffer.
    h.editor.flush_pending_edits();
    h.editor.selection.slide = "s2".to_owned();
    h.frame(vec![]);

    assert_eq!(
        h.editor.session.course.slide("s1").expect("s1").notes,
        "Initial notes"
    );
}

#[test]
fn m52_b03_flush_pending_edits_commits_inspector_before_save() {
    let mut h = TestHarness::new(two_slide_course());
    h.editor.ui.inspector_tab = InspectorTab::Format;
    h.editor.selection.object = Some("img1".to_owned());
    h.frame(vec![]);

    h.editor.ui.properties.slide_notes = "Notes before save".to_owned();
    h.editor.ui.properties.name = "Name before save".to_owned();
    h.editor.flush_pending_edits();

    let slide1 = h.editor.session.course.slide("s1").expect("slide 1");
    assert_eq!(slide1.notes, "Notes before save");
    let (img, _) = slide1.object("img1").expect("img1");
    assert_eq!(img.name, "Name before save");
}
