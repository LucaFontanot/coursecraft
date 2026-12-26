//! Components in the editor: the window, the Properties section, the view that edits an
//! original, and copying slides and objects between courses.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::clipboard;
use crate::panels::Section;
use crate::ribbon::spec::{Action, UiAction};
use crate::test_harness::TestHarness;
use crate::{Editor, PropertiesTab};
use coursecraft_course::ObjectKind;
use coursecraft_engine::Session;
use serde_json::json;

/// A course with `box` and `words` on slide1, and an empty slide `two`.
fn session() -> Session {
    let mut s = Session::blank("Components");
    for (id, kind) in [
        (
            "box",
            json!({ "type": "shape", "shape": "rectangle", "fill": "#112233" }),
        ),
        ("words", json!({ "type": "text", "text": "Hello" })),
    ] {
        s.execute(
            "object.add",
            &json!({
                "slide": "slide1", "id": id, "kind": kind,
                "frame": { "x": 100, "y": 100, "w": 200, "h": 80 },
            }),
        )
        .expect("object");
    }
    s.execute("slide.add", &json!({ "id": "two", "title": "Two" }))
        .expect("slide");
    s
}

fn harness() -> TestHarness {
    let mut h = TestHarness::new_with_size(session().course, (1600.0, 1000.0));
    h.editor.ui.ribbon.visible = true;
    h.editor.selection.slide = "slide1".into();
    h.idle_frame();
    h
}

/// Save both objects as the component "Card".
fn with_component(h: &mut TestHarness) -> String {
    h.editor.selection.set_many(["box", "words"]);
    let id = h.editor.create_component("Card").expect("component");
    h.idle_frame();
    id
}

fn text(editor: &Editor, slide: &str, object: usize) -> String {
    match &editor.session.course.slide(slide).unwrap().objects[object].kind {
        ObjectKind::Text { text, .. } => text.clone(),
        other => panic!("not a text: {other:?}"),
    }
}

fn say(h: &mut TestHarness, slide: &str, words: &str) {
    h.editor
        .run(
            "text.set",
            json!({ "slide": slide, "object": "words", "text": words }),
        )
        .expect("text");
    h.idle_frame();
}

#[test]
fn the_ribbon_opens_the_window_and_lists_the_components() {
    let mut h = harness();
    with_component(&mut h);
    let mut requests = Vec::new();
    crate::ribbon::dispatch_action(
        &mut h.editor,
        Action::Ui(UiAction::Components),
        &h.ctx,
        &mut requests,
    );
    h.idle_frame();
    h.idle_frame();
    assert!(h.editor.ui.components.open);
    assert!(h.editor.modal_dialog_open());
    for label in [
        "Save component",
        "Card",
        "1 copy",
        "Insert copy",
        "Edit original",
    ] {
        assert!(h.find_text(label).is_some(), "{label} is drawn");
    }
    h.editor.selection.slide = "two".into();
    h.editor.selection.clear_objects();
    h.idle_frame();
    let insert = h.find_text("Insert copy").expect("Insert copy");
    h.click_at(insert);
    h.idle_frame();
    assert!(!h.editor.ui.components.open);
    let two = h.editor.session.course.slide("two").unwrap();
    assert_eq!(two.objects.len(), 2);
    assert_eq!(h.editor.selection.ids().len(), 2);
}

#[test]
fn the_original_is_edited_in_a_view_of_its_own() {
    let mut h = harness();
    let id = with_component(&mut h);
    h.editor.enter_component_view(&id);
    h.idle_frame();
    assert!(h.editor.is_component_view());
    assert_eq!(h.editor.ui.ribbon.tab, "home");
    assert!(h.find_text("Close component").is_some());
    say(&mut h, &id, "Everywhere");
    assert!(h.editor.is_component_view());
    assert_eq!(text(&h.editor, "slide1", 1), "Everywhere");
    let close = h.find_text("Close component").unwrap();
    h.click_at(close);
    h.idle_frame();
    assert!(!h.editor.ui.master_view);
    assert_eq!(h.editor.selection.slide, "slide1");
}

#[test]
fn undoing_the_component_leaves_its_view() {
    let mut h = harness();
    let id = with_component(&mut h);
    h.editor.enter_component_view(&id);
    h.idle_frame();
    h.editor.run("edit.undo", json!({}));
    h.idle_frame();
    assert!(!h.editor.ui.master_view);
    assert!(h.editor.session.course.components.is_empty());
    assert!(
        h.editor
            .session
            .course
            .play_slide(&h.editor.selection.slide)
            .is_some()
    );
}

#[test]
fn properties_names_the_difference_and_undoes_it_in_one_step() {
    let mut h = harness();
    with_component(&mut h);
    say(&mut h, "slide1", "Mine");
    h.editor.selection.set_many(["words"]);
    h.editor.ui.properties_tab = PropertiesTab::Object;
    h.idle_frame();
    h.collapse_sections_except(&[Section::ObjectComponent]);
    h.idle_frame();
    assert!(crate::properties::section_applies(
        &h.editor,
        Section::ObjectComponent
    ));
    assert!(h.find_text("Own text").is_some());
    let same = h
        .find_text("Same as the component")
        .expect("Same as the component");
    h.click_at(same);
    h.idle_frame();
    assert_eq!(text(&h.editor, "slide1", 1), "Hello");
    h.editor.run("edit.undo", json!({}));
    assert_eq!(text(&h.editor, "slide1", 1), "Mine");
}

#[test]
fn an_ordinary_object_has_no_component_section() {
    let mut h = harness();
    h.editor.selection.set_many(["words"]);
    h.idle_frame();
    assert!(!crate::properties::section_applies(
        &h.editor,
        Section::ObjectComponent
    ));
}

#[test]
fn deleting_asks_what_happens_to_the_copies() {
    let mut h = harness();
    let id = with_component(&mut h);
    h.editor.ui.components.open = true;
    h.editor.ui.components.delete = Some(id);
    h.idle_frame();
    h.idle_frame();
    let delete = h
        .find_text("Delete the copies too")
        .expect("Delete the copies too");
    h.click_at(delete);
    h.idle_frame();
    assert!(h.editor.session.course.components.is_empty());
    assert!(
        h.editor
            .session
            .course
            .slide("slide1")
            .unwrap()
            .objects
            .is_empty()
    );
    assert!(h.editor.ui.components.delete.is_none());
}

/// The clipboard text of what `source` has selected.
fn copied(source: &mut Editor, slides: bool) -> String {
    let payload = if slides {
        clipboard::copy_slide(source).expect("slide copies")
    } else {
        clipboard::copy_objects(source).expect("objects copy").0
    };
    clipboard::write(source, payload, String::new());
    source.ui.clipboard_text.clone().expect("clipboard text")
}

#[test]
fn a_slide_copied_to_another_course_brings_its_component_and_follows_it() {
    let mut source = Editor::new(session().course);
    source.selection.slide = "slide1".into();
    source.selection.set_many(["box", "words"]);
    source.create_component("Card").expect("component");
    let slide_text = copied(&mut source, true);
    source.selection.set_many(["box", "words"]);
    let object_text = copied(&mut source, false);

    let mut dest = Editor::new(Session::blank("Other").course);
    dest.selection.slide = "slide1".into();
    // Before the component is there the objects are ordinary ones.
    clipboard::paste_text(&mut dest, &object_text);
    assert!(
        dest.session
            .course
            .slide("slide1")
            .unwrap()
            .component_copies
            .is_empty()
    );
    clipboard::paste_text(&mut dest, &slide_text);
    let pasted = dest.selection.slide.clone();
    assert_eq!(dest.session.course.components.len(), 1);
    clipboard::paste_text(&mut dest, &object_text);
    assert_eq!(
        dest.session
            .course
            .slide(&pasted)
            .unwrap()
            .component_copies
            .len(),
        2
    );
    let component = dest.session.course.components[0].id.clone();
    dest.run(
        "text.set",
        json!({ "slide": component, "object": "words", "text": "There" }),
    )
    .expect("text");
    assert_eq!(text(&dest, &pasted, 1), "There");
    assert_eq!(text(&dest, "slide1", 1), "Hello");
}

#[test]
fn own_triggers_are_named_and_the_whole_reset_is_offered() {
    let mut h = harness();
    h.editor
        .run(
            "trigger.add",
            json!({ "slide": "slide1", "trigger": {
                "when": { "event": "click", "object": "box" },
                "action": { "action": "change_state", "object": "words", "state": "hidden" },
            }}),
        )
        .expect("trigger");
    with_component(&mut h);
    h.editor.selection.set_many(["box", "words"]);
    h.editor.ui.properties_tab = PropertiesTab::Object;
    h.idle_frame();
    h.collapse_sections_except(&[Section::ObjectComponent]);
    h.idle_frame();
    assert!(h.find_text("The same as the component.").is_some());
    assert!(h.find_text("Own triggers").is_none());
    h.editor
        .run("trigger.delete", json!({ "slide": "slide1", "index": 0 }))
        .expect("deleted");
    h.idle_frame();
    assert!(h.find_text("Own triggers").is_some());
    assert!(h.find_text("The same as the component.").is_none());
    let reset = h
        .find_text("Reset the whole copy")
        .expect("Reset the whole copy");
    h.click_at(reset);
    h.idle_frame();
    let slide = h.editor.session.course.slide("slide1").unwrap();
    assert_eq!(slide.triggers.len(), 1);
    assert!(h.find_text("Own triggers").is_none());
}
