//! Courses in several languages as packages.

use super::player_label_tests::{OneFont, font_covering};
use super::transcode_tests::{
    KeptBytes, audio_with, build_with, file, ladder_wav, media_of, noisy_png, packaged_course,
    with_output,
};
use super::*;
use coursecraft_codecs::Preset;
use coursecraft_course::{CourseLanguage, LanguageFile, LanguagePart, Translation};
use std::collections::BTreeSet;

fn translation(source: &str, text: &str) -> Translation {
    Translation {
        source: source.into(),
        text: text.into(),
    }
}

fn language_file(source: &str, src: &str) -> LanguageFile {
    LanguageFile {
        source: Some(source.into()),
        src: src.into(),
    }
}

fn package_file(files: &[PackageFile], name: &str) -> String {
    let bytes = &file(files, &format!("media/{name}"))
        .unwrap_or_else(|| panic!("{name} ships"))
        .bytes;
    String::from_utf8(bytes.to_vec()).expect("text")
}

#[test]
fn a_package_keeps_only_the_translations_it_shows() {
    let mut course = crate::tests::minimal_course("Course");
    let mut italian = CourseLanguage::new("it");
    italian
        .texts
        .insert("slide/slide1/title".into(), translation("Slide 1", "Uno"));
    italian
        .texts
        .insert("slide/gone/title".into(), translation("Gone", "Via"));
    italian
        .texts
        .insert("course/title".into(), translation("Old name", "Vecchio"));
    course.languages.push(italian);
    let files = build_with(&course, &media_of(&[]), None).expect("builds");
    let packaged = packaged_course(&files);
    let texts: Vec<&String> = packaged.languages[0].texts.keys().collect();
    assert_eq!(texts, ["slide/slide1/title"]);
}

#[test]
fn each_language_can_be_a_package_of_its_own_with_its_own_course_id() {
    let mut course = crate::tests::minimal_course("Course");
    let mut italian = CourseLanguage::new("it");
    italian
        .texts
        .insert("slide/slide1/title".into(), translation("Slide 1", "Uno"));
    course.languages.push(italian);
    let packages = language_packages(&course);
    let tags: Vec<&str> = packages.iter().map(|p| p.tag.as_str()).collect();
    assert_eq!(tags, ["en", "it"]);
    assert_eq!(packages[1].name, "Italiano");
    assert_eq!(packages[0].course.id, course.id);
    assert_eq!(packages[1].course.id, format!("{}-it", course.id));
    assert_eq!(packages[1].course.scenes[0].slides[0].id, "slide1");
    assert_eq!(packages[1].course.language.as_deref(), Some("it"));
    assert_eq!(packages[1].course.scenes[0].slides[0].title, "Uno");
    assert!(packages.iter().all(|p| p.course.languages.is_empty()));
    course.languages.clear();
    assert_eq!(language_packages(&course).len(), 1);
}

#[test]
fn a_picture_of_a_language_is_encoded_and_renamed_with_the_others() {
    let mut course = crate::tests::minimal_course("Course");
    course.scenes[0].slides[0].objects.push(
        serde_json::from_value(serde_json::json!({
            "id": "p1",
            "kind": { "type": "image", "src": "sign.png", "alt": "Sign" },
            "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
            "timing": { "start_ms": 0 }
        }))
        .expect("object"),
    );
    let slot = "slide/slide1/object/p1/image";
    let mut italian = CourseLanguage::new("it");
    italian
        .media
        .insert(slot.into(), language_file("sign.png", "sign-it.png"));
    let mut french = CourseLanguage::new("fr");
    french
        .media
        .insert(slot.into(), language_file("older.png", "sign-fr.png"));
    course.languages = vec![italian, french];
    with_output(&mut course, Some(OutputQuality::preset(Preset::Light)));
    let media = media_of(&[("sign.png", noisy_png()), ("sign-it.png", noisy_png())]);
    let files = build_with(&course, &media, None).expect("an out-of-date file is not needed");
    let packaged = packaged_course(&files);
    let shown = &packaged.languages[0].media[slot];
    assert_eq!(shown.source, None);
    assert!(file(&files, &format!("media/{}", shown.src)).is_some());
    assert!(packaged.languages[1].media.is_empty());
}

#[test]
fn captions_of_a_language_follow_the_parts_removed_from_the_clip() {
    let cues = |text: &str| format!("WEBVTT\n\n00:02.500 --> 00:03.000\n{text}\n").into_bytes();
    let mut course = crate::tests::minimal_course("Course");
    course.scenes[0].slides[0].objects.push(audio_with(
        "a1",
        "voice.wav",
        serde_json::json!({
            "captions": "cap.vtt",
            "cuts": [{ "start_ms": 1000, "end_ms": 2000 }]
        }),
    ));
    let captions = "slide/slide1/object/a1/captions";
    let mut italian = CourseLanguage::new("it");
    italian
        .media
        .insert(captions.into(), language_file("cap.vtt", "it.vtt"));
    // French has its own clip, which plays whole.
    let mut french = CourseLanguage::new("fr");
    french
        .media
        .insert(captions.into(), language_file("cap.vtt", "fr.vtt"));
    french.media.insert(
        "slide/slide1/object/a1/audio".into(),
        language_file("voice.wav", "voice-fr.wav"),
    );
    course.languages = vec![italian, french];
    with_output(&mut course, Some(OutputQuality::preset(Preset::Original)));
    let media = media_of(&[
        ("voice.wav", ladder_wav()),
        ("voice-fr.wav", ladder_wav()),
        ("cap.vtt", cues("After")),
        ("it.vtt", cues("Dopo")),
        ("fr.vtt", cues("Suite")),
    ]);
    let files = build_with(&course, &media, Some(&KeptBytes)).expect("builds");
    let packaged = packaged_course(&files);
    let src = |language: usize| packaged.languages[language].media[captions].src.as_str();
    let italian = package_file(&files, src(0));
    assert!(
        italian.contains("00:01.500 --> 00:02.000\nDopo"),
        "{italian}"
    );
    assert!(file(&files, "media/it.vtt").is_none());
    let french = package_file(&files, src(1));
    assert!(
        french.contains("00:02.500 --> 00:03.000\nSuite"),
        "{french}"
    );
}

/// The characters of the built-in labels in `tag` no bundled font draws.
fn label_chars(tag: &str) -> BTreeSet<char> {
    coursecraft_course::CHROME_STRINGS
        .iter()
        .filter_map(|(key, _)| coursecraft_course::player_label(Some(tag), key))
        .flat_map(str::chars)
        .filter(|&ch| !coursecraft_media::text_metrics::bundled_fonts_can_draw(ch))
        .collect()
}

fn covered_by(result: &AutoEmbedResult, text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    result.fallback_files.iter().any(|(_, bytes)| {
        coursecraft_media::font_covers_chars(bytes, 0, &chars)
            .into_iter()
            .all(|ok| ok)
    })
}

#[test]
fn a_package_draws_the_texts_and_labels_of_every_language() {
    let mut course = crate::tests::minimal_course("Course");
    let mut japanese = CourseLanguage::new("ja");
    japanese
        .texts
        .insert("slide/slide1/title".into(), translation("Slide 1", "火曜"));
    course.languages.push(japanese);
    let mut chars = label_chars("ja");
    chars.extend("火曜日本語".chars());
    let provider = OneFont(Arc::from(font_covering(&chars)));
    let result = auto_embed_fonts(&course, Some(&provider));
    assert!(!result.course.languages[0].english_labels);
    assert!(covered_by(&result, "日本語"), "the language's name");
    assert!(covered_by(&result, "火曜"), "a translated title");
    let labels: String = label_chars("ja").into_iter().collect();
    assert!(covered_by(&result, &labels));
}

#[test]
fn each_language_has_its_labels_in_english_only_when_its_own_are_not_drawn() {
    let mut course = crate::tests::minimal_course("Course");
    course.languages = vec![CourseLanguage::new("ja"), CourseLanguage::new("ko")];
    let mut chars = label_chars("ja");
    chars.extend("日本語한국어".chars());
    let provider = OneFont(Arc::from(font_covering(&chars)));
    let result = auto_embed_fonts(&course, Some(&provider));
    assert!(!result.course.player.english_labels);
    assert!(!result.course.languages[0].english_labels);
    assert!(result.course.languages[1].english_labels);
    let uncovered: Vec<&FontWarning> = result
        .warning_details
        .iter()
        .filter(|w| matches!(w, FontWarning::UncoveredLabels(_)))
        .collect();
    assert_eq!(uncovered, [&FontWarning::UncoveredLabels("ko".into())]);
    let labels: String = label_chars("ja").into_iter().collect();
    assert!(covered_by(&result, &labels), "the others keep their glyphs");
}

#[test]
fn a_package_draws_the_title_glossary_and_resources_of_every_language() {
    let mut course = crate::tests::minimal_course("Course");
    course.glossary.push(coursecraft_course::GlossaryEntry {
        id: "g1".into(),
        term: "Term".into(),
        definition: "Meaning".into(),
    });
    course.resources.push(coursecraft_course::Resource {
        id: "r1".into(),
        title: "Site".into(),
        target: coursecraft_course::ResourceTarget::Url {
            url: "https://example.com".into(),
        },
    });
    let mut japanese = CourseLanguage::new("ja");
    let texts = [
        ("course/title", "Course", "鯨"),
        ("glossary/g1/term", "Term", "鷹"),
        ("glossary/g1/definition", "Meaning", "鰯"),
        ("resource/r1/title", "Site", "鯖"),
    ];
    for (id, source, text) in texts {
        japanese.texts.insert(id.into(), translation(source, text));
    }
    course.languages.push(japanese);
    let mut chars = label_chars("ja");
    chars.extend("日本語鯨鷹鰯鯖".chars());
    let provider = OneFont(Arc::from(font_covering(&chars)));
    let result = auto_embed_fonts(&course, Some(&provider));
    for (id, _, text) in texts {
        assert!(covered_by(&result, text), "{id}");
    }
}

#[test]
fn the_players_font_is_kept_whole() {
    let mut course = coursecraft_course::Course::from_json(
        &serde_json::json!({
            "schema_version": 1, "id": "c", "title": "T",
            "scenes": [{ "id": "sc", "title": "S", "slides": [
                { "id": "s1", "title": "One", "duration_ms": 5000 }
            ] }]
        })
        .to_string(),
    )
    .expect("course");
    let chars = |course: &coursecraft_course::Course| {
        super::author_face_chars(course, "Example Sans", &[], &[])
    };
    assert!(chars(&course).is_some(), "nothing draws with it");
    course.theme.player.font = Some("example sans".to_owned());
    assert!(chars(&course).is_none(), "names and notes can be anything");
}

const CAPTIONS_ONLY: [LanguagePart; 3] = [
    LanguagePart::Slides,
    LanguagePart::Media,
    LanguagePart::Player,
];

/// A sound with a removed part, English captions, and French ones in a
/// language that translates nothing else.
fn course_with_french_captions() -> Course {
    let mut course = crate::tests::minimal_course("Course");
    course.scenes[0].slides[0].objects.push(audio_with(
        "a1",
        "voice.wav",
        serde_json::json!({
            "captions": "cap.vtt",
            "cuts": [{ "start_ms": 1000, "end_ms": 2000 }]
        }),
    ));
    let mut french = CourseLanguage::new("fr");
    french.off = CAPTIONS_ONLY.into();
    french.media.insert(
        "slide/slide1/object/a1/captions".into(),
        language_file("cap.vtt", "fr.vtt"),
    );
    french
        .texts
        .insert("slide/slide1/title".into(), translation("Slide 1", "Un"));
    course.languages.push(french);
    course
}

#[test]
fn a_captions_only_language_has_no_package_and_is_in_every_other() {
    let mut course = course_with_french_captions();
    let tags = |course: &Course| -> Vec<String> {
        let packages = language_packages(course);
        assert!(packages.iter().all(|package| {
            let object = &package.course.scenes[0].slides[0].objects;
            let tracks = object.last().expect("sound").kind.caption_tracks();
            tracks.iter().any(|track| track.src == "fr.vtt")
        }));
        packages.into_iter().map(|package| package.tag).collect()
    };
    assert_eq!(tags(&course), ["en"]);

    let cues = |text: &str| format!("WEBVTT\n\n00:02.500 --> 00:03.000\n{text}\n").into_bytes();
    with_output(&mut course, Some(OutputQuality::preset(Preset::Original)));
    let media = media_of(&[
        ("voice.wav", ladder_wav()),
        ("cap.vtt", cues("After")),
        ("fr.vtt", cues("Suite")),
    ]);
    let files = build_with(&course, &media, Some(&KeptBytes)).expect("builds");
    let packaged = packaged_course(&files);
    assert!(packaged.languages.is_empty());
    let sound = packaged.scenes[0].slides[0].objects.last().expect("sound");
    let track = &sound.kind.caption_tracks()[0];
    assert_eq!(track.language, "fr");
    let french = package_file(&files, &track.src);
    assert!(
        french.contains("00:01.500 --> 00:02.000\nSuite"),
        "{french}"
    );

    course.languages.push(CourseLanguage::new("it"));
    assert_eq!(tags(&course), ["en", "it"]);
}

#[test]
fn a_package_holds_nothing_of_a_part_that_is_off() {
    let mut course = crate::tests::minimal_course("Course");
    course.scenes[0].slides[0].objects.push(audio_with(
        "a1",
        "voice.wav",
        serde_json::json!({ "captions": "cap.vtt" }),
    ));
    let mut french = CourseLanguage::new("fr");
    french.off = [LanguagePart::Media, LanguagePart::Player].into();
    french
        .texts
        .insert("slide/slide1/title".into(), translation("Slide 1", "Un"));
    for (kind, source, src) in [
        ("audio", "voice.wav", "voice-fr.wav"),
        ("captions", "cap.vtt", "fr.vtt"),
    ] {
        french.media.insert(
            format!("slide/slide1/object/a1/{kind}"),
            language_file(source, src),
        );
    }
    course.languages.push(french);
    let cues = b"WEBVTT\n\n00:00.500 --> 00:01.000\nWords\n".to_vec();
    let media = media_of(&[
        ("voice.wav", ladder_wav()),
        ("voice-fr.wav", ladder_wav()),
        ("cap.vtt", cues.clone()),
        ("fr.vtt", cues),
    ]);
    let files = build_with(&course, &media, None).expect("builds");
    let packaged = packaged_course(&files);
    assert!(packaged.languages[0].texts.is_empty());
    assert!(packaged.languages[0].media.is_empty());
    assert!(file(&files, "media/voice-fr.wav").is_none());
    assert!(file(&files, "media/fr.vtt").is_none());
}

#[test]
fn labels_are_judged_only_for_the_languages_that_have_them() {
    let mut course = crate::tests::minimal_course("Course");
    let mut japanese = CourseLanguage::new("ja");
    japanese.off = [LanguagePart::Player].into();
    let mut thai = CourseLanguage::new("th");
    thai.off = CAPTIONS_ONLY.into();
    course.languages = vec![japanese, thai, CourseLanguage::new("ko")];
    let mut chars: BTreeSet<char> = "\u{65e5}\u{672c}\u{8a9e}".chars().collect();
    chars.extend("\u{e44}\u{e17}\u{e22}".chars());
    let provider = OneFont(Arc::from(font_covering(&chars)));
    let result = auto_embed_fonts(&course, Some(&provider));
    let english: Vec<bool> = result
        .course
        .languages
        .iter()
        .map(|language| language.english_labels)
        .collect();
    assert_eq!(english, [false, false, true]);
    assert!(!result.course.player.english_labels);
    let thai = coursecraft_course::language_own_name("th").expect("name");
    assert!(covered_by(&result, thai), "the captions menu names it");
}
