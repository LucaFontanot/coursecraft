//! Triggers that open a file, copied to another course: they open the same file there, and
//! never the one that happens to have the same id.

use std::sync::Arc;

use coursecraft_course::{Action, Course, TimelineTarget};

use crate::Editor;
use crate::clipboard;

/// A course with a button that opens `file`, the course's `resource1`.
fn editor(id: &str, file: &str, bytes: &[u8]) -> Editor {
    let course: Course = serde_json::from_value(serde_json::json!({
        "schema_version": 1,
        "id": id,
        "title": id,
        "slide_size": { "w": 1280, "h": 720 },
        "resources": [
            { "id": "resource1", "title": "File", "target": { "kind": "file", "src": file } }
        ],
        "scenes": [{
            "id": "scene-1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "objects": [{
                    "id": "go",
                    "kind": { "type": "button", "label": "Go" },
                    "frame": { "x": 10.0, "y": 10.0, "w": 100.0, "h": 40.0 }
                }],
                "triggers": [{
                    "when": { "event": "click", "object": "go" },
                    "action": { "action": "open_file", "resource": "resource1" }
                }]
            }]
        }]
    }))
    .unwrap_or_else(|e| panic!("course parses: {e}"));
    let mut editor = Editor::new(course);
    editor.set_media(vec![(file.to_owned(), Arc::from(bytes))]);
    editor.selection.slide = "s1".to_owned();
    editor
}

/// The content of the file each trigger of the course opens, in order.
fn opened(editor: &Editor) -> Vec<Vec<u8>> {
    let course = &editor.session.course;
    course
        .slides()
        .flat_map(|slide| &slide.triggers)
        .filter_map(|trigger| match &trigger.action {
            Action::OpenFile { resource, .. } => {
                let (_, src) = course.file_resource(resource)?;
                editor.media_get(src).map(|bytes| bytes.as_ref().to_vec())
            }
            _ => None,
        })
        .collect()
}

fn copied(source: &mut Editor, what: &str) -> String {
    let payload = match what {
        "object" => {
            source.selection.set_many(vec!["go".to_owned()]);
            clipboard::copy_objects(source).map(|(payload, _)| payload)
        }
        "slide" => clipboard::copy_slide(source),
        _ => {
            let triggers = source
                .session
                .course
                .slides()
                .next()
                .map(|s| s.triggers.clone());
            triggers.map(|triggers| crate::clipboard_files::of_triggers(source, triggers))
        }
    };
    let payload = payload.unwrap_or_else(|| panic!("{what} copies"));
    clipboard::write(source, payload, String::new());
    source
        .ui
        .clipboard_text
        .clone()
        .unwrap_or_else(|| panic!("clipboard text written"))
}

#[test]
fn a_pasted_trigger_opens_its_own_file_in_another_course() {
    for what in ["object", "slide", "trigger"] {
        let text = copied(&mut editor("a", "guide.pdf", b"guide"), what);
        let mut dest = editor("b", "other.pdf", b"other");
        clipboard::paste_text(&mut dest, &text);
        let mut files = opened(&dest);
        files.sort();
        assert_eq!(files, [b"guide".to_vec(), b"other".to_vec()], "{what}");
        assert_eq!(dest.session.course.resources.len(), 2, "{what}");

        dest.run("edit.undo", serde_json::json!({}));
        assert_eq!(opened(&dest), [b"other".to_vec()], "{what}: one undo step");
        assert_eq!(dest.session.course.resources.len(), 1, "{what}");
    }
}

#[test]
fn a_file_of_the_same_name_with_other_content_is_another_file() {
    for what in ["object", "slide", "trigger"] {
        let text = copied(&mut editor("a", "guide.pdf", b"new"), what);
        let mut dest = editor("b", "guide.pdf", b"old");
        clipboard::paste_text(&mut dest, &text);
        let mut files = opened(&dest);
        files.sort();
        assert_eq!(files, [b"new".to_vec(), b"old".to_vec()], "{what}");
    }
}

#[test]
fn a_file_that_is_here_already_is_not_added_again() {
    for what in ["object", "slide", "trigger"] {
        let text = copied(&mut editor("a", "guide.pdf", b"guide"), what);
        let mut dest = editor("b", "guide.pdf", b"guide");
        clipboard::paste_text(&mut dest, &text);
        assert_eq!(opened(&dest).len(), 2, "{what}");
        assert_eq!(dest.session.course.resources.len(), 1, "{what}");
    }
}

#[test]
fn choosing_another_timeline_lets_go_of_the_cue() {
    let editor = editor("a", "guide.pdf", b"guide");
    let course = &editor.session.course;
    let slide = course
        .slides()
        .next()
        .unwrap_or_else(|| panic!("the course has a slide"));
    let mut form = crate::triggers::TriggerFormState::new_for_owner(slide, None, course);
    form.seek_cue = Some("cue1".to_owned());
    // The slide's own timeline, written out, is the same timeline.
    form.timeline_target = Some(TimelineTarget::Slide);
    crate::trigger_actions::keep_cue_on_its_timeline(&mut form, None);
    assert_eq!(form.seek_cue.as_deref(), Some("cue1"));
    form.timeline_target = Some(TimelineTarget::Layer("help".to_owned()));
    crate::trigger_actions::keep_cue_on_its_timeline(&mut form, Some(&TimelineTarget::Slide));
    assert_eq!(form.seek_cue, None);
}
