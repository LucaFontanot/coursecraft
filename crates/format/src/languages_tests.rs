use coursecraft_course::{Course, CourseLanguage, LanguageFile, Translation};
use serde_json::json;

use crate::languages::*;
use crate::xliff::{parse_xliff, translation_units};

fn course(slide: serde_json::Value) -> Course {
    let mut course: Course = serde_json::from_value(json!({
        "schema_version": coursecraft_course::SCHEMA_VERSION,
        "id": "c",
        "title": "Course",
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [slide] }],
    }))
    .unwrap();
    course.languages.push(CourseLanguage::new("it"));
    course
}

fn word_bank() -> Course {
    course(json!({
        "id": "q",
        "title": "Blanks",
        "question": {
            "kind": "word_bank",
            "prompt": "Fill in",
            "choices": [],
            "word_bank_text": "The {cat} sat on the {mat}",
            "word_bank_distractors": ["dog"],
        },
    }))
}

#[test]
fn untranslated_texts_show_the_main_language() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    set_translation(&mut c, "it", "slide/s1/title", Some("Ciao")).unwrap();
    let italian = course_in_language(&c, "it").unwrap();
    assert_eq!(italian.slide("s1").unwrap().title, "Ciao");
    assert_eq!(italian.title, "Course");
    assert_eq!(italian.language.as_deref(), Some("it"));
    assert!(italian.languages.is_empty());
    assert!(course_in_language(&c, "de").is_none());

    let main = course_in_language(&c, "en").unwrap();
    assert_eq!(main.slide("s1").unwrap().title, "Hello");
}

#[test]
fn an_unknown_id_is_listed_and_never_used() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let stored = Translation {
        source: "Hello".to_owned(),
        text: "Ciao".to_owned(),
    };
    c.languages[0]
        .texts
        .insert("slide/old/title".to_owned(), stored);
    c.languages[0].media.insert(
        "slide/old/object/o/image".to_owned(),
        LanguageFile {
            source: None,
            src: "images/it.png".to_owned(),
        },
    );
    let status = language_status(&c, "it").unwrap();
    assert_eq!(
        status.unused,
        ["slide/old/title", "slide/old/object/o/image"]
    );
    assert_eq!(
        course_in_language(&c, "it")
            .unwrap()
            .slide("s1")
            .unwrap()
            .title,
        "Hello"
    );
    assert_eq!(remove_unused(&mut c).len(), 2);
    assert!(c.languages[0].texts.is_empty() && c.languages[0].media.is_empty());
}

#[test]
fn a_word_bank_translation_needs_the_same_number_of_blanks() {
    let mut c = word_bank();
    let id = "slide/q/question/word_bank_text";
    assert_eq!(
        set_translation(&mut c, "it", id, Some("Il {gatto} dorme")),
        Err(LanguageError::Blanks(id.to_owned()))
    );
    set_translation(&mut c, "it", id, Some("Sul {tappeto} sta il {gatto}")).unwrap();
}

#[test]
fn author_labels_need_a_translation_and_built_in_ones_do_not() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let is_label = |text: &LanguageText| text.id.starts_with("chrome/");
    assert!(!language_texts(&c, "it").unwrap().iter().any(is_label));
    let key = coursecraft_course::CHROME_STRINGS[0].0;
    c.strings.insert(key.to_owned(), "My own words".to_owned());
    assert_eq!(
        language_texts(&c, "it")
            .unwrap()
            .iter()
            .filter(|text| is_label(text))
            .count(),
        1
    );
    // Until it is translated, the language shows its own built-in label.
    let italian = course_in_language(&c, "it").unwrap();
    assert_ne!(italian.chrome_string(key), "My own words");
}

#[test]
fn a_translation_file_goes_into_its_language_only() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let before = translation_units(&c, "");
    let file = r#"<?xml version="1.0"?><xliff version="1.2"><file source-language="en" target-language="it" datatype="plaintext" original="course"><body>
<trans-unit id="slide/s1/title"><source>Hello</source><target>Ciao</target></trans-unit>
<trans-unit id="slide/s9/title"><source>Hello</source><target>Ciao</target></trans-unit>
<trans-unit id="course/title"><source>Old title</source><target>Corso</target></trans-unit>
</body></file></xliff>"#;
    let report = import_language(&mut c, "it", &parse_xliff(file.as_bytes()).unwrap()).unwrap();
    assert_eq!(report.applied, 1);
    assert_eq!(report.unknown_ids, ["slide/s9/title"]);
    assert_eq!(report.source_changed, ["course/title"]);
    assert_eq!(translation_units(&c, ""), before);
    assert_eq!(c.languages[0].texts.len(), 1);
}

#[test]
fn publishing_keeps_only_what_is_shown() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    set_translation(&mut c, "it", "slide/s1/title", Some("Ciao")).unwrap();
    set_translation(&mut c, "it", "course/title", Some("Corso")).unwrap();
    c.title = "Another title".to_owned();
    keep_shown_only(&mut c);
    assert_eq!(
        c.languages[0].texts.keys().collect::<Vec<_>>(),
        ["slide/s1/title"]
    );
}

#[test]
fn texts_that_move_to_other_ids_keep_their_translation() {
    let c = {
        let mut c = word_bank();
        if let Some(question) = &mut c.scenes[0].slides[0].question {
            question.word_bank_distractors = vec!["dog".to_owned(), "bird".to_owned()];
        }
        let id = "slide/q/question/word_bank_distractors";
        set_translation(&mut c, "it", &format!("{id}/0"), Some("cane")).unwrap();
        set_translation(&mut c, "it", &format!("{id}/1"), Some("uccello")).unwrap();
        c
    };
    let mut after = c.clone();
    if let Some(question) = &mut after.scenes[0].slides[0].question {
        question.word_bank_distractors.remove(0);
    }
    carry_translations(&c, &mut after, true);
    let italian = course_in_language(&after, "it").unwrap();
    let question = italian.scenes[0].slides[0].question.as_ref().unwrap();
    assert_eq!(question.word_bank_distractors, ["uccello"]);
}

#[test]
fn a_person_types_plain_words_unless_the_text_has_several_formatted_parts() {
    assert_eq!(
        editable_text("Salt &amp; oil", "Sale &amp; olio"),
        "Sale & olio"
    );
    assert_eq!(
        from_editable("Salt &amp; oil", "Sale & <olio>"),
        "Sale &amp; &lt;olio&gt;"
    );
    let one = "<g id=\"r0\">Salt</g>";
    assert_eq!(editable_text(one, one), "Salt");
    assert_eq!(from_editable(one, "Sale"), "<g id=\"r0\">Sale</g>");
    let two = "<g id=\"r0\">Salt</g><g id=\"r1\"> now</g>";
    assert_eq!(editable_text(two, two), two);
    assert_eq!(from_editable(two, two), two);
}

#[test]
fn every_translation_file_of_a_language_comes_back_into_it() {
    use crate::translation::{TranslationFormat, export_translation, parse_translation};
    let mut c = course(json!({ "id": "s1", "title": "Salt & oil" }));
    let id = "slide/s1/title";
    set_translation(
        &mut c,
        "it",
        id,
        Some(
            "Sale &amp; <olio>"
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .as_str(),
        ),
    )
    .unwrap();
    for format in [
        TranslationFormat::Xliff12,
        TranslationFormat::Xliff2,
        TranslationFormat::Csv,
    ] {
        let text = export_translation(&c, "it", format).unwrap();
        let doc = parse_translation(text.as_bytes()).unwrap();
        let mut back = c.clone();
        back.languages[0].texts.clear();
        let wanted = (format == TranslationFormat::Csv).then_some("it");
        let tag = import_target(&back, wanted, &doc).unwrap().unwrap();
        let report = import_language(&mut back, &tag, &doc).unwrap();
        assert_eq!(report.applied, 1, "{format:?}");
        assert_eq!(back, c, "{format:?}");
    }
}

#[test]
fn an_out_of_date_translation_is_not_exported() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    set_translation(&mut c, "it", "slide/s1/title", Some("Ciao")).unwrap();
    c.scenes[0].slides[0].title = "Goodbye".to_owned();
    let format = crate::translation::TranslationFormat::Xliff12;
    let text = crate::translation::export_translation(&c, "it", format).unwrap();
    assert!(!text.contains("Ciao"));
}

#[test]
fn a_file_for_no_language_of_the_course_is_refused() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let mut doc = parse_xliff(crate::xliff::export_xliff(&c, "de").unwrap().as_bytes()).unwrap();
    assert!(matches!(
        import_target(&c, None, &doc),
        Err(LanguageError::NotOffered(_))
    ));
    // Choosing a language does not make it a file for that one.
    for wanted in ["IT", "en"] {
        let refused = import_target(&c, Some(wanted), &doc)
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("de") && refused.contains(wanted),
            "{refused}"
        );
    }
    doc.target_language = "it-CH".to_owned();
    assert_eq!(
        import_target(&c, Some("IT"), &doc),
        Ok(Some("it".to_owned()))
    );
    doc.target_language.clear();
    assert_eq!(import_target(&c, None, &doc), Err(LanguageError::Unclear));
    assert_eq!(
        import_target(&c, Some("IT"), &doc),
        Ok(Some("it".to_owned()))
    );
    assert_eq!(import_target(&c, Some("en"), &doc), Ok(None));
    // A course in one language takes any file, as it always did.
    c.languages.clear();
    assert_eq!(import_target(&c, None, &doc), Ok(None));
}

#[test]
fn a_package_in_one_further_language_has_a_course_id_of_its_own() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    c.languages.push(CourseLanguage::new("pt_BR"));
    let id = |c: &Course, tag: &str| course_for_language_package(c, tag).unwrap().id;
    assert_eq!(id(&c, "en"), "c");
    assert_eq!(id(&c, "it"), "c-it");
    assert_eq!(id(&c, "pt-BR"), "c-pt-br");
    // It stays an id a course may have.
    c.id = "x".repeat(coursecraft_course::MAX_COURSE_ID_CHARS);
    let long = id(&c, "pt-BR");
    assert_eq!(long.len(), coursecraft_course::MAX_COURSE_ID_CHARS);
    assert!(long.ends_with("x-pt-br"));
    assert_eq!(course_in_language(&c, "it").unwrap().id, c.id);
}

#[test]
fn only_a_course_with_several_languages_has_the_label_of_the_list_to_translate() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let has_label = |c: &Course| {
        translation_units(c, "")
            .iter()
            .any(|unit| unit.id == "chrome/courseLanguage")
    };
    assert!(has_label(&c));
    c.languages.clear();
    assert!(!has_label(&c));
}

#[test]
fn a_new_answer_takes_the_translation_of_an_answer_not_of_a_picture() {
    let mut c = course(json!({
        "id": "q", "title": "Pick",
        "question": { "kind": "multiple_choice", "prompt": "Which", "choices": [
            { "id": "c1", "text": "Bow", "correct": true,
              "picture": { "src": "bow.png", "alt": "Bow" } },
            { "id": "c2", "text": "Ship" }
        ] }
    }));
    let prefix = "slide/q/question/choice";
    set_translation(&mut c, "it", &format!("{prefix}/c1"), Some("Prua")).unwrap();
    let alt = format!("{prefix}/c1/picture/alt");
    set_translation(&mut c, "it", &alt, Some("Fiocco")).unwrap();
    let mut after = c.clone();
    let question = after.scenes[0].slides[0].question.as_mut().unwrap();
    question.choices[1].text = "Bow".to_owned();
    carry_translations(&c, &mut after, true);
    let texts = &after.languages[0].texts;
    assert_eq!(texts[&format!("{prefix}/c2")].text, "Prua");
}

#[test]
fn the_label_of_a_player_button_is_a_text_to_translate() {
    let mut c = course(json!({ "id": "s1", "title": "One" }));
    c.player = serde_json::from_value(json!({ "buttons": [
        { "id": "b", "label": "Help", "steps": [{ "action": { "action": "print_slide" } }] }
    ] }))
    .unwrap();
    let xliff = crate::xliff::export_xliff(&c, "it").unwrap();
    assert!(xliff.contains("player_button/b/label"), "{xliff}");
    set_translation(&mut c, "it", "player_button/b/label", Some("Aiuto")).unwrap();
    let italian = course_in_language(&c, "it").unwrap();
    assert_eq!(italian.player.buttons[0].label, "Aiuto");
}
