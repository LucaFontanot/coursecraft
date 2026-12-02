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

#[test]
fn unreferenced_clipboard_media_is_ignored() {
    use base64::Engine as _;
    let payload = serde_json::json!({
        "coursecraft_clipboard": 1,
        "kind": "objects",
        "objects": [{
            "id": "txt-1",
            "name": "Text",
            "kind": { "type": "text", "text": "hello", "style": {} },
            "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
        }],
        "media": [{
            "src": "web/existing-widget/evil.js",
            "len": 4,
            "hash": crate::clipboard_media::content_hash(b"evil"),
            "data": base64::engine::general_purpose::STANDARD.encode(b"evil")
        }]
    })
    .to_string();
    let mut dest = editor_with("b", &[("web/existing-widget/index.html", b"<h1>hi</h1>")]);
    clipboard::paste_text(&mut dest, &payload);
    assert!(!dest.media_contains("web/existing-widget/evil.js"));
    assert_eq!(dest.media().len(), 1);
}

#[test]
fn case_only_collision_gets_a_fresh_name() {
    let mut source = editor_with("a", &[("Logo.png", b"new-logo")]);
    let text = copy_picture_text(&mut source);
    let mut dest = editor_with("b", &[("logo.png", b"existing-logo")]);
    clipboard::paste_text(&mut dest, &text);
    assert_eq!(
        dest.media_get("logo.png").map(|b| b.as_ref().to_vec()),
        Some(b"existing-logo".to_vec())
    );
    let pasted = image_srcs(&dest).last().cloned().unwrap_or_default();
    assert!(!pasted.eq_ignore_ascii_case("logo.png"));
    assert_eq!(
        dest.media_get(&pasted).map(|b| b.as_ref().to_vec()),
        Some(b"new-logo".to_vec())
    );
}

#[test]
fn nested_and_unsafe_paths_are_sanitized_to_single_segment() {
    use base64::Engine as _;
    let payload = serde_json::json!({
        "coursecraft_clipboard": 1,
        "kind": "objects",
        "objects": [{
            "id": "img-1",
            "name": "Picture",
            "kind": { "type": "image", "src": "a/b/evil*.png", "alt": "" },
            "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 80.0 }
        }],
        "media": [{
            "src": "a/b/evil*.png",
            "len": 3,
            "hash": crate::clipboard_media::content_hash(b"png"),
            "data": base64::engine::general_purpose::STANDARD.encode(b"png")
        }]
    })
    .to_string();
    let mut dest = editor_with("b", &[]);
    clipboard::paste_text(&mut dest, &payload);
    assert!(!dest.media_contains("a/b/evil*.png"));
    let pasted = image_srcs(&dest).last().cloned().unwrap_or_default();
    assert!(!pasted.contains('/') && !pasted.contains('*'));
    assert_eq!(
        dest.media_get(&pasted).map(|b| b.as_ref().to_vec()),
        Some(b"png".to_vec())
    );
}

#[test]
fn colliding_web_folder_is_remapped_without_mixing() {
    use base64::Engine as _;
    let payload = serde_json::json!({
        "coursecraft_clipboard": 1,
        "kind": "objects",
        "objects": [{
            "id": "web-1",
            "name": "Widget",
            "kind": {
                "type": "web",
                "source": { "type": "folder", "path": "web/widget", "entry": "index.html" }
            },
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 120.0 }
        }],
        "media": [
            {
                "src": "web/widget/index.html",
                "len": 5,
                "hash": crate::clipboard_media::content_hash(b"new-1"),
                "data": base64::engine::general_purpose::STANDARD.encode(b"new-1")
            },
            {
                "src": "web/widget/extra.js",
                "len": 5,
                "hash": crate::clipboard_media::content_hash(b"new-2"),
                "data": base64::engine::general_purpose::STANDARD.encode(b"new-2")
            }
        ]
    })
    .to_string();
    let mut dest = editor_with("b", &[("web/widget/index.html", b"old-1")]);
    clipboard::paste_text(&mut dest, &payload);
    assert_eq!(
        dest.media_get("web/widget/index.html")
            .map(|b| b.as_ref().to_vec()),
        Some(b"old-1".to_vec())
    );
    assert!(!dest.media_contains("web/widget/extra.js"));
    assert_eq!(
        dest.media_get("web/widget-2/index.html")
            .map(|b| b.as_ref().to_vec()),
        Some(b"new-1".to_vec())
    );
    assert_eq!(
        dest.media_get("web/widget-2/extra.js")
            .map(|b| b.as_ref().to_vec()),
        Some(b"new-2".to_vec())
    );
    let pasted_folder = dest
        .session
        .course
        .slides()
        .flat_map(|s| s.objects.iter())
        .find_map(|o| match &o.kind {
            ObjectKind::Web {
                source: coursecraft_course::WebSource::Folder { path, .. },
                ..
            } => Some(path.clone()),
            _ => None,
        });
    assert_eq!(pasted_folder.as_deref(), Some("web/widget-2"));
}

#[test]
fn non_web_image_does_not_reuse_web_folder_file() {
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    let text = copy_picture_text(&mut source);
    let mut dest = editor_with("b", &[("web/widget/logo.png", b"logo-bytes")]);
    clipboard::paste_text(&mut dest, &text);
    assert_eq!(
        image_srcs(&dest).last().map(String::as_str),
        Some("logo.png")
    );
    assert!(dest.media_contains("logo.png"));
}

#[test]
fn pasting_media_leaves_revision_pending_for_check_revision() {
    let mut source = editor_with("a", &[("logo.png", b"logo-bytes")]);
    let text = copy_picture_text(&mut source);
    let mut dest = editor_with("b", &[]);
    dest.check_revision();
    assert_eq!(dest.ui.last_seen_revision, dest.session.revision);
    clipboard::paste_text(&mut dest, &text);
    assert_ne!(
        dest.ui.last_seen_revision, dest.session.revision,
        "paste must not suppress check_revision()"
    );
}

#[test]
fn missing_media_sets_localized_whole_status() {
    let payload = serde_json::json!({
        "coursecraft_clipboard": 1,
        "kind": "objects",
        "objects": [{
            "id": "img-1",
            "name": "Picture",
            "kind": { "type": "image", "src": "logo.png", "alt": "" },
            "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 80.0 }
        }],
        "media": [{
            "src": "logo.png",
            "len": 4,
            "hash": crate::clipboard_media::content_hash(b"gone")
        }]
    })
    .to_string();
    let mut dest = editor_with("b", &[]);
    clipboard::paste_text(&mut dest, &payload);
    assert_eq!(
        dest.ui
            .status_message
            .as_ref()
            .map(|(text, _)| text.as_str()),
        Some("Pasted, but 1 media file could not be copied from the other project")
    );
}

#[test]
fn nested_web_folder_under_existing_is_remapped_to_top_level() {
    use base64::Engine as _;
    let payload = serde_json::json!({
        "coursecraft_clipboard": 1,
        "kind": "objects",
        "objects": [{
            "id": "web-1",
            "name": "NestedWidget",
            "kind": {
                "type": "web",
                "source": { "type": "folder", "path": "web/widget/sub", "entry": "index.html" }
            },
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 120.0 }
        }],
        "media": [{
            "src": "web/widget/sub/index.html",
            "len": 5,
            "hash": crate::clipboard_media::content_hash(b"sub-1"),
            "data": base64::engine::general_purpose::STANDARD.encode(b"sub-1")
        }]
    })
    .to_string();
    let mut dest = editor_with("b", &[("web/widget/index.html", b"old-1")]);
    clipboard::paste_text(&mut dest, &payload);

    assert!(!dest.media_contains("web/widget/sub/index.html"));
    assert_eq!(
        dest.media_get("web/widget-2/index.html")
            .map(|b| b.as_ref().to_vec()),
        Some(b"sub-1".to_vec())
    );
    let pasted_folder = dest
        .session
        .course
        .slides()
        .flat_map(|s| s.objects.iter())
        .find_map(|o| match &o.kind {
            ObjectKind::Web {
                source: coursecraft_course::WebSource::Folder { path, .. },
                ..
            } => Some(path.clone()),
            _ => None,
        });
    assert_eq!(pasted_folder.as_deref(), Some("web/widget-2"));
}

#[test]
fn intra_folder_case_and_prefix_collisions_are_skipped_and_counted_missing() {
    use base64::Engine as _;
    let payload = serde_json::json!({
        "coursecraft_clipboard": 1,
        "kind": "objects",
        "objects": [{
            "id": "web-1",
            "name": "Widget",
            "kind": {
                "type": "web",
                "source": { "type": "folder", "path": "web/w", "entry": "App.js" }
            },
            "frame": { "x": 10.0, "y": 10.0, "w": 200.0, "h": 120.0 }
        }],
        "media": [
            {
                "src": "web/w/App.js",
                "len": 5,
                "hash": crate::clipboard_media::content_hash(b"upper"),
                "data": base64::engine::general_purpose::STANDARD.encode(b"upper")
            },
            {
                "src": "web/w/app.js",
                "len": 5,
                "hash": crate::clipboard_media::content_hash(b"lower"),
                "data": base64::engine::general_purpose::STANDARD.encode(b"lower")
            },
            {
                "src": "web/w/a",
                "len": 4,
                "hash": crate::clipboard_media::content_hash(b"file"),
                "data": base64::engine::general_purpose::STANDARD.encode(b"file")
            },
            {
                "src": "web/w/a/b",
                "len": 6,
                "hash": crate::clipboard_media::content_hash(b"nested"),
                "data": base64::engine::general_purpose::STANDARD.encode(b"nested")
            }
        ]
    })
    .to_string();
    let mut dest = editor_with("b", &[]);
    clipboard::paste_text(&mut dest, &payload);

    assert!(dest.media_contains("web/w/App.js"));
    assert!(!dest.media_contains("web/w/app.js"));
    assert!(dest.media_contains("web/w/a"));
    assert!(!dest.media_contains("web/w/a/b"));
    assert_eq!(
        dest.ui
            .status_message
            .as_ref()
            .map(|(text, _)| text.as_str()),
        Some("Pasted, but 2 media files could not be copied from the other project")
    );
}
