//! The Languages window and the canvas in another language of the course.

use crate::languages::LanguagesList;
use crate::test_harness::TestHarness;
use coursecraft_course::Course;
use serde_json::json;

const HELLO_COURSE: &str = include_str!("../../../examples/hello-course/course.json");

/// The hello course with one more text object, in English and Italian, and the
/// object's id.
fn harness() -> (TestHarness, String) {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    let slide = h.editor.selection.slide.clone();
    let added = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "text", "text": "Good morning" },
                "frame": { "x": 300, "y": 300, "w": 400, "h": 80 }
            }),
        )
        .expect("adds a text");
    let words = added["id"].as_str().expect("id").to_owned();
    h.editor
        .run("language.add", json!({ "language": "it" }))
        .expect("adds");
    h.idle_frame();
    (h, words)
}

fn text_id(h: &TestHarness, words: &str) -> String {
    format!("slide/{}/object/{words}/text", h.editor.selection.slide)
}

fn stored(h: &TestHarness, words: &str) -> Option<String> {
    h.editor.session.course.languages[0]
        .texts
        .get(&text_id(h, words))
        .map(|text| text.text.clone())
}

#[test]
fn the_window_adds_a_language_and_lists_its_texts() {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    h.editor.open_translations();
    h.idle_frame();
    h.idle_frame();
    let field = h.find_text("fr-CA").expect("the tag field");
    h.set_field(field, "it");
    let add = h.find_text("Add").expect("Add");
    h.click_at(add);
    h.idle_frame();
    assert_eq!(h.editor.session.course.languages[0].tag, "it");
    assert_eq!(h.editor.ui.languages.chosen.as_deref(), Some("it"));
    assert_eq!(h.editor.ui.languages.list, LanguagesList::ToTranslate);
    assert!(h.find_text("Not translated").is_some());
}

#[test]
fn the_canvas_shows_the_language_and_the_course_stays_as_it_is() {
    let (mut h, words) = harness();
    let id = text_id(&h, &words);
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "it", "id": id, "text": "Buongiorno" }),
        )
        .expect("stores");
    h.idle_frame();
    assert!(h.find_text("Good morning").is_some());
    h.editor.show_canvas_language(Some("it"));
    h.idle_frame();
    assert!(h.find_text("Buongiorno").is_some());
    let preview = h.editor.shown_course();
    assert_eq!(preview.language.as_deref(), Some("it"));
    h.editor.show_canvas_language(None);
    h.idle_frame();
    assert!(h.find_text("Good morning").is_some());
    assert!(h.editor.shown_course().languages.len() == 1);
}

#[test]
fn a_text_edited_on_the_canvas_is_translated_with_one_undo_step() {
    let (mut h, words) = harness();
    h.editor.show_canvas_language(Some("it"));
    h.idle_frame();
    crate::canvas::start_inline_edit(&mut h.editor, &words);
    assert!(
        h.editor.ui.inline_edit.is_none(),
        "the main text is not open"
    );
    assert!(h.editor.ui.languages.translating.is_some());
    h.idle_frame();
    h.idle_frame();
    let field = h.find_text("Translation").expect("the empty field");
    h.click_at(field);
    h.type_text("Buongiorno");
    h.click_at(egui::pos2(field.x, 880.0));
    h.idle_frame();
    assert_eq!(stored(&h, &words).as_deref(), Some("Buongiorno"));
    let slide = h.editor.selection.slide.clone();
    let main = |h: &TestHarness| {
        let course = &h.editor.session.course;
        let (object, _) = course.slide(&slide).unwrap().object(&words).unwrap();
        serde_json::to_value(&object.kind).unwrap()["text"].clone()
    };
    assert_eq!(main(&h), "Good morning");
    h.editor.run("edit.undo", json!({})).expect("undo");
    assert_eq!(stored(&h, &words), None);
}

#[test]
fn removing_the_language_brings_the_main_one_back_to_the_canvas() {
    let (mut h, words) = harness();
    h.editor.show_canvas_language(Some("it"));
    h.idle_frame();
    h.editor
        .run("language.remove", json!({ "language": "it" }))
        .expect("removes");
    h.idle_frame();
    assert!(h.find_text("Good morning").is_some());
    crate::canvas::start_inline_edit(&mut h.editor, &words);
    assert!(h.editor.ui.inline_edit.is_some());
}

#[test]
fn a_captions_only_language_is_no_choice_and_its_captions_are_in_preview() {
    let (mut h, _) = harness();
    let slide = h.editor.selection.slide.clone();
    let added = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "audio", "src": "voice.mp3", "captions": "voice.vtt" },
                "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
            }),
        )
        .expect("adds a sound");
    let sound = added["id"].as_str().expect("id").to_owned();
    let slot = format!("slide/{slide}/object/{sound}/captions");
    h.editor
        .run(
            "language.set_file",
            json!({ "language": "it", "slot": slot, "src": "it.vtt" }),
        )
        .expect("stores");
    h.idle_frame();
    assert!(h.find_text("English").is_some(), "the language shown");
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["captions"] }),
        )
        .expect("updates");
    h.idle_frame();
    assert!(h.find_text("English").is_none());
    h.editor.ui.publish.language = Some("it".to_owned());
    let scope = coursecraft_course::PublishScope::default();
    let published = h.editor.course_to_publish(&scope).expect("publishes");
    assert_eq!(published.id, h.editor.session.course.id);

    let preview = h.editor.shown_course();
    let (object, _) = preview.slide(&slide).unwrap().object(&sound).unwrap();
    assert_eq!(object.kind.caption_tracks()[0].src, "it.vtt");
}

#[test]
fn an_export_of_the_main_language_leaves_out_captions_that_are_off() {
    let (mut h, _) = harness();
    let slide = h.editor.selection.slide.clone();
    let added = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "audio", "src": "voice.mp3",
                          "caption_tracks": [{ "src": "it.vtt", "language": "it" }] },
                "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
            }),
        )
        .expect("adds a sound");
    let sound = added["id"].as_str().expect("id").to_owned();
    let first = |h: &TestHarness| {
        let scope = coursecraft_course::PublishScope::default();
        let course = h.editor.course_to_export(&scope).expect("exports");
        let (object, _) = course.slide(&slide).unwrap().object(&sound).unwrap();
        object.kind.captions_in(None).map(str::to_owned)
    };
    assert_eq!(first(&h).as_deref(), Some("it.vtt"));
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["slides", "media", "player"] }),
        )
        .expect("updates");
    assert_eq!(first(&h), None);
}

#[test]
fn an_export_of_the_main_language_never_gains_captions() {
    let (mut h, _) = harness();
    let slide = h.editor.selection.slide.clone();
    let added = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "audio", "src": "voice.mp3" },
                "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
            }),
        )
        .expect("adds a sound");
    let sound = added["id"].as_str().expect("id").to_owned();
    h.editor
        .run(
            "language.add",
            json!({ "language": "fr", "parts": ["captions"] }),
        )
        .expect("adds");
    h.editor
        .run(
            "language.set_file",
            json!({ "language": "fr", "slot": format!("slide/{slide}/object/{sound}/captions"),
                    "src": "fr.vtt" }),
        )
        .expect("sets");
    let tracks = |course: &Course| {
        let (object, _) = course.slide(&slide).unwrap().object(&sound).unwrap();
        object.kind.caption_tracks().len()
    };
    let scope = coursecraft_course::PublishScope::default();
    assert_eq!(tracks(&h.editor.course_to_export(&scope).unwrap()), 0);
    // The main language picked by name is the same export.
    h.editor.ui.publish.language = Some("en".to_owned());
    assert_eq!(tracks(&h.editor.course_to_export(&scope).unwrap()), 0);
    // A package offers the captions in the captions menu.
    assert_eq!(tracks(&h.editor.course_to_publish(&scope).unwrap()), 1);
}

#[test]
fn file_has_one_translations_entry() {
    let (mut h, _) = harness();
    h.editor.ui.ribbon.visible = true;
    h.editor.ui.file_page.open = true;
    h.idle_frame();
    h.idle_frame();
    assert_eq!(h.find_texts("Translations…").len(), 1);
    for old in [
        "Translation",
        "Languages…",
        "Export Translation…",
        "Import Translation…",
        "Translate with AI…",
    ] {
        assert!(h.find_text(old).is_none(), "{old:?} is still in File");
    }
    let entry = h.find_text("Translations…").expect("entry");
    h.click_at(entry);
    h.idle_frame();
    assert!(!h.editor.ui.file_page.open);
    assert!(h.editor.ui.languages.open);
}

#[test]
fn command_search_finds_translations_by_its_old_names() {
    let (mut h, _) = harness();
    for query in [
        "translations",
        "languages",
        "export translation",
        "import translation",
        "translate",
    ] {
        h.editor.ui.command_search.open_fresh();
        query.clone_into(&mut h.editor.ui.command_search.query);
        h.idle_frame();
        h.idle_frame();
        assert!(
            h.find_text("Slides › Languages and Captions").is_some(),
            "{query:?} does not find Translations"
        );
    }
}

#[test]
fn the_window_reaches_export_import_and_ai_without_a_language() {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    h.editor.open_translations();
    h.idle_frame();
    h.idle_frame();
    let import = h.find_text("Import translation…").expect("Import");
    let requests = h.click_at_requests(import);
    assert!(
        requests.iter().any(|r| matches!(
            r,
            crate::EditorRequest::ImportTranslation { language: None }
        )),
        "{requests:?}"
    );
    let ai = h.find_text("Translate with AI…").expect("AI");
    h.click_at(ai);
    h.idle_frame();
    assert!(h.editor.ui.translate.open);
    assert!(!h.editor.ui.languages.open);
}
