//! Pictures over the decode limits are scaled down on import; tiny ones are
//! placed at a size that can be seen.

use crate::{Editor, MIN_PLACED_PICTURE_SIDE, placed_picture_size};
use coursecraft_course::Course;

fn png(w: u32, h: u32) -> Vec<u8> {
    let pixels = vec![120u8; (w as usize) * (h as usize) * 4];
    coursecraft_media::encode_png_rgba(w, h, &pixels).unwrap_or_else(|e| panic!("png encodes: {e}"))
}

fn editor() -> Editor {
    let course: Course = serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "id": "resize",
        "title": "Resize",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "scene-1", "title": "Scene 1", "slides": [{ "id": "s1", "title": "Slide 1" }] }]
    }))
    .unwrap_or_else(|e| panic!("course parses: {e}"));
    Editor::new(course)
}

#[test]
fn an_oversized_picture_is_scaled_down_on_import() {
    let mut editor = editor();
    let src = editor
        .add_media_bytes("wide.png", &png(9000, 10))
        .unwrap_or_else(|| panic!("oversized picture imports"));
    let stored = editor
        .media_get(&src)
        .unwrap_or_else(|| panic!("stored"))
        .clone();
    let decoded = coursecraft_media::decode_image(&stored, &coursecraft_media::Limits::default())
        .unwrap_or_else(|e| panic!("stored picture decodes: {e}"));
    assert_eq!(decoded.width, 8192);
}

#[test]
fn replacing_with_an_oversized_picture_scales_it_down() {
    let mut editor = editor();
    let src = editor
        .add_media_bytes("photo.png", &png(10, 10))
        .unwrap_or_else(|| panic!("imports"));
    assert!(editor.replace_media_bytes(&src, &png(10, 9000)));
    let stored = editor
        .media_get(&src)
        .unwrap_or_else(|| panic!("stored"))
        .clone();
    assert!(
        coursecraft_media::decode_image(&stored, &coursecraft_media::Limits::default()).is_ok()
    );
}

#[test]
fn placed_size_shrinks_big_and_grows_tiny_pictures() {
    assert_eq!(
        placed_picture_size((2560.0, 1440.0), (1280.0, 720.0)),
        (1280.0, 720.0)
    );
    let (w, h) = placed_picture_size((4.0, 2.0), (1280.0, 720.0));
    assert_eq!(
        (w, h),
        (MIN_PLACED_PICTURE_SIDE, MIN_PLACED_PICTURE_SIDE / 2.0)
    );
    assert_eq!(
        placed_picture_size((200.0, 100.0), (1280.0, 720.0)),
        (200.0, 100.0)
    );
    assert_eq!(
        placed_picture_size((f32::NAN, 1.0), (1280.0, 720.0)),
        (320.0, 180.0)
    );
}
