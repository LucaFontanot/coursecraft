//! Copy objects and slides from one project, paste them into another: their
//! media files come along.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::Editor;
use crate::clipboard::{self, Clipboard};
use crate::clipboard_media::ClipboardMediaStash;
use coursecraft_course::{Course, ObjectKind};

fn course(id: &str, image_src: &str) -> Course {
    serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "id": id,
        "title": id,
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{
            "id": "scene-1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "objects": [{
                    "id": "img-1",
                    "name": "Picture",
                    "kind": { "type": "image", "src": image_src, "alt": "" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 80.0 }
                }]
            }]
        }]
    }))
    .unwrap_or_else(|e| panic!("course parses: {e}"))
}

fn editor_with(id: &str, media: &[(&str, &[u8])]) -> Editor {
    let mut editor = Editor::new(course(id, media.first().map_or("none.png", |m| m.0)));
    editor.set_media(
        media
            .iter()
            .map(|(name, bytes)| ((*name).to_owned(), Arc::from(*bytes)))
            .collect(),
    );
    editor.selection.slide = "s1".to_owned();
    editor
}

fn image_srcs(editor: &Editor) -> Vec<String> {
    editor
        .session
        .course
        .slides()
        .flat_map(|slide| slide.objects.iter())
        .filter_map(|object| match &object.kind {
            ObjectKind::Image { src, .. } => Some(src.clone()),
            _ => None,
        })
        .collect()
}

/// A stash in memory standing in for the desktop folder.
#[derive(Default)]
struct MemoryStash(Mutex<HashMap<String, Vec<u8>>>);

impl ClipboardMediaStash for MemoryStash {
    fn put(&self, key: &str, bytes: &[u8]) -> bool {
        self.0
            .lock()
            .map(|mut map| map.insert(key.to_owned(), bytes.to_vec()))
            .is_ok()
    }
    fn get(&self, key: &str, max_len: usize) -> Option<Vec<u8>> {
        let map = self.0.lock().ok()?;
        map.get(key).filter(|b| b.len() <= max_len).cloned()
    }
}

fn copy_picture_text(source: &mut Editor) -> String {
    source.selection.set_many(vec!["img-1".to_owned()]);
    let (clipboard, _) =
        clipboard::copy_objects(source).unwrap_or_else(|| panic!("picture copies"));
    clipboard::write(source, clipboard, String::new());
    source
        .ui
        .clipboard_text
        .clone()
        .unwrap_or_else(|| panic!("clipboard text written"))
}

#[test]
fn pasted_picture_brings_its_file_inline() {
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    let text = copy_picture_text(&mut source);
    let mut dest = editor_with("b", &[]);
    clipboard::paste_text(&mut dest, &text);
    assert_eq!(
        dest.media_get("logo.png").map(|b| b.as_ref().to_vec()),
        Some(b"logo-bytes".to_vec())
    );
    assert_eq!(
        image_srcs(&dest).last().map(String::as_str),
        Some("logo.png")
    );
}

#[test]
fn pasted_picture_comes_through_the_stash() {
    let stash: Arc<MemoryStash> = Arc::new(MemoryStash::default());
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    source.set_clipboard_stash(Some(stash.clone()));
    let text = copy_picture_text(&mut source);
    assert!(
        !text.contains("\"data\""),
        "stashed bytes stay out of the text"
    );
    let mut dest = editor_with("b", &[]);
    dest.set_clipboard_stash(Some(stash));
    clipboard::paste_text(&mut dest, &text);
    assert!(dest.media_contains("logo.png"));
}

#[test]
fn a_name_taken_by_other_bytes_gets_a_fresh_name() {
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    let text = copy_picture_text(&mut source);
    let mut dest = editor_with("b", &[("logo.png", b"different")]);
    clipboard::paste_text(&mut dest, &text);
    assert_eq!(
        dest.media_get("logo.png").map(|b| b.as_ref().to_vec()),
        Some(b"different".to_vec()),
        "the destination's own file is untouched"
    );
    let pasted = image_srcs(&dest).last().cloned().unwrap_or_default();
    assert_ne!(pasted, "logo.png");
    assert_eq!(
        dest.media_get(&pasted).map(|b| b.as_ref().to_vec()),
        Some(b"logo-bytes".to_vec())
    );
}

#[test]
fn same_bytes_already_here_are_reused() {
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    let text = copy_picture_text(&mut source);
    let mut dest = editor_with("b", &[("brand.png", b"logo-bytes")]);
    clipboard::paste_text(&mut dest, &text);
    assert_eq!(dest.media().len(), 1);
    assert_eq!(
        image_srcs(&dest).last().map(String::as_str),
        Some("brand.png")
    );
}

#[test]
fn pasted_slide_brings_its_files() {
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    let clipboard: Clipboard =
        clipboard::copy_slide(&source).unwrap_or_else(|| panic!("slide copies"));
    clipboard::write(&mut source, clipboard, String::new());
    let text = source.ui.clipboard_text.clone().unwrap_or_default();
    let mut dest = editor_with("b", &[]);
    clipboard::paste_text(&mut dest, &text);
    assert!(dest.media_contains("logo.png"));
    assert_eq!(dest.session.course.slides().count(), 2);
}
