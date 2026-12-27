//! The Translations window and the canvas in another language of the course.

use crate::EditorRequest;
use crate::languages::{LanguagesList, TranslationsCategory};
use crate::test_harness::TestHarness;
use coursecraft_course::{Course, LanguagePart, MAX_COURSE_LANGUAGES, language_part};
use coursecraft_format::languages::{TextState, language_texts};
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

/// The hello course in one language, with the Translations window open.
fn one_language() -> TestHarness {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    h.editor.set_file_ops_available(true);
    show(&mut h, TranslationsCategory::Languages);
    h
}

fn show(h: &mut TestHarness, category: TranslationsCategory) {
    h.editor.open_translations_at(category, None);
    h.idle_frame();
    h.idle_frame();
}

fn click(h: &mut TestHarness, label: &str) {
    let at = h
        .find_text_last(label)
        .unwrap_or_else(|| panic!("{label:?} is not shown"));
    h.click_at(at);
    h.idle_frame();
}

/// The tooltip at `at`, also right after a click, which hides tooltips a while.
fn why_disabled(h: &mut TestHarness, at: egui::Pos2) -> String {
    h.hover_at(egui::pos2(4.0, 890.0));
    h.advance_time(2.0);
    h.idle_frame();
    h.probe_tooltip(at).unwrap_or_default()
}

/// How many texts of the first further language are to translate.
fn open_texts(h: &TestHarness) -> usize {
    let course = &h.editor.session.course;
    language_texts(course, &course.languages[0].tag)
        .expect("the language")
        .iter()
        .filter(|text| text.state != TextState::Translated)
        .count()
}

/// Type into the first field that is empty and leave the focus in it.
fn type_a_translation(h: &mut TestHarness, text: &str) {
    let field = h.find_text("Translation").expect("an empty field");
    h.click_at(field);
    h.type_text(text);
}

fn has_translation(h: &TestHarness, language: usize, text: &str) -> bool {
    h.editor.session.course.languages[language]
        .texts
        .values()
        .any(|stored| stored.text == text)
}

/// The hello course with a sound that has captions in Italian.
fn with_italian_track() -> TestHarness {
    let mut h = one_language();
    let slide = h.editor.selection.slide.clone();
    h.editor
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
    h.idle_frame();
    h
}

#[test]
fn the_window_adds_a_language_and_lists_its_texts() {
    let mut h = one_language();
    click(&mut h, "Add language…");
    let field = h.find_text("fr-CA").expect("the tag field");
    h.set_field(field, "it");
    click(&mut h, "Add");
    assert_eq!(h.editor.session.course.languages[0].tag, "it");
    assert!(h.editor.session.course.languages[0].off.is_empty());
    assert_eq!(h.editor.ui.languages.chosen.as_deref(), Some("it"));
    assert!(
        h.find_text("Everything").is_some(),
        "its row is in the list"
    );
    assert!(h.find_text("0%").is_some());
    let label = format!("Texts ({})", open_texts(&h));
    click(&mut h, &label);
    assert_eq!(h.editor.ui.languages.list, LanguagesList::ToTranslate);
    assert!(h.find_text("Not translated").is_some());
}

#[test]
fn adding_a_language_for_player_and_captions_only() {
    let mut h = one_language();
    click(&mut h, "Add language…");
    let field = h.find_text("fr-CA").expect("the tag field");
    h.set_field(field, "it");
    assert!(h.find_text("The slides stay in English.").is_none());
    click(&mut h, "Slide texts");
    // Its name is a category too: the last one drawn is the check box.
    click(&mut h, "Pictures and media");
    assert!(h.find_text("The slides stay in English.").is_some());
    click(&mut h, "Add");
    let course = &h.editor.session.course;
    assert_eq!(
        course.languages[0].off,
        [LanguagePart::Slides, LanguagePart::Media].into()
    );
    assert!(h.find_text("Player, captions").is_some());
    let texts = language_texts(&h.editor.session.course, "it").unwrap();
    assert!(!texts.is_empty());
    assert!(
        texts
            .iter()
            .all(|text| language_part(&text.id) != LanguagePart::Slides)
    );
    assert!(h.find_text(&format!("Texts ({})", texts.len())).is_some());
}

#[test]
fn adding_a_language_needs_one_thing_to_translate() {
    let mut h = one_language();
    click(&mut h, "Add language…");
    let field = h.find_text("fr-CA").expect("the tag field");
    h.set_field(field, "it");
    for part in ["Slide texts", "Pictures and media", "Player", "Captions"] {
        click(&mut h, part);
    }
    let add = h.find_text("Add").expect("Add");
    let why = why_disabled(&mut h, add);
    assert_eq!(why, "Choose at least one thing to translate");
    h.click_at(add);
    assert!(h.editor.session.course.languages.is_empty());
}

#[test]
fn the_count_beside_texts_leaves_out_what_is_off() {
    let (mut h, _) = harness();
    show(&mut h, TranslationsCategory::Languages);
    let all = open_texts(&h);
    assert!(h.find_text(&format!("Texts ({all})")).is_some());
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["player"] }),
        )
        .expect("updates");
    let player = open_texts(&h);
    assert!(player > 0 && player < all);
    assert!(h.find_text(&format!("Texts ({player})")).is_some());
    for text in language_texts(&h.editor.session.course, "it").unwrap() {
        let words = coursecraft_format::languages::plain_text(&text.source);
        // Not a broken placeholder: the count is what matters here.
        let _ = h.editor.run(
            "language.set_text",
            json!({ "language": "it", "id": text.id, "text": words }),
        );
    }
    assert_eq!(open_texts(&h), 0);
    assert!(h.find_text("Texts").is_some(), "no count when all is done");
    assert!(h.find_text("100%").is_some());
}

#[test]
fn a_typed_text_is_stored_when_category_language_or_part_changes() {
    let (mut h, _) = harness();
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("adds");
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["player"] }),
        )
        .expect("updates");
    show(&mut h, TranslationsCategory::Texts);

    type_a_translation(&mut h, "Uno");
    click(&mut h, "Pictures and media");
    assert_eq!(h.editor.ui.languages.category, TranslationsCategory::Media);
    assert!(has_translation(&h, 0, "Uno"), "the category changed");

    show(&mut h, TranslationsCategory::Texts);
    type_a_translation(&mut h, "Due");
    h.pick_combo("Italiano", "Français");
    assert_eq!(h.editor.ui.languages.chosen.as_deref(), Some("fr"));
    assert!(has_translation(&h, 0, "Due"), "the language changed");
    assert!(!has_translation(&h, 1, "Due"));

    h.pick_combo("Français", "Italiano");
    type_a_translation(&mut h, "Tre");
    click(&mut h, "Translate it");
    let italian = &h.editor.session.course.languages[0];
    assert!(italian.translates(LanguagePart::Slides));
    assert!(has_translation(&h, 0, "Tre"), "a part changed");

    // The keyboard and the ribbon change category without leaving the field.
    type_a_translation(&mut h, "Quattro");
    h.editor
        .open_translations_at(TranslationsCategory::Files, None);
    assert!(has_translation(&h, 0, "Quattro"));
}

#[test]
fn a_typed_name_is_stored_when_the_window_moves_on() {
    let (mut h, _) = harness();
    show(&mut h, TranslationsCategory::Languages);
    click(&mut h, "Edit…");
    let field = h.find_text_last("Italiano").expect("the name field");
    h.click_at(field);
    h.press(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Italian");
    h.editor
        .open_translations_at(TranslationsCategory::Files, None);
    let name = h.editor.session.course.languages[0].name.as_deref();
    assert_eq!(name, Some("Italian"));
}

#[test]
fn a_language_known_only_from_caption_tracks_is_listed_and_nothing_is_written() {
    let mut h = with_italian_track();
    let before = h.editor.session.course.clone();
    assert!(h.find_text("Italiano").is_some());
    let remove = h.find_text("Remove…").expect("Remove");
    let why = why_disabled(&mut h, remove);
    assert!(why.contains("clip"), "{why:?}");
    let shown = h.find_texts("Show");
    let why = why_disabled(&mut h, shown[1]);
    assert!(why.contains("captions"), "{why:?}");
    click(&mut h, "Edit…");
    for category in [
        TranslationsCategory::Texts,
        TranslationsCategory::Media,
        TranslationsCategory::Files,
    ] {
        show(&mut h, category);
    }
    assert_eq!(h.editor.session.course, before);

    show(&mut h, TranslationsCategory::Languages);
    click(&mut h, "Edit…");
    // The last one drawn is the check box, not the category or the row.
    click(&mut h, "Player");
    let languages = &h.editor.session.course.languages;
    assert_eq!(languages.len(), 1);
    assert_eq!(languages[0].tag, "it");
    assert_eq!(
        languages[0].off,
        [LanguagePart::Slides, LanguagePart::Media].into()
    );
    h.editor.run("edit.undo", json!({})).expect("undo");
    assert_eq!(h.editor.session.course, before);
}

#[test]
fn a_part_that_is_off_offers_to_switch_it_on() {
    let (mut h, _) = harness();
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["player", "captions"] }),
        )
        .expect("updates");
    for (category, says, part) in [
        (
            TranslationsCategory::Texts,
            "The slides stay in English.",
            LanguagePart::Slides,
        ),
        (
            TranslationsCategory::Media,
            "The pictures and media stay in English.",
            LanguagePart::Media,
        ),
    ] {
        show(&mut h, category);
        assert!(h.find_text(says).is_some(), "{says}");
        click(&mut h, "Translate it");
        assert!(h.editor.session.course.languages[0].translates(part));
        assert!(h.find_text(says).is_none(), "{says}");
    }
}

#[test]
fn the_last_part_that_is_on_stays_on() {
    let (mut h, _) = harness();
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["player"] }),
        )
        .expect("updates");
    show(&mut h, TranslationsCategory::Languages);
    click(&mut h, "Edit…");
    let player = h.find_text_last("Player").expect("the check box");
    let why = why_disabled(&mut h, player);
    assert!(why.contains("Remove the language instead"), "{why:?}");
    h.click_at(player);
    let italian = &h.editor.session.course.languages[0];
    assert!(italian.translates(LanguagePart::Player));
}

#[test]
fn a_part_the_course_would_not_play_with_stays_off_and_says_why() {
    let mut h = with_italian_track();
    let slide = h.editor.selection.slide.clone();
    let sound = h
        .editor
        .session
        .course
        .slide(&slide)
        .and_then(|slide| slide.objects.last())
        .map(|object| object.id.clone())
        .expect("the sound");
    h.editor
        .run(
            "object.set_captions",
            json!({ "slide": slide, "object": sound, "captions": "voice.vtt" }),
        )
        .expect("captions");
    h.editor
        .run(
            "language.add",
            json!({ "language": "fr", "parts": ["player"] }),
        )
        .expect("adds");
    // Not a caption file: refused while captions are on, kept while they are off.
    let slot = format!("slide/{slide}/object/{sound}/captions");
    h.editor
        .run(
            "language.set_file",
            json!({ "language": "fr", "slot": slot, "src": "fr.txt" }),
        )
        .expect("kept");
    show(&mut h, TranslationsCategory::Languages);
    let french = h.find_text("Edit…").expect("the first row is French");
    h.click_at(french);
    h.idle_frame();
    click(&mut h, "Captions");
    let french = &h.editor.session.course.languages[0];
    assert!(!french.translates(LanguagePart::Captions));
    assert!(
        h.find_text_containing_last("would not play in").is_some(),
        "the reason is in the window"
    );
}

#[test]
fn removing_a_language_asks_first() {
    let (mut h, _) = harness();
    show(&mut h, TranslationsCategory::Languages);
    click(&mut h, "Remove…");
    assert!(
        h.find_text("Remove Italiano and its translations?")
            .is_some()
    );
    click(&mut h, "Cancel");
    assert_eq!(h.editor.session.course.languages.len(), 1);
    click(&mut h, "Remove…");
    click(&mut h, "Remove language");
    assert!(h.editor.session.course.languages.is_empty());
    assert!(h.editor.ui.languages.open);
}

#[test]
fn show_puts_a_language_on_the_canvas_and_back() {
    let (mut h, _) = harness();
    show(&mut h, TranslationsCategory::Languages);
    let buttons = h.find_texts("Show");
    h.click_at(buttons[1]);
    let on_canvas = |h: &TestHarness| {
        let course = &h.editor.session.course;
        h.editor
            .ui
            .languages
            .canvas_language(course)
            .map(str::to_owned)
    };
    assert_eq!(on_canvas(&h).as_deref(), Some("it"));
    let buttons = h.find_texts("Show");
    h.click_at(buttons[0]);
    assert_eq!(on_canvas(&h), None);
}

/// The window, and every category's last control, inside a small screen.
#[test]
fn the_window_fits_1366_by_768() {
    let course = Course::from_json(HELLO_COURSE).expect("hello course parses");
    let mut h = TestHarness::new_with_size(course, (1366.0, 768.0));
    for tag in ["it", "fr", "de", "es", "nl", "pl"] {
        h.editor
            .run("language.add", json!({ "language": tag }))
            .expect("adds");
    }
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1366.0, 768.0));
    for (category, last) in [
        (TranslationsCategory::Languages, "Add language…"),
        (TranslationsCategory::Texts, "Translate with AI…"),
        (TranslationsCategory::Media, "Language"),
        (TranslationsCategory::Files, "Import…"),
    ] {
        show(&mut h, category);
        let close = h.find_text_last("Close").expect("Close");
        assert!(screen.shrink(8.0).contains(close), "{category:?}: {close}");
        let (at, clip) = h.find_text_clipped(last).expect(last);
        assert!(
            screen.contains(at) && clip.contains(at) && at.y < close.y,
            "{category:?}: {last} at {at}, clip {clip}"
        );
        let report = h.layout_report(2);
        assert!(
            report.findings.is_empty(),
            "{category:?}: {:#?}",
            report.findings
        );
    }
    show(&mut h, TranslationsCategory::Languages);
    click(&mut h, "Add language…");
    let close = h.find_text_last("Close").expect("Close");
    let add = h.find_text("Add").expect("Add");
    assert!(add.y < close.y, "the form fits without scrolling");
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
fn command_search_translate_opens_the_texts() {
    let (mut h, _) = harness();
    h.editor.ui.command_search.open_fresh();
    "translate".clone_into(&mut h.editor.ui.command_search.query);
    h.idle_frame();
    h.idle_frame();
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.idle_frame();
    assert!(h.editor.ui.languages.open);
    assert_eq!(h.editor.ui.languages.category, TranslationsCategory::Texts);
}

#[test]
fn export_and_import_work_without_a_language() {
    let mut h = one_language();
    for category in [TranslationsCategory::Texts, TranslationsCategory::Media] {
        show(&mut h, category);
        assert!(
            h.find_text("The course is only in English. Add a language to translate it.")
                .is_some(),
            "{category:?}"
        );
        click(&mut h, "Add language…");
        assert_eq!(
            h.editor.ui.languages.category,
            TranslationsCategory::Languages
        );
        assert!(h.find_text("What do you want to translate?").is_some());
    }
    show(&mut h, TranslationsCategory::Files);
    let import = h.find_text("Import…").expect("Import");
    let requests = h.click_at_requests(import);
    assert!(
        requests
            .iter()
            .any(|r| matches!(r, EditorRequest::ImportTranslation { language: None })),
        "{requests:?}"
    );
    click(&mut h, "Export…");
    assert!(h.editor.ui.show_export_translation);
    assert!(!h.editor.ui.languages.open);
    click(&mut h, "Cancel");
    assert!(h.editor.ui.languages.open, "back in the window");
    assert_eq!(h.editor.ui.languages.category, TranslationsCategory::Files);
}

#[test]
fn a_file_goes_into_the_chosen_language_or_the_one_it_names() {
    let (mut h, _) = harness();
    h.editor.set_file_ops_available(true);
    show(&mut h, TranslationsCategory::Files);
    let import = |h: &mut TestHarness| {
        let at = h.find_text("Import…").expect("Import");
        h.click_at_requests(at)
            .into_iter()
            .find_map(|request| match request {
                EditorRequest::ImportTranslation { language } => Some(language),
                _ => None,
            })
            .expect("a request")
    };
    assert_eq!(import(&mut h).as_deref(), Some("it"));
    h.pick_combo("Italiano", "Another language");
    assert_eq!(import(&mut h), None);
}

#[test]
fn without_files_only_ai_translation_is_there() {
    let (mut h, _) = harness();
    h.editor.set_file_ops_available(false);
    show(&mut h, TranslationsCategory::Files);
    for label in ["Export…", "Import…"] {
        let button = h.find_text(label).expect(label);
        let why = why_disabled(&mut h, button);
        assert!(why.contains("desktop"), "{label}: {why:?}");
        let requests = h.click_at_requests(button);
        assert!(
            !requests.iter().any(|request| matches!(
                request,
                EditorRequest::ImportTranslation { .. } | EditorRequest::ExportTranslation { .. }
            )),
            "{requests:?}"
        );
        assert!(!h.editor.ui.show_export_translation);
    }
    show(&mut h, TranslationsCategory::Texts);
    click(&mut h, "Translate with AI…");
    assert!(h.editor.ui.translate.open);
}

#[test]
fn a_language_is_done_only_when_nothing_is_missing_or_out_of_date() {
    let mut h = with_italian_track();
    let slide = h.editor.selection.slide.clone();
    let picture = json!({
        "slide": slide,
        "kind": { "type": "image", "src": "a.png", "alt": "" },
        "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }
    });
    h.editor.run("object.add", picture).expect("adds a picture");
    let picture = h
        .editor
        .session
        .course
        .slide(&slide)
        .and_then(|slide| slide.objects.last())
        .map(|object| object.id.clone())
        .expect("the picture");
    h.editor
        .run(
            "language.add",
            json!({ "language": "fr", "parts": ["media"] }),
        )
        .expect("adds");
    let slot = format!("slide/{slide}/object/{picture}/image");
    h.editor
        .run(
            "language.set_file",
            json!({ "language": "fr", "slot": slot, "src": "fr.png" }),
        )
        .expect("sets");
    h.idle_frame();
    assert!(h.find_text("100%").is_some());
    // Italian is only in caption tracks: nothing says how far it is.
    assert!(h.find_text("0%").is_none());

    let mut course = h.editor.session.course.clone();
    if let Some(file) = course.languages[0].media.values_mut().next() {
        file.source = Some("older.png".to_owned());
    }
    h.editor.replace_course(course);
    show(&mut h, TranslationsCategory::Languages);
    assert!(h.find_text("100%").is_none(), "the main picture changed");
}

/// A course in English, Italian and French with two texts that hold a
/// variable: a translation without it is refused.
fn with_variables() -> TestHarness {
    let mut value: serde_json::Value = serde_json::from_str(HELLO_COURSE).expect("json");
    value["title"] = json!("Hello %learner%");
    value["scenes"][0]["title"] = json!("Bye %learner%");
    let course = Course::from_json(&value.to_string()).expect("the course");
    let mut h = TestHarness::new_with_size(course, (1600.0, 900.0));
    for tag in ["it", "fr"] {
        h.editor
            .run("language.add", json!({ "language": tag }))
            .expect("adds");
    }
    show(&mut h, TranslationsCategory::Texts);
    h
}

const REFUSED: [&str; 2] = ["Close", "Close and lose"];

#[test]
fn refused_texts_stay_through_every_change_of_the_window() {
    let mut h = with_variables();
    type_a_translation(&mut h, "Ciao");
    click(&mut h, "Pictures and media");
    assert_eq!(h.editor.ui.languages.category, TranslationsCategory::Media);
    assert!(h.find_text("Texts: 1 not stored").is_some());

    // The next refused text, after one was refused before.
    click(&mut h, "Texts: 1 not stored");
    assert!(h.find_text("Ciao").is_some(), "back in its field");
    assert!(
        h.find_text("the translation must keep every %name% and {name}")
            .is_some(),
        "with its reason"
    );
    type_a_translation(&mut h, "Addio");
    h.pick_combo("Italiano", "Français");
    assert_eq!(h.editor.ui.languages.chosen.as_deref(), Some("fr"));
    assert!(h.find_text("Ciao").is_none(), "the drafts are of Italian");
    type_a_translation(&mut h, "Salut");
    click(&mut h, "Languages");
    assert_eq!(h.find_texts("2 texts not stored").len(), 1);
    assert_eq!(h.find_texts("1 text not stored").len(), 1);

    // A part goes off and on again.
    h.editor
        .open_translations_at(TranslationsCategory::Languages, Some("it"));
    h.idle_frame();
    click(&mut h, "Edit…");
    click(&mut h, "Player");
    click(&mut h, "Player");
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("it"));
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Ciao").is_some());
    assert!(h.find_text("Addio").is_some());
}

#[test]
fn closing_with_refused_texts_asks_every_time() {
    let mut h = with_variables();
    type_a_translation(&mut h, "Ciao");
    click(&mut h, "Close");
    let one = "1 text could not be stored. Close and lose it?";
    assert!(h.find_text(one).is_some());
    click(&mut h, "Keep editing");
    assert!(h.editor.ui.languages.open);
    assert!(h.find_text("Ciao").is_some());
    type_a_translation(&mut h, "Addio");
    h.pick_combo("Italiano", "Français");
    for _ in 0..2 {
        click(&mut h, REFUSED[0]);
        assert!(
            h.find_text("2 texts could not be stored. Close and lose them?")
                .is_some()
        );
        let keep = h.find_text("Keep editing").expect("Keep editing");
        let lose = h.find_text(REFUSED[1]).expect("Close and lose");
        assert!(keep.x < lose.x, "Keep editing comes first");
        click(&mut h, "Keep editing");
        assert!(h.editor.ui.languages.open);
    }
    click(&mut h, "Close");
    click(&mut h, REFUSED[1]);
    assert!(!h.editor.ui.languages.open);
    show(&mut h, TranslationsCategory::Texts);
    assert!(h.find_text_containing("not stored").is_none());
}

#[test]
fn a_draft_on_the_canvas_never_shows_in_another_language() {
    let (mut h, _) = harness();
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("adds");
    let slide = h.editor.selection.slide.clone();
    let added = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "text", "text": "Hello %learner%" },
                "frame": { "x": 300, "y": 400, "w": 400, "h": 80 }
            }),
        )
        .expect("adds a text");
    let words = added["id"].as_str().expect("id").to_owned();
    h.editor.show_canvas_language(Some("it"));
    h.idle_frame();
    assert!(crate::languages::translate_in_place(
        &mut h.editor,
        &words,
        None
    ));
    h.idle_frame();
    h.idle_frame();
    type_a_translation(&mut h, "Ciao");
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    h.idle_frame();
    assert!(
        h.find_text("1 text could not be stored. Close and lose it?")
            .is_some()
    );
    // The keys of the canvas wait for the answer.
    h.press(egui::Key::Delete, egui::Modifiers::NONE);
    h.idle_frame();
    let slide = h.editor.session.course.slide(&slide).expect("the slide");
    assert!(slide.object(&words).is_some());
    click(&mut h, "Keep editing");
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.editor.ui.languages.list = LanguagesList::AllTexts;
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Ciao").is_none());
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("it"));
    h.idle_frame();
    assert!(h.find_text("Texts: 1 not stored").is_some());
}

#[test]
fn texts_and_files_are_collected_once_for_each_language() {
    let (mut h, _) = harness();
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("adds");
    let revision = h.editor.session.revision;
    let course = h.editor.session.course.clone();
    let state = &mut h.editor.ui.course.languages;
    let italian = state.texts(&course, revision, "it");
    let french = state.texts(&course, revision, "fr");
    assert!(std::sync::Arc::ptr_eq(
        &italian,
        &state.texts(&course, revision, "it")
    ));
    assert!(std::sync::Arc::ptr_eq(
        &french,
        &state.texts(&course, revision, "fr")
    ));
    let italian = state.media(&course, revision, "it");
    let french = state.media(&course, revision, "fr");
    assert!(std::sync::Arc::ptr_eq(
        &italian,
        &state.media(&course, revision, "it")
    ));
    assert!(std::sync::Arc::ptr_eq(
        &french,
        &state.media(&course, revision, "fr")
    ));
    let next = state.media(&course, revision + 1, "it");
    assert!(!std::sync::Arc::ptr_eq(&italian, &next), "a new revision");
}

#[test]
fn the_rows_of_the_texts_stand_as_far_apart_as_the_list_scrolls() {
    let (mut h, _) = harness();
    let slide = h.editor.selection.slide.clone();
    let title = json!({ "language": "it", "id": format!("slide/{slide}/title"), "text": "Ciao" });
    h.editor
        .run("language.set_text", title)
        .expect("translates");
    let title = json!({ "slide": slide, "title": "Another title" });
    h.editor.run("slide.update", title).expect("renames");
    show(&mut h, TranslationsCategory::Texts);
    let step = crate::languages::TEXT_ROW + crate::dialog::ROW_GAP;
    let steps = |h: &mut TestHarness| {
        let rows = h.find_texts("Translation");
        assert!(rows.len() > 2);
        let steps: Vec<f32> = rows
            .windows(2)
            .map(|pair| (pair[1].y - pair[0].y) / step)
            .collect();
        for step in &steps {
            assert!((step - step.round()).abs() < 0.01, "{steps:?}");
        }
    };
    steps(&mut h);
    assert!(h.find_text("Still right").is_some(), "a row with a button");
    // A text longer than its field, in the second row.
    let second = h.find_texts("Translation")[1];
    h.click_at(second);
    h.type_text("one\ntwo\nthree\nfour\nfive");
    h.idle_frame();
    steps(&mut h);
}

#[test]
fn a_refused_name_stays_in_its_field() {
    let mut h = with_italian_track();
    let tags = coursecraft_course::known_languages()
        .map(|(tag, _)| tag.to_owned())
        .filter(|tag| !tag.starts_with("en") && !tag.starts_with("it"))
        .take(MAX_COURSE_LANGUAGES)
        .collect::<Vec<_>>();
    assert_eq!(tags.len(), MAX_COURSE_LANGUAGES);
    for tag in tags {
        h.editor
            .run("language.add", json!({ "language": tag }))
            .expect("adds");
    }
    show(&mut h, TranslationsCategory::Languages);
    h.editor.ui.languages.edit_language("it");
    h.idle_frame();
    let field = h.find_text_last("Italiano").expect("the name");
    h.set_field(field, "Italian");
    h.idle_frame();
    assert_eq!(
        h.editor.session.course.languages.len(),
        MAX_COURSE_LANGUAGES
    );
    assert!(h.find_text("Italian").is_some(), "what was typed is there");
}

#[test]
fn texts_and_media_name_every_part_that_is_off() {
    let (mut h, _) = harness();
    let parts = |h: &mut TestHarness, parts: &[&str]| {
        h.editor
            .run(
                "language.update",
                json!({ "language": "it", "parts": parts }),
            )
            .expect("updates");
    };
    for (on, category, says) in [
        (
            vec!["slides", "media", "captions"],
            TranslationsCategory::Texts,
            "The player stays in English.",
        ),
        (
            vec!["slides", "media", "player"],
            TranslationsCategory::Texts,
            "The captions stay in English.",
        ),
        (
            vec!["slides", "media", "player"],
            TranslationsCategory::Media,
            "The captions stay in English.",
        ),
        (
            vec!["media"],
            TranslationsCategory::Texts,
            "These stay in English: slide texts, player, captions.",
        ),
        (
            vec!["player"],
            TranslationsCategory::Media,
            "These stay in English: pictures and media, captions.",
        ),
    ] {
        parts(&mut h, &on);
        show(&mut h, category);
        assert!(h.find_text(says).is_some(), "{says}");
        let undo = h.editor.undo_len_for_test();
        click(&mut h, "Translate it");
        assert!(h.find_text(says).is_none(), "{says}");
        assert!(h.find_text("Translate it").is_none());
        assert_eq!(h.editor.undo_len_for_test(), undo + 1, "one undo step");
    }
}

/// The status bar's globe: the accessible name and where it is.
fn globe(h: &mut TestHarness) -> Option<(String, egui::Rect)> {
    h.idle_frame();
    h.last_widgets.iter().find_map(|w| {
        let label = w.label.clone()?;
        label
            .starts_with("Language shown:")
            .then_some((label, w.bounds))
    })
}

fn open_globe(h: &mut TestHarness) {
    let (_, rect) = globe(h).expect("the globe");
    h.click_at(rect.center());
    h.idle_frame();
}

/// How many objects of the canvas are outlined as not translated.
fn untranslated_outlines(h: &mut TestHarness) -> usize {
    h.idle_frame();
    let warning = coursecraft_render::palette(&h.ctx).warning;
    h.frame_shapes(vec![])
        .iter()
        .filter(|clipped| {
            matches!(&clipped.shape, egui::Shape::Rect(rect)
                if rect.stroke == egui::Stroke::new(1.5, warning))
        })
        .count()
}

/// The main text of an object of the selected slide.
fn main_text(h: &TestHarness, object: &str) -> serde_json::Value {
    let course = &h.editor.session.course;
    let slide = course.slide(&h.editor.selection.slide).unwrap();
    let (object, _) = slide.object(object).unwrap();
    serde_json::to_value(&object.kind).unwrap()["text"].clone()
}

#[test]
fn the_globe_is_at_the_right_end_and_changes_the_canvas() {
    let (mut h, words) = harness();
    let id = text_id(&h, &words);
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "it", "id": id, "text": "Buongiorno" }),
        )
        .expect("stores");
    let (label, rect) = globe(&mut h).expect("the globe");
    assert_eq!(label, "Language shown: English");
    assert!(h.screen_rect.max.x - rect.max.x < 16.0, "{rect:?}");
    let fit = h.find_text_last("Fit").expect("zoom");
    assert!(fit.x < rect.min.x, "the zoom controls are before it");
    open_globe(&mut h);
    assert!(h.find_text("Translations…").is_some());
    click(&mut h, "Italiano");
    assert_eq!(globe(&mut h).unwrap().0, "Language shown: Italiano");
    assert!(h.find_text("Buongiorno").is_some());
    assert!(h.find_text("Translations…").is_none(), "the menu closed");
    open_globe(&mut h);
    click(&mut h, "Translations…");
    assert!(h.editor.ui.languages.open);
}

#[test]
fn the_globe_menu_marks_the_language_and_works_with_the_keyboard() {
    let (mut h, _) = harness();
    h.editor.show_canvas_language(Some("it"));
    open_globe(&mut h);
    let marked: Vec<String> = h
        .last_widgets
        .iter()
        .filter(|w| {
            w.role == egui::accesskit::Role::RadioButton
                && w.toggled == Some(egui::accesskit::Toggled::True)
        })
        .filter_map(|w| w.label.clone())
        .collect();
    assert_eq!(marked, ["Italiano"]);
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    h.idle_frame();
    assert!(h.find_text("Translations…").is_none(), "Escape closes");
    // From the keyboard: Enter opens with the marked language focused.
    let globe_id = egui::Id::unique("language_globe");
    h.ctx.memory_mut(|m| m.request_focus(globe_id));
    h.idle_frame();
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.idle_frame();
    assert!(h.find_text("Translations…").is_some(), "Enter opens");
    h.press(egui::Key::Escape, egui::Modifiers::NONE);
    h.idle_frame();
    assert!(h.find_text("Translations…").is_none());
    assert!(h.ctx.memory(|m| m.has_focus(globe_id)), "back on the globe");
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.idle_frame();
    h.press(egui::Key::Tab, egui::Modifiers::SHIFT);
    h.press(egui::Key::Enter, egui::Modifiers::NONE);
    h.idle_frame();
    assert_eq!(globe(&mut h).unwrap().0, "Language shown: English");
    assert!(h.find_text("Translations…").is_none(), "the menu closed");
}

#[test]
fn captions_only_draws_no_globe() {
    let (mut h, _) = harness();
    assert!(globe(&mut h).is_some());
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["captions"] }),
        )
        .expect("updates");
    assert!(globe(&mut h).is_none());
}

#[test]
fn a_language_no_longer_offered_leaves_the_canvas() {
    let (mut h, words) = harness();
    let captions = json!({ "language": "it", "parts": ["captions"] });
    h.editor.show_canvas_language(Some("it"));
    h.idle_frame();
    h.editor.run("language.update", captions).expect("updates");
    h.idle_frame();
    assert_eq!(h.editor.ui.languages.canvas, None);
    assert_ne!(h.editor.shown_course().language.as_deref(), Some("it"));
    crate::canvas::start_inline_edit(&mut h.editor, &words);
    assert!(h.editor.ui.inline_edit.is_some(), "the main text");
    h.editor.ui.inline_edit = None;
    // Undo offers it again; the canvas stays where it was put.
    h.editor.run("edit.undo", json!({})).expect("undo");
    h.idle_frame();
    assert_eq!(h.editor.ui.languages.canvas, None);
    // Nor can it be shown while it is not offered.
    h.editor.run("edit.redo", json!({})).expect("redo");
    h.editor.show_canvas_language(Some("it"));
    assert_eq!(h.editor.ui.languages.canvas, None);
    // Undoing the language itself does the same.
    h.editor.run("edit.undo", json!({})).expect("undo");
    h.editor.show_canvas_language(Some("it"));
    h.editor.run("edit.undo", json!({})).expect("undo the add");
    h.idle_frame();
    assert_eq!(h.editor.ui.languages.canvas, None);
}

#[test]
fn with_slide_texts_off_a_double_click_edits_the_main_text() {
    let (mut h, words) = harness();
    h.editor.show_canvas_language(Some("it"));
    assert!(untranslated_outlines(&mut h) > 0, "nothing is translated");
    let id = text_id(&h, &words);
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "it", "id": id, "text": "Buongiorno" }),
        )
        .expect("stores");
    h.idle_frame();
    assert!(h.find_text("Buongiorno").is_some());
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["player"] }),
        )
        .expect("updates");
    h.idle_frame();
    assert!(h.find_text("Buongiorno").is_none(), "the main text");
    assert_eq!(untranslated_outlines(&mut h), 0);
    let at = h.find_text_last("Good morning").expect("the main text");
    h.double_click_at(at);
    h.idle_frame();
    assert!(h.editor.ui.languages.translating.is_none());
    let edit = h.editor.ui.inline_edit.as_ref().expect("the main text");
    assert_eq!(edit.buffer, "Good morning");
    h.press(egui::Key::A, egui::Modifiers::COMMAND);
    h.type_text("Good evening");
    h.click_at(egui::pos2(at.x, at.y + 200.0));
    h.idle_frame();
    assert_eq!(main_text(&h, &words), "Good evening");
    assert_eq!(stored(&h, &words), Some("Buongiorno".to_owned()));
    h.editor.run("edit.undo", json!({})).expect("undo");
    assert_eq!(main_text(&h, &words), "Good morning");
}

/// Translate the title box of a new slide on the canvas, with these parts on,
/// and give back the translation of the box and of the slide's title.
fn translate_a_title_box(parts: &[&str]) -> (Option<String>, Option<String>) {
    let (mut h, _) = harness();
    let master = h
        .editor
        .run("master.add", json!({ "title": "Base" }))
        .expect("adds a master");
    let base = master["id"].as_str().expect("id").to_owned();
    h.editor
        .run(
            "master.add_placeholder",
            json!({ "master": base, "kind": "title", "id": "base-title",
                    "frame": { "x": 80, "y": 40, "w": 900, "h": 90 } }),
        )
        .unwrap_or_else(|| panic!("{:?}", h.editor.ui.last_error));
    let added = h
        .editor
        .run("slide.add", json!({ "title": "Safety first" }))
        .expect("adds a slide");
    let slide = added["id"].as_str().expect("id").to_owned();
    h.editor.selection.slide.clone_from(&slide);
    let scenes = &mut h.editor.session.course.scenes;
    for new in scenes.iter_mut().flat_map(|scene| &mut scene.slides) {
        if new.id == slide {
            new.master = Some(base.clone());
        }
    }
    let course = &h.editor.session.course;
    let shown = course.slide(&slide).unwrap();
    let words = course
        .slide_title_placeholder(shown)
        .expect("a title")
        .id
        .clone();
    h.editor
        .run(
            "object.add",
            json!({
                "slide": slide, "id": words,
                "kind": { "type": "text", "text": "Safety first" },
                "frame": { "x": 80, "y": 40, "w": 900, "h": 90 }
            }),
        )
        .expect("adds the title box");
    let course = &h.editor.session.course;
    let shown = course.slide(&slide).unwrap();
    assert_eq!(
        course.slide_title_box_text(shown),
        Some("Safety first".to_owned())
    );
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": parts }),
        )
        .expect("updates");
    h.editor.show_canvas_language(Some("it"));
    h.idle_frame();
    crate::canvas::start_inline_edit(&mut h.editor, &words);
    h.idle_frame();
    h.idle_frame();
    let field = h.find_text("Translation").expect("the empty field");
    h.click_at(field);
    h.type_text("Prima la sicurezza");
    h.click_at(egui::pos2(field.x, 880.0));
    h.idle_frame();
    let texts = &h.editor.session.course.languages[0].texts;
    let of = |id: String| texts.get(&id).map(|text| text.text.clone());
    (
        of(format!("slide/{slide}/object/{words}/text")),
        of(format!("slide/{slide}/title")),
    )
}

#[test]
fn a_title_box_leaves_the_slide_title_alone_while_the_player_is_off() {
    let typed = Some("Prima la sicurezza".to_owned());
    assert_eq!(
        translate_a_title_box(&["slides", "player"]),
        (typed.clone(), typed.clone())
    );
    assert_eq!(translate_a_title_box(&["slides"]), (typed, None));
}

const ONE_LOST: &str = "1 text could not be stored. Close and lose it?";

#[test]
fn a_refused_text_goes_with_its_language_to_a_new_tag() {
    let mut h = with_variables();
    type_a_translation(&mut h, "Ciao");
    click(&mut h, "Languages");
    for (from, to) in [("it", "IT"), ("IT", "it-CH")] {
        h.editor
            .run("language.update", json!({ "language": from, "tag": to }))
            .expect("another tag");
        h.idle_frame();
        assert_eq!(h.find_texts("1 text not stored").len(), 1, "{to}");
        h.editor
            .open_translations_at(TranslationsCategory::Texts, Some(to));
        h.idle_frame();
        h.idle_frame();
        assert!(h.find_text("Ciao").is_some(), "{to}");
        click(&mut h, "Languages");
    }
    click(&mut h, "Close");
    assert!(h.find_text(ONE_LOST).is_some());
}

#[test]
fn a_typed_text_survives_a_new_tag_before_it_is_stored() {
    let mut h = with_variables();
    let field = h.find_texts("Translation")[2];
    h.click_at(field);
    h.type_text("Benvenuti");
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "tag": "it-CH" }),
        )
        .expect("another tag");
    h.idle_frame();
    click(&mut h, "Languages");
    assert_eq!(h.editor.session.course.languages[0].tag, "it-CH");
    assert!(has_translation(&h, 0, "Benvenuti"));
}

#[test]
fn texts_of_a_language_that_is_gone_are_asked_about_and_tried_again() {
    let mut h = with_variables();
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.idle_frame();
    h.idle_frame();
    let field = h.find_texts("Translation")[2];
    h.click_at(field);
    h.type_text("Bienvenue");
    // Another program takes the language away.
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    h.idle_frame();
    assert_eq!(h.editor.session.course.languages.len(), 1);
    assert!(h.find_text("Texts: 1 not stored").is_some());
    assert!(
        h.find_text("Not stored, for a language the course no longer has: 1")
            .is_some()
    );
    click(&mut h, "Close");
    assert!(h.find_text(ONE_LOST).is_some());
    click(&mut h, "Keep editing");
    h.editor.session.redo().expect("redo");
    h.idle_frame();
    click(&mut h, "Languages");
    assert!(has_translation(&h, 1, "Bienvenue"), "tried again");
    click(&mut h, "Close");
    assert!(!h.editor.ui.languages.open);
}

#[test]
fn a_refused_text_of_a_part_that_is_off_is_named() {
    let mut h = with_variables();
    type_a_translation(&mut h, "Ciao");
    click(&mut h, "Languages");
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["slides"] }),
        )
        .expect("updates");
    show(&mut h, TranslationsCategory::Texts);
    assert!(h.find_text("Ciao").is_none(), "its row is off");
    assert!(h.find_text("Not stored in player: 1").is_some());
    click(&mut h, "Translate it");
    assert!(h.find_text("Ciao").is_some());
}

#[test]
fn a_refused_text_of_a_slide_that_is_gone_is_forgotten_when_the_window_opens() {
    let mut h = with_variables();
    let slide = h.editor.selection.slide.clone();
    let words = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "text", "text": "Hi %learner%" },
                "frame": { "x": 300, "y": 400, "w": 400, "h": 80 }
            }),
        )
        .expect("adds a text")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    h.editor.show_canvas_language(Some("it"));
    h.editor.ui.languages.open = false;
    h.idle_frame();
    assert!(crate::languages::translate_in_place(
        &mut h.editor,
        &words,
        None
    ));
    h.idle_frame();
    h.idle_frame();
    type_a_translation(&mut h, "Ciao");
    h.editor.show_canvas_language(None);
    show(&mut h, TranslationsCategory::Languages);
    assert!(h.find_text("Texts: 1 not stored").is_some());
    h.editor.ui.languages.open = false;
    h.editor
        .run("object.delete", json!({ "slide": slide, "object": words }))
        .expect("deletes");
    show(&mut h, TranslationsCategory::Languages);
    assert!(h.find_text("Texts: 1 not stored").is_none());
}

#[test]
fn a_name_typed_for_a_language_that_is_gone_is_not_counted() {
    let mut h = with_variables();
    type_a_translation(&mut h, "Ciao");
    click(&mut h, "Languages");
    h.editor.ui.languages.edit_language("fr");
    h.idle_frame();
    let field = h.find_text_last("Français").expect("the name");
    h.click_at(field);
    h.type_text("x");
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    h.idle_frame();
    click(&mut h, "Close");
    assert!(h.find_text(ONE_LOST).is_some());
}

#[test]
fn texts_of_a_removed_language_do_not_go_to_the_next_one() {
    let mut h = with_variables();
    type_a_translation(&mut h, "Ciao");
    click(&mut h, "Languages");
    // Without translations, French takes the place of Italian unchanged.
    h.editor
        .run("language.remove", json!({ "language": "it" }))
        .expect("removes");
    h.idle_frame();
    show(&mut h, TranslationsCategory::Texts);
    assert!(h.find_text("Ciao").is_none());
    assert!(
        h.find_text("Not stored, for a language the course no longer has: 1")
            .is_some()
    );
    click(&mut h, "Close");
    assert!(h.find_text(ONE_LOST).is_some());
}

#[test]
fn the_publish_language_row_needs_a_language_learners_can_choose() {
    let (mut h, _) = harness();
    h.editor.open_publish_dialog();
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("All, learners choose").is_some());
    assert!(h.find_text("Language").is_some());
    h.editor
        .run(
            "language.update",
            json!({ "language": "it", "parts": ["captions"] }),
        )
        .expect("updates");
    h.idle_frame();
    h.idle_frame();
    assert!(h.editor.ui.publish.open);
    assert!(h.find_text("All, learners choose").is_none());
    assert!(h.find_text("Language").is_none());
}

#[test]
fn a_language_added_in_the_place_of_another_does_not_take_its_texts() {
    let mut h = with_variables();
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.idle_frame();
    type_a_translation(&mut h, "Salut");
    click(&mut h, "Languages");
    // In one step, with nothing stored in either.
    h.editor
        .run_batch(&[
            ("language.remove".to_owned(), json!({ "language": "fr" })),
            ("language.add".to_owned(), json!({ "language": "de" })),
        ])
        .expect("another language");
    h.idle_frame();
    assert_eq!(h.editor.session.course.languages[1].tag, "de");
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("de"));
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Salut").is_none());
    assert!(
        h.find_text("Not stored, for a language the course no longer has: 1")
            .is_some()
    );
}

#[test]
fn a_language_with_translations_keeps_its_texts_under_any_new_tag() {
    let mut h = with_variables();
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "it", "id": "chrome/nextSlide", "text": "Avanti" }),
        )
        .expect("stores");
    type_a_translation(&mut h, "Ciao");
    h.editor
        .run("language.update", json!({ "language": "it", "tag": "scn" }))
        .expect("another tag");
    h.idle_frame();
    assert!(h.find_text("Ciao").is_some());
}

#[test]
fn a_language_that_is_back_is_no_longer_said_to_be_gone() {
    let mut h = with_variables();
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.idle_frame();
    h.idle_frame();
    let field = h.find_texts("Translation")[2];
    h.click_at(field);
    h.type_text("Bienvenue");
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Texts: 1 not stored").is_some());
    h.editor.session.redo().expect("redo");
    h.editor.ui.languages.chosen = Some("fr".to_owned());
    h.idle_frame();
    h.idle_frame();
    assert!(h.find_text("Bienvenue").is_some(), "in its field");
    assert!(
        h.find_text("The course no longer has this language.")
            .is_none()
    );
    assert!(h.find_text("Texts: 1 not stored").is_none());
    click(&mut h, "Close");
    assert!(!h.editor.ui.languages.open);
    assert!(has_translation(&h, 1, "Bienvenue"));
}

#[test]
fn a_state_shown_on_the_canvas_keeps_the_video_bar_of_the_language_drawn() {
    let (mut h, _) = harness();
    let slide = h.editor.selection.slide.clone();
    let video = h
        .editor
        .run(
            "object.add",
            json!({
                "slide": slide,
                "kind": { "type": "video", "src": "clip.mp4", "controls": "always" },
                "frame": { "x": 40, "y": 40, "w": 320, "h": 180 }
            }),
        )
        .expect("adds a video")["id"]
        .as_str()
        .expect("id")
        .to_owned();
    h.editor
        .run("language.add", json!({ "language": "ar" }))
        .expect("adds");
    h.editor.selection.object = Some(video);
    h.idle_frame();
    h.editor.ui.preview_state = Some("hover".to_owned());
    for (language, mirrored) in [(None, false), (Some("ar"), true)] {
        h.editor.show_canvas_language(language);
        h.idle_frame();
        h.idle_frame();
        let bars: Vec<bool> = h
            .editor
            .ui
            .canvas_compose_cache
            .items()
            .iter()
            .filter_map(|item| match item.visual {
                coursecraft_render::Visual::Video { bar_rtl, .. } => Some(bar_rtl),
                _ => None,
            })
            .collect();
        assert_eq!(bars, [mirrored], "{language:?}");
        assert_eq!(h.editor.ui.preview_state.as_deref(), Some("hover"));
    }
}
