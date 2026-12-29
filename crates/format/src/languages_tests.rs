use coursecraft_course::{
    Course, CourseLanguage, LanguageFile, LanguagePart, ObjectKind, Translation,
    apply_caption_parts,
};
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
fn a_long_course_id_never_gives_two_packages_one_id() {
    const MAX: usize = coursecraft_course::MAX_COURSE_ID_CHARS;
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    for tag in ["fr", "br", "pt-BR"] {
        c.languages.push(CourseLanguage::new(tag));
    }
    let tail = |end: &str| format!("{}{end}", "a".repeat(MAX - end.len()));
    for id in [
        tail("-fr"),
        tail("-br"),
        tail("-pt-br"),
        tail("-pt-br-br"),
        tail("_pt-br"),
        tail("_pt_br"),
        tail("_fr"),
        format!("{}-ptxyz", "a".repeat(MAX - 6)),
        format!("{}_ptxyz", "a".repeat(MAX - 6)),
        "a".repeat(MAX),
        "short".to_owned(),
    ] {
        c.id = id.clone();
        let ids: Vec<String> = ["en", "fr", "br", "pt-BR"]
            .iter()
            .map(|tag| course_for_language_package(&c, tag).unwrap().id)
            .collect();
        for (i, one) in ids.iter().enumerate() {
            assert!(one.len() <= MAX, "{id}: {one}");
            assert!(
                one.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'),
                "{id}: {one}"
            );
            assert!(!ids[i + 1..].contains(one), "{id}: {ids:?}");
        }
        assert_eq!(course_for_language_package(&c, "PT_br").unwrap().id, ids[3]);
    }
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

/// A slide with a text, a picture and a sound with captions, each with a French
/// counterpart, in a course whose French leaves out `off`.
fn french_without(off: &[LanguagePart]) -> Course {
    let frame = json!({ "x": 0, "y": 0, "w": 50, "h": 50 });
    let mut c = course(json!({ "id": "s1", "title": "Hello", "objects": [
        { "id": "t1", "frame": frame, "kind": { "type": "text", "text": "Read" } },
        { "id": "pic", "frame": frame, "kind": { "type": "image", "src": "a.png", "alt": "A" } },
        { "id": "voice", "frame": frame,
          "kind": { "type": "audio", "src": "v.mp3", "captions": "v.vtt" } },
    ] }));
    c.language = Some("en".to_owned());
    c.strings
        .insert("nextSlide".to_owned(), "Onward".to_owned());
    c.languages = vec![CourseLanguage::new("fr")];
    for (id, text) in [
        ("slide/s1/title", "Bonjour"),
        ("slide/s1/object/t1/text", "Lisez"),
        ("chrome/nextSlide", "En avant"),
    ] {
        set_translation(&mut c, "fr", id, Some(text)).unwrap();
    }
    for (slot, src) in [("pic/image", "a-fr.png"), ("voice/captions", "v-fr.vtt")] {
        let slot = format!("slide/s1/object/{slot}");
        set_language_file(&mut c, "fr", &slot, Some(src)).unwrap();
    }
    c.languages[0].off = off.iter().copied().collect();
    c
}

fn text_of(course: &Course) -> &str {
    match &course.scenes[0].slides[0].objects[0].kind {
        ObjectKind::Text { text, .. } => text,
        _ => panic!("text"),
    }
}

fn picture_of(course: &Course) -> &str {
    match &course.scenes[0].slides[0].objects[1].kind {
        ObjectKind::Image { src, .. } => src,
        _ => panic!("picture"),
    }
}

/// The sound's first captions, and its further ones as `language file`.
fn captions_of(course: &Course) -> (Option<&str>, Vec<String>) {
    let kind = &course.scenes[0].slides[0].objects[2].kind;
    let tracks = kind.caption_tracks().iter();
    (
        kind.captions(),
        tracks
            .map(|track| format!("{} {}", track.language, track.src))
            .collect(),
    )
}

fn set_tracks(course: &mut Course, tracks: serde_json::Value) {
    if let ObjectKind::Audio { caption_tracks, .. } =
        &mut course.scenes[0].slides[0].objects[2].kind
    {
        *caption_tracks = serde_json::from_value(tracks).unwrap();
    }
}

const CAPTIONS_ONLY: [LanguagePart; 3] = [
    LanguagePart::Slides,
    LanguagePart::Media,
    LanguagePart::Player,
];

#[test]
fn a_part_that_is_off_shows_the_main_language() {
    let c = french_without(&[LanguagePart::Slides, LanguagePart::Media]);
    let french = course_in_language(&c, "fr").unwrap();
    assert_eq!(text_of(&french), "Read");
    assert_eq!(picture_of(&french), "a.png");
    assert_eq!(french.slide("s1").unwrap().title, "Bonjour");
    assert_eq!(french.chrome_string("nextSlide"), "En avant");
    assert_eq!(captions_of(&french), (Some("v-fr.vtt"), vec![]));
    assert_eq!(french.language.as_deref(), Some("fr"));
    assert_eq!(french.picked_language(), "fr");
    assert_eq!(french.slides_language(), Some("en"));
    assert_eq!(french.captions_language(), Some("fr"));
    assert_eq!(french.first_error(), None);
}

#[test]
fn player_off_keeps_the_main_labels() {
    let c = french_without(&[LanguagePart::Player]);
    let french = course_in_language(&c, "fr").unwrap();
    assert_eq!(french.language.as_deref(), Some("en"));
    assert_eq!(french.picked_language(), "fr");
    assert_eq!(french.slides_language(), Some("fr"));
    assert_eq!(french.chrome_string("nextSlide"), "Onward");
    assert_eq!(french.slide("s1").unwrap().title, "Hello");
    assert_eq!(text_of(&french), "Lisez");
    assert_eq!(picture_of(&french), "a-fr.png");
}

#[test]
fn all_parts_on_resolves_as_before() {
    let french = course_in_language(&french_without(&[]), "fr").unwrap();
    assert!(french.shown.is_none());
    assert_eq!(french.picked_language(), "fr");
    assert_eq!(french.slides_language(), Some("fr"));
    assert_eq!(text_of(&french), "Lisez");
    // Which file a picture shows is no language of the course.
    let c = french_without(&[LanguagePart::Media]);
    assert!(course_in_language(&c, "fr").unwrap().shown.is_none());
}

#[test]
fn a_captions_only_language_is_a_caption_track_and_not_a_choice() {
    let mut c = french_without(&CAPTIONS_ONLY);
    c.languages[0].name = Some("Fran\u{e7}ais (sous-titres)".to_owned());
    c.languages.push(CourseLanguage::new("it"));
    c.languages[1].off = CAPTIONS_ONLY.into();
    assert_eq!(c.language_choices().len(), 1);
    assert!(!c.several_languages());
    assert_eq!(c.best_language(&["fr".to_owned()]), "en");
    assert!(c.course_language("fr").is_some());
    assert!(course_for_language_package(&c, "fr").is_none());

    let with_french = (Some("v.vtt"), vec!["fr v-fr.vtt".to_owned()]);
    let main = course_in_language(&c, "en").unwrap();
    assert_eq!(captions_of(&main), with_french);
    let track = &main.scenes[0].slides[0].objects[2].kind.caption_tracks()[0];
    assert_eq!(track.name, "Fran\u{e7}ais (sous-titres)");

    let mut twice = c.clone();
    apply_caption_parts(&mut twice);
    let once = twice.clone();
    apply_caption_parts(&mut twice);
    assert_eq!(twice, once);

    // A further language that is offered has it beside the main one.
    c.languages[1].off.clear();
    let italian = course_in_language(&c, "it").unwrap();
    let tracks = vec!["en v.vtt".to_owned(), "fr v-fr.vtt".to_owned()];
    assert_eq!(captions_of(&italian), (None, tracks));

    // The clip's own track in that language stays.
    set_tracks(&mut c, json!([{ "src": "own.vtt", "language": "FR" }]));
    let main = course_in_language(&c, "en").unwrap();
    assert_eq!(captions_of(&main).1, ["FR own.vtt"]);
}

#[test]
fn a_clip_never_gets_more_caption_tracks_than_it_may_have() {
    let mut c = french_without(&CAPTIONS_ONLY);
    let french = c.languages.remove(0);
    for i in 0..30 {
        let mut language = french.clone();
        language.tag = format!("fr-x{i}");
        c.languages.push(language);
    }
    let main = course_in_language(&c, "en").unwrap();
    assert_eq!(
        captions_of(&main).1.len(),
        coursecraft_course::MAX_CAPTION_TRACKS
    );
    assert_eq!(main.first_error(), None);
}

#[test]
fn captions_off_takes_the_track_away() {
    let mut c = french_without(&[LanguagePart::Captions]);
    set_tracks(
        &mut c,
        json!([{ "src": "f.vtt", "language": "fr" }, { "src": "d.vtt", "language": "de" }]),
    );
    let expected = (Some("v.vtt"), vec!["de d.vtt".to_owned()]);
    for tag in ["en", "fr"] {
        let shown = course_in_language(&c, tag).unwrap();
        assert_eq!(captions_of(&shown), expected, "{tag}");
        assert_eq!(shown.captions_language(), Some("en"));
    }
    keep_shown_only(&mut c);
    assert_eq!(captions_of(&c), expected);
    assert!(
        c.languages[0]
            .media
            .keys()
            .all(|slot| slot.ends_with("image"))
    );
}

#[test]
fn captions_of_an_own_recording_go_with_it() {
    let own = |off: &[LanguagePart]| {
        let mut c = french_without(off);
        let slot = "slide/s1/object/voice/audio";
        set_language_file(&mut c, "fr", slot, Some("v-fr.mp3")).unwrap();
        c
    };
    let main = (Some("v.vtt"), Vec::new());
    let french = course_in_language(&own(&[LanguagePart::Media]), "fr").unwrap();
    assert_eq!(captions_of(&french), main);
    let mut c = own(&CAPTIONS_ONLY);
    assert_eq!(captions_of(&course_in_language(&c, "en").unwrap()), main);
    keep_shown_only(&mut c);
    assert_eq!(captions_of(&c), main);
    assert!(c.languages.is_empty());

    // The recording goes from the package, and its captions with it: they
    // must not come back when the player resolves what is left.
    let mut c = own(&[LanguagePart::Media]);
    keep_shown_only(&mut c);
    assert!(c.languages[0].media.is_empty());
    assert_eq!(captions_of(&course_in_language(&c, "fr").unwrap()), main);

    let french = course_in_language(&own(&[]), "fr").unwrap();
    assert_eq!(captions_of(&french), (Some("v-fr.vtt"), vec![]));
}

#[test]
fn a_published_course_shows_the_same_in_every_language() {
    for off in [
        &[][..],
        &[LanguagePart::Slides],
        &[LanguagePart::Media],
        &[LanguagePart::Player],
        &[LanguagePart::Captions],
        &[LanguagePart::Slides, LanguagePart::Captions],
        &CAPTIONS_ONLY,
    ] {
        let mut c = french_without(off);
        let mut german = c.languages[0].clone();
        german.tag = "de".to_owned();
        german.off = CAPTIONS_ONLY.into();
        c.languages.push(german);
        c.languages.push(CourseLanguage::new("it"));
        let mut published = c.clone();
        keep_shown_only(&mut published);
        for (tag, _) in c.language_choices() {
            assert_eq!(
                course_in_language(&published, tag),
                course_in_language(&c, tag),
                "{off:?} in {tag}"
            );
        }
        let stored = published.languages.iter();
        assert!(
            stored
                .flat_map(|l| l.texts.keys().chain(l.media.keys()).map(move |id| (l, id)))
                .all(|(l, id)| l.translates(coursecraft_course::language_part(id)))
        );
        assert!(published.course_language("de").is_none());
    }
}

#[test]
fn captions_become_tracks_everywhere_and_a_copy_keeps_its_components_words() {
    let clip = |id: &str| {
        json!({
            "id": id, "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }, "description": "Said",
            "kind": { "type": "audio", "src": "v.mp3", "captions": "v.vtt" }
        })
    };
    let mut copy = clip("voice2");
    copy["group"] = json!("g1");
    let mut c = course(json!({
        "id": "s1", "title": "Hello", "master": "m", "objects": [copy],
        "layers": [{ "id": "more", "name": "More", "objects": [clip("over")] }],
        "component_copies": [{ "group": "g1", "component": "card", "parts": { "voice": "voice2" } }]
    }));
    c.components = serde_json::from_value(
        json!([{ "id": "card", "title": "Card", "objects": [clip("voice")] }]),
    )
    .unwrap();
    c.masters = serde_json::from_value(
        json!([{ "id": "m", "title": "Master", "objects": [clip("jingle")] }]),
    )
    .unwrap();
    let words = "component/card/object/voice/description";
    let own = "slide/s1/object/voice2/description";
    assert_eq!(translated_text_id(&c, own).as_deref(), Some(words));
    set_translation(&mut c, "it", words, Some("Detto")).unwrap();
    let mut french = CourseLanguage::new("fr");
    french.off = CAPTIONS_ONLY.into();
    c.languages.push(french);
    for slot in [
        "slide/s1/object/voice2",
        "slide/s1/object/over",
        "master/m/object/jingle",
    ] {
        set_language_file(&mut c, "fr", &format!("{slot}/captions"), Some("fr.vtt")).unwrap();
    }

    keep_shown_only(&mut c);
    let slide = &c.scenes[0].slides[0];
    for object in [
        &slide.objects[0],
        &slide.layers[0].objects[0],
        &c.masters[0].objects[0],
    ] {
        let tracks = object.kind.caption_tracks();
        assert_eq!(tracks.len(), 1, "{}", object.id);
        assert_eq!(tracks[0].src, "fr.vtt");
    }
    assert_eq!(c.languages[0].texts[own].text, "Detto");
    let italian = course_in_language(&c, "it").unwrap();
    let shown = &italian.scenes[0].slides[0].objects[0];
    assert_eq!(shown.description.as_deref(), Some("Detto"));
}

#[test]
fn the_translated_label_of_the_list_of_languages_is_published() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let id = "chrome/courseLanguage";
    set_translation(&mut c, "it", id, Some("Scegli la lingua")).unwrap();
    keep_shown_only(&mut c);
    assert!(c.languages[0].texts.contains_key(id));
    let italian = course_in_language(&c, "it").unwrap();
    assert_eq!(italian.chrome_string("courseLanguage"), "Scegli la lingua");
}

/// One slide with a text, a picture and a narrated clip with captions.
fn mixed() -> Course {
    let frame = json!({ "x": 0, "y": 0, "w": 100, "h": 40 });
    course(json!({
        "id": "s1",
        "title": "Hello",
        "notes": "Say hello",
        "objects": [
            { "id": "t", "frame": frame, "kind": { "type": "text", "text": "Words" } },
            { "id": "i", "frame": frame,
              "kind": { "type": "image", "src": "images/a.png", "alt": "A picture" } },
            { "id": "a", "frame": frame,
              "kind": { "type": "audio", "src": "audio/a.mp3", "captions": "captions/a.vtt" } },
        ],
    }))
}

fn file(src: &str) -> LanguageFile {
    LanguageFile {
        source: None,
        src: src.to_owned(),
    }
}

fn text_ids(c: &Course) -> Vec<String> {
    language_texts(c, "it")
        .unwrap()
        .into_iter()
        .map(|text| text.id)
        .collect()
}

#[test]
fn a_part_that_is_off_is_not_work_to_do() {
    let mut c = mixed();
    set_translation(&mut c, "it", "slide/s1/object/t/text", Some("Parole")).unwrap();
    set_translation(&mut c, "it", "slide/s1/title", Some("Ciao")).unwrap();
    let all = language_status(&c, "it").unwrap();
    c.languages[0].off = [LanguagePart::Slides].into();

    let ids = text_ids(&c);
    assert!(!ids.iter().any(|id| id.contains("/object/")), "{ids:?}");
    assert!(ids.contains(&"slide/s1/title".to_owned()), "{ids:?}");
    let status = language_status(&c, "it").unwrap();
    assert!(status.texts < all.texts);
    assert_eq!((status.translated, status.texts), (1, ids.len()));
    assert_eq!(status.missing, ids.len() - 1);
    assert!(status.unused.is_empty(), "{:?}", status.unused);
    assert!(!status.parts.contains_key(&LanguagePart::Slides));
}

#[test]
fn files_of_a_part_that_is_off_are_not_listed() {
    let mut c = mixed();
    let slots = |c: &Course| -> Vec<String> {
        language_media(c, "it")
            .unwrap()
            .into_iter()
            .map(|file| file.slot)
            .collect()
    };
    c.languages[0]
        .media
        .insert("slide/s1/object/i/image".to_owned(), file("images/it.png"));
    c.languages[0].off = [LanguagePart::Media].into();
    assert_eq!(slots(&c), ["slide/s1/object/a/captions"]);
    let status = language_status(&c, "it").unwrap();
    assert_eq!(status.files, 0);
    assert!(status.unused.is_empty(), "{:?}", status.unused);

    // Captions made for a recording of the language's own are not used while
    // that recording is not.
    c.languages[0]
        .media
        .insert("slide/s1/object/a/audio".to_owned(), file("audio/it.mp3"));
    assert!(slots(&c).is_empty());
}

#[test]
fn each_part_that_is_on_says_how_far_it_is() {
    let mut c = mixed();
    set_translation(&mut c, "it", "slide/s1/object/t/text", Some("Parole")).unwrap();
    c.languages[0]
        .media
        .insert("slide/s1/object/i/image".to_owned(), file("images/it.png"));
    c.languages[0].off = [LanguagePart::Player].into();
    let status = language_status(&c, "it").unwrap();
    let of = |part| status.parts[&part];
    assert!(!status.parts.contains_key(&LanguagePart::Player));
    // The text and the picture's description; a file counts only when set.
    assert_eq!(of(LanguagePart::Slides), PartStatus { total: 2, done: 1 });
    assert_eq!(of(LanguagePart::Media), PartStatus { total: 1, done: 1 });
    // The notes, without a captions file.
    assert_eq!(of(LanguagePart::Captions), PartStatus { total: 1, done: 0 });
}

#[test]
fn an_export_leaves_out_what_is_off() {
    use crate::translation::{TranslationFormat, export_translation};
    let mut c = mixed();
    set_translation(&mut c, "it", "slide/s1/object/t/text", Some("Parole")).unwrap();
    c.languages[0].off = [LanguagePart::Slides].into();
    for format in [
        TranslationFormat::Xliff12,
        TranslationFormat::Xliff2,
        TranslationFormat::Csv,
    ] {
        let out = export_translation(&c, "it", format).unwrap();
        assert!(!out.contains("/object/"), "{format:?}: {out}");
        assert!(out.contains("slide/s1/title"), "{format:?}: {out}");
        let other = export_translation(&c, "de", format).unwrap();
        assert!(other.contains("slide/s1/object/t/text"), "{format:?}");
    }
    // What the AI is asked to translate, and the file it is applied from.
    let asked = translation_units(&c, "it");
    assert!(!asked.iter().any(|unit| unit.id.contains("/object/")));
    let filled = crate::xliff::fill_xliff(&c, "it", &Default::default()).unwrap();
    assert!(!filled.contains("/object/"), "{filled}");
}

#[test]
fn an_import_for_a_part_that_is_off_is_kept() {
    let mut c = mixed();
    let xliff = crate::xliff::export_xliff(&c, "it")
        .unwrap()
        .replace("Words</source>", "Words</source><target>Parole</target>");
    c.languages[0].off = [LanguagePart::Slides].into();
    let report = import_language(&mut c, "it", &parse_xliff(xliff.as_bytes()).unwrap()).unwrap();
    assert_eq!(report.applied, 1);
    let id = "slide/s1/object/t/text";
    assert_eq!(c.languages[0].texts[id].text, "Parole");
    let shown = serde_json::to_string(&course_in_language(&c, "it").unwrap()).unwrap();
    assert!(!shown.contains("Parole"), "{shown}");
}

#[test]
fn a_file_that_is_out_of_date_is_not_done() {
    let mut c = mixed();
    let replaced = LanguageFile {
        source: Some("images/old.png".to_owned()),
        src: "images/it.png".to_owned(),
    };
    c.languages[0]
        .media
        .insert("slide/s1/object/i/image".to_owned(), replaced);
    let status = language_status(&c, "it").unwrap();
    assert_eq!((status.files, status.files_out_of_date), (1, 1));
    assert_eq!(
        status.parts[&LanguagePart::Media],
        PartStatus { total: 1, done: 0 }
    );
}

/// A sound with `clip`'s caption fields, Italian with every part, and French
/// with only captions and a file for the sound.
fn captioned(clip: serde_json::Value) -> Course {
    let mut kind = json!({ "type": "audio", "src": "voice.mp3" });
    for (key, value) in clip.as_object().unwrap() {
        kind[key] = value.clone();
    }
    let mut c = course(json!({ "id": "s1", "title": "Hello", "objects": [
        { "id": "a", "frame": { "x": 0, "y": 0, "w": 40, "h": 40 }, "kind": kind }
    ] }));
    let mut french = CourseLanguage::new("fr");
    french.off = [
        LanguagePart::Slides,
        LanguagePart::Media,
        LanguagePart::Player,
    ]
    .into();
    french
        .media
        .insert("slide/s1/object/a/captions".to_owned(), file("fr.vtt"));
    c.languages.push(french);
    c
}

/// What a video or a document in `tag` shows, and the tracks it holds.
fn in_file(c: &Course, tag: &str) -> (Option<String>, Vec<String>) {
    let out = course_for_language_file(c, tag).unwrap();
    let (object, _) = out.slide("s1").unwrap().object("a").unwrap();
    let tracks = object.kind.caption_tracks();
    (
        object.kind.captions_in(None).map(str::to_owned),
        tracks.iter().map(|track| track.language.clone()).collect(),
    )
}

#[test]
fn a_file_shows_the_main_captions_while_its_language_has_none() {
    let c = captioned(json!({
        "captions": "en.vtt",
        "caption_tracks": [{ "src": "de.vtt", "language": "de" }],
    }));
    let (shown, tracks) = in_file(&c, "it");
    assert_eq!(shown.as_deref(), Some("en.vtt"));
    assert!(!tracks.contains(&"fr".to_owned()), "{tracks:?}");
}

#[test]
fn a_file_of_a_course_in_one_language_takes_the_first_track() {
    let mut c = captioned(json!({ "caption_tracks": [{ "src": "de.vtt", "language": "de" }] }));
    c.languages.clear();
    let (shown, tracks) = in_file(&c, "en");
    assert_eq!(shown.as_deref(), Some("de.vtt"));
    assert_eq!(tracks, ["de"]);
}

#[test]
fn a_file_gets_no_track_from_a_language_with_only_captions() {
    let mut c = captioned(json!({}));
    for tag in ["en", "it"] {
        assert_eq!(in_file(&c, tag), (None, Vec::new()), "{tag}");
    }
    keep_shown_only(&mut c);
    let (object, _) = c.slide("s1").unwrap().object("a").unwrap();
    assert_eq!(object.kind.caption_tracks()[0].src, "fr.vtt");
}

#[test]
fn a_file_loses_the_tracks_of_a_language_with_captions_off() {
    let mut c = captioned(json!({
        "captions": "en.vtt",
        "caption_tracks": [{ "src": "it.vtt", "language": "it" }],
    }));
    c.languages[0].off = [LanguagePart::Captions].into();
    for tag in ["en", "it"] {
        let (shown, tracks) = in_file(&c, tag);
        assert_eq!(shown.as_deref(), Some("en.vtt"), "{tag}");
        assert!(!tracks.contains(&"it".to_owned()), "{tag}: {tracks:?}");
    }
}

#[test]
fn the_label_of_the_list_of_languages_is_kept_with_only_captions() {
    let mut c = course(json!({ "id": "s1", "title": "Hello" }));
    let id = "chrome/courseLanguage";
    set_translation(&mut c, "it", id, Some("Scegli la lingua")).unwrap();
    assert!(remove_unused(&mut c).is_empty());
    c.languages[0].off = CAPTIONS_ONLY.into();
    assert!(language_status(&c, "it").unwrap().unused.is_empty());
    assert!(remove_unused(&mut c).is_empty());
    assert_eq!(c.languages[0].texts[id].text, "Scegli la lingua");
}

#[test]
fn a_translation_file_names_the_language_the_slides_are_in() {
    let one = |off: &[LanguagePart]| course_for_language_package(&french_without(off), "fr");
    let player_off = one(&[LanguagePart::Player]).unwrap();
    assert_eq!(player_off.language.as_deref(), Some("en"));
    let none = std::collections::BTreeMap::new();
    for (course, source) in [
        (&player_off, "fr"),
        (&one(&[]).unwrap(), "fr"),
        (&french_without(&[LanguagePart::Player]), "en"),
    ] {
        let named = format!("source-language=\"{source}\"");
        let file = crate::xliff::export_xliff(course, "de").unwrap();
        assert!(file.contains(&named), "{file}");
        let file = crate::xliff::fill_xliff(course, "de", &none).unwrap();
        assert!(file.contains(&named), "{file}");
        let file = crate::xliff2::export_xliff2(course, "de").unwrap();
        assert!(file.contains(&format!("srcLang=\"{source}\"")), "{file}");
    }
}

fn chart_object(id: &str) -> serde_json::Value {
    json!({
        "id": id, "description": "One bar",
        "frame": { "x": 0, "y": 0, "w": 320, "h": 180 },
        "kind": {
            "type": "chart", "chart_kind": "bar", "title": "Weight", "suffix": " lb",
            "category_axis_title": "Town", "categories": ["North"],
            "series": [{ "name": "Now", "values": [1], "color": "#2F6FEB" }]
        }
    })
}

#[test]
fn a_chart_reads_in_the_language_shown() {
    let mut c = course(json!({ "id": "s1", "title": "Hello", "objects": [chart_object("chart")] }));
    let at = |field: &str| format!("slide/s1/object/chart/{field}");
    for (field, text) in [
        ("title", "Peso"),
        ("suffix", " kg"),
        ("category_axis_title", "Città"),
        ("categories/0", "Nord"),
        ("series/0/name", "Ora"),
        ("description", "Una barra"),
    ] {
        assert_eq!(
            coursecraft_course::language_part(&at(field)),
            LanguagePart::Slides
        );
        set_translation(&mut c, "it", &at(field), Some(text)).unwrap();
    }
    let italian = course_in_language(&c, "it").unwrap();
    let object = &italian.scenes[0].slides[0].objects[0];
    let kind = serde_json::to_value(&object.kind).unwrap();
    assert_eq!(kind["title"], "Peso");
    assert_eq!(kind["suffix"], " kg");
    assert_eq!(kind["category_axis_title"], "Città");
    assert_eq!(kind["categories"][0], "Nord");
    assert_eq!(kind["series"][0]["name"], "Ora");
    assert_eq!(object.description.as_deref(), Some("Una barra"));

    // Without the texts on slides, the chart stays in the main language.
    c.languages[0].off = [LanguagePart::Slides].into();
    let italian = course_in_language(&c, "it").unwrap();
    assert_eq!(
        italian.scenes[0].slides[0].objects[0].kind,
        c.scenes[0].slides[0].objects[0].kind
    );
}

/// A word a chart may not hold would make the course in that language invalid.
#[test]
fn a_chart_translation_past_the_limits_is_refused_and_never_shown() {
    let mut c = course(json!({ "id": "s1", "title": "Hello", "objects": [chart_object("chart")] }));
    c.components = serde_json::from_value(
        json!([{ "id": "card", "title": "Card", "objects": [chart_object("inner")] }]),
    )
    .unwrap();
    let suffix = "slide/s1/object/chart/suffix";
    let inner = "component/card/object/inner/title";
    for (id, text) in [(suffix, " kilograms"), (inner, &*"x".repeat(300))] {
        let refused = set_translation(&mut c, "it", id, Some(text));
        assert!(matches!(refused, Err(LanguageError::TooLong(_))), "{id}");
    }

    let xliff = crate::xliff::export_xliff(&c, "it").unwrap();
    let xliff = xliff.replace(
        " lb</source>",
        " lb</source><target xml:space=\"preserve\"> kilograms</target>",
    );
    let doc = parse_xliff(xliff.as_bytes()).unwrap();
    let report = import_language(&mut c, "it", &doc).unwrap();
    assert!(
        report.too_long.iter().any(|id| id == suffix),
        "{:?}",
        report.too_long
    );

    // One that is in the file all the same shows the main text.
    let stored = Translation {
        source: " lb".to_owned(),
        text: " kilograms".to_owned(),
    };
    c.languages[0].texts.insert(suffix.to_owned(), stored);
    let italian = course_in_language(&c, "it").unwrap();
    assert_eq!(italian.first_error(), None);
    let state = |id: &str| {
        let texts = language_texts(&c, "it").unwrap();
        texts.into_iter().find(|text| text.id == id).unwrap().state
    };
    assert_eq!(state(suffix), TextState::Broken);
}

#[test]
fn pictures_in_a_states_extra_items_change_with_the_language() {
    let picture = json!({ "type": "picture", "src": "tile.png" });
    let at = json!({ "x": 0, "y": 0, "w": 20, "h": 20 });
    let mut c = course(json!({
        "id": "s", "title": "S", "objects": [{
            "id": "o", "kind": { "type": "text", "text": "Hi" }, "frame": at,
            "states": [{ "name": "hover", "extras": [
                { "id": "a", "frame": at, "kind": { "type": "image", "src": "badge.png" } },
                { "id": "b", "frame": at, "kind": { "type": "shape", "shape": "rectangle",
                    "fill": "#FFFFFF", "fill_style": picture } },
                { "id": "c", "frame": at, "kind": { "type": "path",
                    "points": [{ "x": 0, "y": 0 }, { "x": 10, "y": 0 }, { "x": 10, "y": 10 }],
                    "closed": true, "fill_style": picture, "outline": { "color": "#000000", "width": 1 } } }
            ] }]
        }]
    }));
    c.languages.push(CourseLanguage::new("fr"));
    let prefix = "slide/s/object/o/state/hover/extra";
    for slot in ["a/image", "b/fill", "c/fill"] {
        set_language_file(&mut c, "fr", &format!("{prefix}/{slot}"), Some("fr.png")).unwrap();
    }
    let french = serde_json::to_string(&course_in_language(&c, "fr").unwrap().scenes).unwrap();
    assert!(
        !french.contains("badge.png") && !french.contains("tile.png"),
        "{french}"
    );
    assert_eq!(french.matches("fr.png").count(), 3, "{french}");
}
