//! Tests for media: the Media Library window, the audio windows, notes and narration, and the
//! rows of the Player window.

use crate::media_library::MediaKindFilter;
use crate::media_thumbs::{MediaThumbs, THUMB_PX, Thumb};
use crate::test_harness::TestHarness;
use coursecraft_course::Course;
use egui::{Event, Key, Modifiers};
use serde_json::json;
use std::sync::Arc;

fn png(width: u32, height: u32) -> Arc<[u8]> {
    let pixels = vec![120u8; (width * height * 4) as usize];
    coursecraft_media::encode_png_rgba(width, height, &pixels)
        .expect("png")
        .into()
}

fn course() -> Course {
    serde_json::from_value(json!({
        "schema_version": 1, "id": "test", "title": "Test",
        "slide_size": {"w": 1280, "h": 720},
        "scenes": [{"id": "scene", "title": "Scene", "slides": [{
            "id": "slide", "title": "Slide", "duration_ms": 5000, "objects": [{
                "id": "photo", "name": "Photo",
                "kind": {"type": "image", "src": "photo_000.png", "alt": ""},
                "frame": {"x": 0, "y": 0, "w": 200, "h": 100}
            }]
        }]}]
    }))
    .expect("course")
}

/// The Media Library, open on `count` pictures and one sound.
fn library(count: usize) -> TestHarness {
    let mut h = TestHarness::new_with_size(course(), (1280.0, 900.0));
    let picture = png(4, 4);
    let mut media: Vec<(String, Arc<[u8]>)> = (0..count)
        .map(|n| (format!("photo_{n:03}.png"), Arc::clone(&picture)))
        .collect();
    media.push(("sound.wav".to_owned(), Arc::from([0u8; 4])));
    h.editor.media.set_all(media);
    h.editor.ui.show_media_library = true;
    h.idle_frame();
    h.idle_frame();
    h
}

fn tiles(h: &TestHarness) -> usize {
    h.last_widgets
        .iter()
        .filter(|node| {
            node.label
                .as_deref()
                .is_some_and(|label| label.starts_with("Select media "))
        })
        .count()
}

#[test]
fn a_large_library_draws_and_decodes_only_what_is_on_screen() {
    let h = library(600);
    let shown = tiles(&h);
    assert!(shown > 4 && shown < 80, "{shown} tiles of 601");
    let kept = h.editor.media_library.thumbs.kept();
    assert!(kept <= shown, "{kept} pictures for {shown} tiles");
}

#[test]
fn choosing_a_file_leaves_the_list_as_tall() {
    let mut h = library(40);
    let before = crate::scroll_audit::last_recorded_scrolls(&h.ctx);
    h.editor.ui.media_library.selected = Some("photo_000.png".to_owned());
    h.idle_frame();
    let after = crate::scroll_audit::last_recorded_scrolls(&h.ctx);
    assert_eq!(
        before.first().map(|scroll| scroll.rect),
        after.first().map(|scroll| scroll.rect)
    );
    assert!(h.find_text("Places using this file").is_some());
}

#[test]
fn the_library_is_used_from_the_keyboard() {
    let mut h = library(40);
    let selected = |h: &TestHarness| h.editor.ui.media_library.selected.clone();
    h.press(Key::ArrowDown, Modifiers::NONE);
    assert_eq!(selected(&h).as_deref(), Some("photo_000.png"));
    h.press(Key::ArrowRight, Modifiers::NONE);
    assert_eq!(selected(&h).as_deref(), Some("photo_001.png"));
    h.press(Key::End, Modifiers::NONE);
    assert_eq!(selected(&h).as_deref(), Some("sound.wav"));
    h.press(Key::Home, Modifiers::NONE);
    h.press(Key::ArrowRight, Modifiers::NONE);
    h.press(Key::Delete, Modifiers::NONE);
    h.idle_frame();
    assert!(h.editor.ui.media_library.confirm.is_some());
    h.press(Key::Escape, Modifiers::NONE);
    h.idle_frame();

    let objects = |h: &TestHarness| h.editor.session.course.scenes[0].slides[0].objects.len();
    let before = objects(&h);
    h.press(Key::Enter, Modifiers::NONE);
    h.idle_frame();
    assert_eq!(objects(&h), before + 1);

    h.frame(vec![Event::Text("sou".to_owned())]);
    h.idle_frame();
    assert_eq!(h.editor.ui.media_library.filter, "sou");
}

#[test]
fn other_holds_every_kind_without_a_filter_of_its_own() {
    let mut h = library(3);
    h.editor
        .media
        .push("captions.vtt".to_owned(), Arc::from([0u8; 4]));
    h.editor.ui.media_library.kind = MediaKindFilter::Other;
    h.idle_frame();
    h.idle_frame();
    assert_eq!(tiles(&h), 1);
    assert!(h.find_text("captions.vtt").is_some());
}

#[test]
fn pictures_are_decoded_by_workers_that_wake_the_window_and_end() {
    let ctx = egui::Context::default();
    let mut thumbs = MediaThumbs::default();
    thumbs.set_blocking(false);
    let large = png(600, 300);
    let broken: Arc<[u8]> = Arc::from([1u8, 2, 3]);
    thumbs.begin(&ctx);
    assert_eq!(thumbs.get("a.png", &large, THUMB_PX), Thumb::Waiting);
    assert_eq!(thumbs.get("b.png", &broken, THUMB_PX), Thumb::Waiting);
    thumbs.finish(&ctx);
    thumbs.wait();
    thumbs.begin(&ctx);
    assert!(matches!(
        thumbs.get("a.png", &large, THUMB_PX),
        Thumb::Ready(_, [600, 300])
    ));
    assert_eq!(thumbs.get("b.png", &broken, THUMB_PX), Thumb::Broken);
    // Another file under the same name is decoded again.
    let replaced = png(20, 20);
    assert_eq!(thumbs.get("a.png", &replaced, THUMB_PX), Thumb::Waiting);
}
