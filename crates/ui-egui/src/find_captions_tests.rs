//! Find and replace in captions, together with the texts of the course.

use std::sync::Arc;

use coursecraft_course::ObjectKind;
use coursecraft_engine::Session;
use coursecraft_media::{Cue, parse_webvtt};
use serde_json::json;

use crate::find_captions::{Query, find, plan};
use crate::test_harness::TestHarness;

const VTT: &str = "WEBVTT\n\n00:00.000 --> 00:01.000\nA cat sleeps\n\n\
                   00:01.000 --> 00:02.000\nThe cat wakes up\n\n";

/// Slide 1 with the text "cat" and two clips that share one caption file.
fn harness() -> TestHarness {
    let mut s = Session::blank("Course");
    for (id, kind) in [
        ("words", json!({ "type": "text", "text": "One cat" })),
        (
            "first",
            json!({ "type": "audio", "src": "a.mp3", "captions": "a.vtt" }),
        ),
        (
            "second",
            json!({ "type": "audio", "src": "a.mp3", "captions": "a.vtt" }),
        ),
    ] {
        s.execute(
            "object.add",
            &json!({
                "slide": "slide1",
                "id": id,
                "kind": kind,
                "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 40.0 },
            }),
        )
        .expect("object");
    }
    let mut h = TestHarness::new(s.course);
    h.editor
        .media
        .push("a.vtt".to_owned(), Arc::from(VTT.as_bytes()));
    h
}

fn cat() -> Query<'static> {
    Query {
        text: "cat",
        case_sensitive: false,
        whole_word: false,
    }
}

fn file(h: &TestHarness, id: &str) -> String {
    let slide = h.editor.session.course.slide("slide1").expect("slide1");
    match slide.object(id).map(|(object, _)| &object.kind) {
        Some(ObjectKind::Audio {
            captions: Some(file),
            ..
        }) => file.clone(),
        _ => panic!("{id} has no captions"),
    }
}

fn cues(h: &TestHarness, id: &str) -> Vec<Cue> {
    let bytes = h.editor.media.get(&file(h, id)).expect("caption file");
    parse_webvtt(bytes).expect("captions")
}

#[test]
fn captions_are_found_with_the_clip_and_the_cue() {
    let h = harness();
    let (hits, more) = find(&h.editor, cat());
    assert!(!more);
    let places: Vec<_> = hits
        .iter()
        .map(|hit| (hit.object.as_deref().unwrap_or(""), hit.field.as_str()))
        .collect();
    assert_eq!(
        places,
        [
            ("first", "captions/0"),
            ("first", "captions/1"),
            ("second", "captions/0"),
            ("second", "captions/1"),
        ]
    );
}

#[test]
fn replacing_one_caption_leaves_the_other_clip_alone() {
    let mut h = harness();
    let (hits, _) = find(&h.editor, cat());
    let changes = plan(&mut h.editor, cat(), "dog", hits.get(1));
    assert_eq!((changes.replaced, changes.steps.len()), (1, 1));
    h.editor.run_batch(&changes.steps).expect("replaced");
    let texts: Vec<String> = cues(&h, "first").into_iter().map(|cue| cue.text).collect();
    assert_eq!(texts, ["A cat sleeps", "The dog wakes up"]);
    assert_eq!(file(&h, "second"), "a.vtt");
}

#[test]
fn a_caption_is_not_left_empty() {
    let mut h = harness();
    let query = Query {
        text: "A cat sleeps",
        ..cat()
    };
    let changes = plan(&mut h.editor, query, "", None);
    assert_eq!((changes.replaced, changes.skipped_empty), (0, 1));
    assert!(changes.steps.is_empty() && changes.added.is_empty());
}

#[test]
fn replace_all_in_the_window_is_one_undo_step() {
    let mut h = harness();
    h.idle_frame();
    let before = h.editor.session.course.clone();
    crate::find::open(&mut h.editor);
    h.editor.ui.find.query = "cat".to_owned();
    h.editor.ui.find.replacement = "dog".to_owned();
    h.idle_frame();
    h.idle_frame();
    let button = h.find_text("Replace all").expect("Replace all");
    h.click_at(button);
    h.idle_frame();
    assert_eq!(file(&h, "first"), file(&h, "second"));
    assert_ne!(file(&h, "first"), "a.vtt");
    assert_eq!(cues(&h, "first")[0].text, "A dog sleeps");
    assert!(
        h.editor
            .session
            .course
            .to_json()
            .expect("json")
            .contains("One dog")
    );
    h.editor.session.undo().expect("undo");
    assert_eq!(h.editor.session.course, before);
}
