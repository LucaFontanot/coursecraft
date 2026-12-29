//! M114: autosave holds text still being typed in a panel field.

use crate::properties::PropertiesTab;
use crate::test_harness::TestHarness;
use coursecraft_course::Course;

fn hello() -> Course {
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/hello-course/course.json"
    ))
    .expect("hello course");
    Course::from_json(&json).expect("valid course")
}

fn title_of(course: &Course) -> String {
    course.slide("s-intro").expect("slide").title.clone()
}

/// A harness with `typed` half-typed in the Slide tab's title field.
fn typing_title(typed: &str) -> TestHarness {
    let mut h = TestHarness::new(hello());
    h.editor.selection.slide = "s-intro".into();
    h.editor.selection.object = None;
    h.editor.ui.properties_tab = PropertiesTab::Slide;
    h.idle_frame();
    h.idle_frame();
    let field = h
        .editor
        .ui
        .properties
        .slide_title_rect
        .expect("title field")
        .center();
    h.click_at(field);
    h.idle_frame();
    h.press(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text(typed);
    h.idle_frame();
    assert_eq!(
        h.editor.ui.properties.slide_title, typed,
        "typed in the field"
    );
    assert_ne!(title_of(&h.editor.session.course), typed);
    h
}

#[test]
fn m114_the_snapshot_holds_panel_text_and_leaves_the_editor_alone() {
    let mut h = typing_title("Half typed title");
    let course = h.editor.session.course.clone();
    let revision = h.editor.session.revision;
    let undo = h.editor.session.undo_len();
    let selection = h.editor.selection.clone();
    let focus = h.ctx.memory(|m| m.focused());
    let errors = h.editor.ui.error_history.len();
    assert!(focus.is_some());

    let snapshot = h.editor.course_for_autosave();

    assert_eq!(title_of(&snapshot), "Half typed title");
    assert_eq!(h.editor.session.course, course);
    assert_eq!(h.editor.session.revision, revision);
    assert_eq!(h.editor.session.undo_len(), undo);
    assert_eq!(h.editor.selection, selection);
    assert_eq!(h.ctx.memory(|m| m.focused()), focus);
    assert_eq!(h.editor.ui.properties.slide_title, "Half typed title");
    assert_eq!(h.editor.ui.properties.last_synced_revision, revision);
    assert_eq!(h.editor.ui.error_history.len(), errors);
    assert!(h.editor.ui.last_error.is_none());
    // The field still takes typing.
    h.type_text("!");
    assert_eq!(h.editor.ui.properties.slide_title, "Half typed title!");
}

#[test]
fn m114_panel_typing_changes_the_stamp() {
    let mut h = typing_title("Half typed title");
    let first = h.editor.pending_draft_stamp();
    assert!(first.is_some(), "panel typing is a pending change");
    h.idle_frame();
    assert_eq!(h.editor.pending_draft_stamp(), first, "same typing");
    h.type_text("!");
    h.idle_frame();
    let second = h.editor.pending_draft_stamp();
    assert!(second.is_some());
    assert_ne!(second, first, "more typing is a new stamp");
}

/// Type over what the field at `pos` holds, without leaving it.
fn retype(h: &mut TestHarness, pos: egui::Pos2, typed: &str) {
    h.click_at(pos);
    h.idle_frame();
    h.press(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text(typed);
    h.idle_frame();
}

#[test]
fn m114_typed_notes_and_title_reach_the_snapshot_together() {
    let mut h = typing_title("Half typed title");
    h.editor.ui.properties.slide_notes = "Half typed notes".to_owned();
    let snapshot = h.editor.course_for_autosave();
    let slide = snapshot.slide("s-intro").expect("slide");
    assert_eq!(slide.title, "Half typed title");
    assert_eq!(slide.notes, "Half typed notes");
}

#[test]
fn m114_a_cancelled_draft_leaves_nothing_pending() {
    let mut h = typing_title("Half typed title");
    let original = title_of(&h.editor.session.course);
    assert!(h.editor.pending_draft_stamp().is_some());
    h.press(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text(&original);
    h.idle_frame();
    assert_eq!(h.editor.pending_draft_stamp(), None);
    assert_eq!(h.editor.course_for_autosave(), h.editor.session.course);
}

#[test]
fn m114_a_refused_draft_does_not_stop_the_others() {
    let mut h = typing_title("Half typed title");
    // No slide takes a title this long. It is collected before the notes.
    let long = "t".repeat(3_000_000);
    h.editor.ui.properties.slide_title = long.clone();
    h.editor.ui.properties.slide_notes = "Half typed notes".to_owned();
    let snapshot = h.editor.course_for_autosave();
    let slide = snapshot.slide("s-intro").expect("slide");
    assert_ne!(slide.title, long, "this draft must be refused");
    assert_eq!(slide.notes, "Half typed notes");
    assert!(h.editor.ui.last_error.is_none());
    assert!(h.editor.ui.error_history.is_empty());
}

#[test]
fn m114_typed_feedback_text_is_in_the_snapshot() {
    let mut session = coursecraft_engine::Session::blank("Form");
    session
        .execute(
            "question.insert",
            &serde_json::json!({ "slide": "slide1", "kind": "multiple_choice" }),
        )
        .expect("question.insert");
    let mut h = TestHarness::new_with_size(session.course.clone(), (1600.0, 1000.0));
    h.editor.ui.ribbon.visible = true;
    h.editor.selection.slide = "slide1".into();
    h.idle_frame();
    h.editor.ui.question_form_view = true;
    h.idle_frame();
    h.idle_frame();
    let field = h.editor.ui.question_form.feedback_text_rects[0].center();
    retype(&mut h, field, "Half typed feedback");
    assert!(h.editor.pending_draft_stamp().is_some());
    let live = h.editor.session.course.clone();
    let snapshot = h.editor.course_for_autosave();
    assert!(
        snapshot
            .to_json()
            .expect("json")
            .contains("Half typed feedback"),
        "the feedback layer holds the typing"
    );
    assert_eq!(h.editor.session.course, live);
}

#[test]
fn m114_every_draft_the_flush_stores_is_in_the_snapshot() {
    let mut h = typing_title("Half typed title");
    h.editor.ui.properties.slide_notes = "Half typed notes".to_owned();
    let snapshot = h.editor.course_for_autosave();
    h.editor.flush_pending_edits();
    assert_eq!(snapshot, h.editor.session.course);
}

/// A field that only has the keyboard is not a change: nothing to write.
#[test]
fn m114_selecting_and_focusing_without_typing_is_not_a_draft() {
    for name in ["hello-course", "showcase", "feature-tour", "rich-states"] {
        let json = std::fs::read_to_string(format!(
            "{}/../../examples/{name}/course.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("example course");
        let course = Course::from_json(&json).expect("valid course");
        let targets: Vec<(String, Option<String>)> = course
            .slides()
            .flat_map(|s| {
                std::iter::once((s.id.clone(), None))
                    .chain(s.objects.iter().map(|o| (s.id.clone(), Some(o.id.clone()))))
            })
            .collect();
        let mut h = TestHarness::new(course);
        for (slide, object) in targets {
            h.editor.selection.slide = slide.clone();
            h.editor.selection.object = object.clone();
            for form in [false, true] {
                h.editor.ui.question_form_view = form;
                for tab in [PropertiesTab::Slide, PropertiesTab::Object] {
                    h.editor.ui.properties_tab = tab;
                    h.idle_frame();
                    h.idle_frame();
                    h.editor.panel_field_focused = true;
                    assert_eq!(
                        h.editor.pending_draft_stamp(),
                        None,
                        "{name} {slide} {object:?} form={form}: {:?}",
                        h.editor.pending_panel_commands()
                    );
                }
            }
        }
    }
}

#[test]
fn m114_an_object_without_a_size_is_not_resized_by_being_selected() {
    let json = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../examples/showcase/course.json"
    ))
    .expect("showcase");
    let mut h = TestHarness::new(Course::from_json(&json).expect("valid course"));
    h.editor.selection.slide = "s-media".into();
    h.editor.selection.object = Some("obj-media-audio".into());
    h.editor.ui.properties_tab = PropertiesTab::Object;
    h.idle_frame();
    h.idle_frame();
    let before = h.editor.session.course.clone();
    h.editor.flush_pending_edits();
    assert_eq!(h.editor.session.course, before);
}

/// As above, for a translated canvas, a selected layer and the States tab.
#[test]
fn m114_translations_layers_and_states_are_not_drafts_until_typed_in() {
    let mut checked = [0_usize; 3];
    for name in [
        "languages-hindi",
        "languages-arabic",
        "languages-japanese",
        "showcase",
        "feature-tour",
        "rich-states",
    ] {
        let json = std::fs::read_to_string(format!(
            "{}/../../examples/{name}/course.json",
            env!("CARGO_MANIFEST_DIR")
        ))
        .expect("example course");
        let mut session =
            coursecraft_engine::Session::new(Course::from_json(&json).expect("valid course"));
        if session.course.languages.is_empty() {
            session
                .execute("language.add", &serde_json::json!({ "language": "fr" }))
                .expect("language.add");
        }
        let course = session.course;
        let tags: Vec<String> = course.languages.iter().map(|l| l.tag.clone()).collect();
        let mut h = TestHarness::new_with_size(course.clone(), (1600.0, 1200.0));
        h.editor.ui.dock.enabled = true;
        let look = |h: &mut TestHarness, what: &str| {
            h.idle_frame();
            h.idle_frame();
            h.editor.panel_field_focused = true;
            assert_eq!(
                h.editor.pending_draft_stamp(),
                None,
                "{name} {what}: {:?}",
                h.editor.pending_panel_commands()
            );
        };
        for slide in course.slides() {
            h.editor.selection.slide = slide.id.clone();
            h.editor.selection.object = None;
            for tag in &tags {
                h.editor.show_canvas_language(Some(tag));
                for object in &slide.objects {
                    h.editor.selection.object = Some(object.id.clone());
                    h.editor.ui.properties_tab = PropertiesTab::Object;
                    look(&mut h, &format!("{} {} {tag}", slide.id, object.id));
                    checked[0] += 1;
                }
            }
            h.editor.show_canvas_language(None);
            h.editor.selection.object = None;
            for layer in &slide.layers {
                h.editor.selection.layer = Some(layer.id.clone());
                crate::dock::set_open(&mut h.editor, crate::dock::Panel::Layers, true);
                crate::dock::reveal(&mut h.editor, crate::dock::Panel::Layers);
                look(&mut h, &format!("{} layer {}", slide.id, layer.id));
                checked[1] += 1;
            }
            h.editor.selection.layer = None;
            for object in slide.objects.iter().filter(|o| !o.states.is_empty()) {
                h.editor.selection.object = Some(object.id.clone());
                crate::dock::request_bottom_tab(&mut h.editor, crate::BottomTab::States);
                look(&mut h, &format!("{} states of {}", slide.id, object.id));
                checked[2] += 1;
            }
        }
    }
    assert!(checked.iter().all(|n| *n > 0), "{checked:?}");
}
