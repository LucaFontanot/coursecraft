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
fn captions_of_a_shared_file_are_listed_once_with_the_clip_and_the_cue() {
    let h = harness();
    let (hits, more) = find(&h.editor, cat());
    assert!(!more);
    let places: Vec<_> = hits
        .iter()
        .map(|hit| (hit.object.as_deref().unwrap_or(""), hit.field.as_str()))
        .collect();
    assert_eq!(places, [("first", "captions/0"), ("first", "captions/1")]);
}

#[test]
fn replacing_one_caption_keeps_the_file_shared() {
    let mut h = harness();
    let (hits, _) = find(&h.editor, cat());
    let changes = plan(&mut h.editor, cat(), "dog", hits.get(1));
    assert_eq!((changes.replaced, changes.steps.len()), (1, 2));
    h.editor.run_batch(&changes.steps).expect("replaced");
    let texts: Vec<String> = cues(&h, "first").into_iter().map(|cue| cue.text).collect();
    assert_eq!(texts, ["A cat sleeps", "The dog wakes up"]);
    assert_eq!(file(&h, "second"), file(&h, "first"));
    assert_ne!(file(&h, "second"), "a.vtt");
}

#[test]
fn only_the_words_of_the_file_change() {
    let source = "WEBVTT\n\nNOTE the cat file\n\nSTYLE\n::cue(cat) {}\n\n\
                  late\n00:05.000 --> 00:06.000 align:start\n<v Cat>A <i>cat</i> and a c<b>at</b>\n\n\
                  bad cue\n\n00:01.000 --> 00:02.000 line:0\nOne cat\n";
    let mut h = harness();
    h.editor.media.retain(|(name, _)| name != "a.vtt");
    h.editor
        .media
        .push("a.vtt".to_owned(), Arc::from(source.as_bytes()));
    let changes = plan(&mut h.editor, cat(), "dog", None);
    assert_eq!((changes.replaced, changes.skipped_tags), (2, 2));
    h.editor.run_batch(&changes.steps).expect("replaced");
    let bytes = h
        .editor
        .media
        .get(&file(&h, "first"))
        .expect("caption file");
    assert_eq!(
        String::from_utf8_lossy(bytes),
        source
            .replace("<i>cat</i>", "<i>dog</i>")
            .replace("One cat", "One dog")
    );
}

#[test]
fn captions_of_feedback_layouts_and_templates_are_reached() {
    let mut h = harness();
    let with_clip = |id: &str| -> coursecraft_course::Slide {
        serde_json::from_value(json!({
            "id": id,
            "title": id,
            "objects": [{
                "id": "clip",
                "kind": { "type": "audio", "src": "a.mp3", "captions": format!("{id}.vtt") },
                "frame": { "x": 0.0, "y": 0.0, "w": 40.0, "h": 40.0 },
            }],
        }))
        .expect("slide")
    };
    let mut course = h.editor.session.course.clone();
    course.templates = vec![with_clip("template")];
    course.feedback_layouts = Some(with_clip("feedback_layouts"));
    h.editor.session = Session::new(course);
    for name in ["template.vtt", "feedback_layouts.vtt"] {
        h.editor
            .media
            .push(name.to_owned(), Arc::from(VTT.as_bytes()));
    }
    let (hits, _) = find(&h.editor, cat());
    assert_eq!(hits.len(), 6);
    let changes = plan(&mut h.editor, cat(), "dog", None);
    h.editor.run_batch(&changes.steps).expect("replaced");
    let (hits, _) = find(&h.editor, cat());
    assert!(hits.is_empty(), "{hits:?}");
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

#[test]
fn captions_in_another_language_are_searched_and_replaced_in_their_own_file() {
    let mut h = harness();
    let vtt = "WEBVTT\n\n00:00.000 --> 00:01.000\nUn cat dorme\n";
    h.editor
        .media
        .push("it.vtt".to_owned(), Arc::from(vtt.as_bytes()));
    let slide = h.editor.selection.slide.clone();
    let params =
        crate::captions_editor::set_captions_params(&slide, "first", Some("it.vtt"), Some("it"));
    h.editor.run("object.set_captions", params).expect("set");
    let before = file(&h, "first");
    let (hits, _) = find(&h.editor, cat());
    let hit = hits
        .iter()
        .find(|hit| hit.field == "captions/0@it")
        .expect("listed with its language");
    let changes = plan(&mut h.editor, cat(), "dog", Some(hit));
    assert_eq!((changes.replaced, changes.steps.len()), (1, 1));
    h.editor.run_batch(&changes.steps).expect("replaced");
    assert_eq!(file(&h, "first"), before);
    let course = &h.editor.session.course;
    let (object, _) = course
        .slide(&slide)
        .expect("slide")
        .object("first")
        .expect("clip");
    let src = &object.kind.caption_tracks()[0].src;
    let bytes = h.editor.media.get(src).expect("file");
    assert_eq!(parse_webvtt(bytes).expect("cues")[0].text, "Un dog dorme");
}
