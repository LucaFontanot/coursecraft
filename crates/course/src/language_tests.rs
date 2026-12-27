//! Several languages in one course: model, bounds, names and media slots.

use serde_json::json;

use crate::*;

fn course(extra: serde_json::Value) -> Course {
    let mut value = json!({
        "schema_version": SCHEMA_VERSION, "id": "c", "title": "Course", "language": "en",
        "scenes": [{"id": "sc", "title": "Scene", "slides": [{
            "id": "s1", "title": "One", "objects": [
                {"id": "pic", "name": "Picture", "frame": {"x": 0, "y": 0, "w": 50, "h": 50},
                 "kind": {"type": "image", "src": "a.png", "alt": "A"}},
                {"id": "clip", "name": "Video", "frame": {"x": 0, "y": 0, "w": 50, "h": 50},
                 "kind": {"type": "video", "src": "v.mp4",
                          "trim": {"start_ms": 1000, "end_ms": 9000},
                          "cues": [{"id": "q1", "at_ms": 3000.0, "name": "Cue"}]}}
            ]
        }]}]
    });
    if let (Some(into), Some(from)) = (value.as_object_mut(), extra.as_object()) {
        into.extend(from.clone());
    }
    Course::from_json(&value.to_string()).unwrap()
}

fn errors(course: &Course) -> Vec<String> {
    course
        .validate()
        .into_iter()
        .filter(|issue| issue.severity == Severity::Error)
        .map(|issue| format!("{} {}", issue.path, issue.message))
        .collect()
}

#[test]
fn a_course_in_one_language_saves_without_the_field() {
    let one = course(json!({}));
    assert!(one.languages.is_empty());
    assert!(!one.to_json().unwrap().contains("languages"));
    assert_eq!(one.language_choices(), vec![("en", "English")]);
}

#[test]
fn a_language_round_trips() {
    let two = course(json!({"languages": [{
        "tag": "it",
        "texts": {"course/title": {"source": "Course", "text": "Corso"}},
        "media": {"slide/s1/object/pic/image": {"source": "a.png", "src": "a-it.png"}}
    }]}));
    assert_eq!(errors(&two), Vec::<String>::new());
    let again = Course::from_json(&two.to_json().unwrap()).unwrap();
    assert_eq!(again, two);
    assert_eq!(
        two.language_choices(),
        vec![("en", "English"), ("it", "Italiano")]
    );
}

#[test]
fn tags_must_be_valid_and_different() {
    let bad = course(
        json!({"languages": [{"tag": "../x"}, {"tag": "EN"}, {"tag": "it"}, {"tag": "IT"}]}),
    );
    let found = errors(&bad);
    for path in ["/languages/0/tag", "/languages/1/tag", "/languages/3/tag"] {
        assert!(
            found.iter().any(|e| e.starts_with(path)),
            "{path}: {found:?}"
        );
    }
    assert!(!found.iter().any(|e| e.starts_with("/languages/2")));
}

#[test]
fn bounds_and_file_names_are_checked() {
    let mut many = course(json!({}));
    many.languages = (0..=MAX_COURSE_LANGUAGES)
        .map(|i| CourseLanguage::new(format!("it-x{i}")))
        .collect();
    assert_eq!(errors(&many).len(), 1);

    let unsafe_file = course(json!({"languages": [{"tag": "it", "media": {
        "slide/s1/object/pic/image": {"src": "../../secret"},
        "nonsense": {"src": "a.png"}
    }}]}));
    assert_eq!(errors(&unsafe_file).len(), 2);

    let mut long = course(json!({"languages": [{"tag": "it"}]}));
    long.languages[0].texts.insert(
        "course/title".into(),
        Translation {
            source: "Course".into(),
            text: "x".repeat(MAX_TRANSLATION_BYTES + 1),
        },
    );
    assert_eq!(errors(&long).len(), 1);
}

#[test]
fn a_language_must_translate_something() {
    let none = course(json!({"languages": [
        {"tag": "it", "off": ["slides", "media", "player", "captions"]},
        {"tag": "fr", "off": ["slides", "media", "player"]}
    ]}));
    let found = errors(&none);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("/languages/0/off"), "{found:?}");
}

#[test]
fn a_course_shown_in_one_language_has_no_further_ones() {
    let shown = json!({"tag": "fr", "slides": "en", "captions": "fr"});
    let one = course(json!({"language": "fr", "shown": shown}));
    assert_eq!(errors(&one), Vec::<String>::new());
    assert_eq!(one.slides_language(), Some("en"));
    let several = course(json!({"shown": shown, "languages": [{"tag": "it"}]}));
    let found = errors(&several);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].starts_with("/shown"), "{found:?}");
    let bad = json!({"tag": "../x", "slides": "en", "captions": "fr"});
    assert_eq!(errors(&course(json!({"shown": bad}))).len(), 1);
    assert!(!course(json!({})).to_json().unwrap().contains("shown"));
}

#[test]
fn the_best_language_is_exact_then_the_same_base_and_script() {
    let many = course(json!({"languages": [
        {"tag": "it"}, {"tag": "pt-BR"}, {"tag": "zh-Hans"}, {"tag": "fr"}, {"tag": "fr-CA"}
    ]}));
    let best = |wanted: &[&str]| {
        let wanted: Vec<String> = wanted.iter().map(|w| (*w).to_owned()).collect();
        many.best_language(&wanted).to_owned()
    };
    assert_eq!(best(&["it_IT"]), "it");
    assert_eq!(best(&["fr-CA"]), "fr-CA");
    assert_eq!(best(&["fr-BE"]), "fr");
    assert_eq!(best(&["pt"]), "pt-BR");
    assert_eq!(best(&["zh-CN"]), "zh-Hans");
    assert_eq!(best(&["zh-TW"]), "en");
    assert_eq!(best(&["ja", "it"]), "it");
    assert_eq!(best(&["", &"a".repeat(5000)]), "en");
}

#[test]
fn own_names_use_the_most_exact_tag() {
    assert_eq!(language_own_name("pt-BR"), Some("Português (Brasil)"));
    assert_eq!(language_own_name("pt-AO"), Some("Português"));
    assert_eq!(language_own_name("zh-Hant-TW"), Some("繁體中文"));
    assert_eq!(language_own_name("xx"), None);
    let mut named = CourseLanguage::new("xx");
    assert_eq!(named.display_name(), "xx");
    named.name = Some("Ours".into());
    assert_eq!(named.display_name(), "Ours");
}

#[test]
fn every_slot_name_gives_its_kind_back() {
    let one = course(json!({}));
    let slots = language_media_slots(&one);
    assert_eq!(slots.len(), 4);
    for slot in slots {
        assert_eq!(media_slot_role(&slot.id), Some(slot.role), "{}", slot.id);
    }
}

#[test]
fn a_replaced_video_plays_whole_and_keeps_its_cues_in_clip_time() {
    let mut two = course(json!({"languages": [{"tag": "it", "media": {
        "slide/s1/object/clip/video": {"source": "v.mp4", "src": "v-it.mp4"},
        "slide/s1/object/clip/captions": {"source": "", "src": "v-it.vtt"},
        "slide/s1/object/pic/image": {"source": "old.png", "src": "a-it.png"},
        "slide/gone/object/pic/image": {"src": "b-it.png"}
    }}]}));
    let files = two.languages[0].media.clone();
    apply_language_media(&mut two, "en", &files);
    let slide = two.slides().next().unwrap();
    let ObjectKind::Image { src, .. } = &slide.object("pic").unwrap().0.kind else {
        panic!("picture");
    };
    assert_eq!(src, "a.png", "out of date: the main language's file stays");
    let ObjectKind::Video {
        src,
        captions,
        trim,
        cues,
        ..
    } = &slide.object("clip").unwrap().0.kind
    else {
        panic!("video");
    };
    assert_eq!(src, "v-it.mp4");
    assert_eq!(captions.as_deref(), Some("v-it.vtt"));
    assert!(trim.is_none());
    assert_eq!(cues[0].at_ms, 2000.0);
}

#[test]
fn files_of_a_language_are_course_media() {
    let two = course(json!({"languages": [{"tag": "it", "media": {
        "slide/s1/object/pic/image": {"src": "a-it.png"}
    }}]}));
    assert!(referenced_media_keys(&two).0.contains("a-it.png"));
    let listed = media_references(&two);
    let row = listed.iter().find(|r| r.src == "a-it.png").unwrap();
    assert!(row.place.starts_with("Language Italiano"));
    assert_eq!(row.slide.as_deref(), Some("s1"));
    assert_eq!(row.object.as_deref(), Some("pic"));
}

#[test]
fn pictures_of_states_and_picture_fills_have_a_file_per_language() {
    let mut one = course(json!({}));
    let object = serde_json::from_value(json!({
        "id": "state", "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
        "kind": { "type": "button", "label": "Go",
                  "fill_style": { "type": "picture", "src": "wall.png" } },
        "states": [{ "name": "hover", "src": "glow.png",
                     "fill_style": { "type": "picture", "src": "wall2.png" } }]
    }))
    .unwrap();
    one.scenes[0].slides[0].objects.push(object);
    let slide = one.scenes[0].slides[0].id.clone();
    let prefix = format!("slide/{slide}/object/state");
    let mut files = std::collections::BTreeMap::new();
    for (slot, role, src) in [
        ("fill", MediaRole::PictureFill, "wall.png"),
        ("state/hover/fill", MediaRole::PictureFill, "wall2.png"),
        ("state/hover/image", MediaRole::StateImage, "glow.png"),
    ] {
        let id = format!("{prefix}/{slot}");
        assert_eq!(media_slot_role(&id), Some(role), "{id}");
        assert!(
            language_media_slots(&one)
                .iter()
                .any(|known| known.id == id && known.role == role && known.src == src),
            "{id}"
        );
        files.insert(
            id,
            LanguageFile {
                source: Some(src.to_owned()),
                src: format!("it-{src}"),
            },
        );
    }
    apply_language_media(&mut one, "en", &files);
    let shown: Vec<String> = language_media_slots(&one)
        .iter()
        .filter(|slot| slot.id.starts_with(&prefix))
        .map(|slot| slot.src.to_owned())
        .collect();
    assert_eq!(shown, ["it-wall.png", "it-wall2.png", "it-glow.png"]);
}

/// The first caption file and the further ones of a clip with English, Italian and German
/// captions, in `language`, whose own files are `media`.
fn captions_shown(language: &str, media: serde_json::Value) -> (Option<String>, Vec<String>) {
    let mut two = course(json!({}));
    let ObjectKind::Video {
        captions,
        caption_tracks,
        ..
    } = &mut two.scenes[0].slides[0].objects[1].kind
    else {
        panic!("video");
    };
    *captions = Some("en.vtt".into());
    *caption_tracks = serde_json::from_value(json!([
        {"src": "it.vtt", "language": "it"}, {"src": "de.vtt", "language": "de"}
    ]))
    .unwrap();
    let files = serde_json::from_value(media).unwrap();
    two.language = Some(language.to_owned());
    apply_language_media(&mut two, "en", &files);
    assert_eq!(errors(&two), Vec::<String>::new());
    let kind = &two.scenes[0].slides[0].objects[1].kind;
    (
        kind.captions().map(str::to_owned),
        kind.caption_tracks()
            .iter()
            .map(|track| format!("{} {}", track.language, track.src))
            .collect(),
    )
}

#[test]
fn a_clip_with_several_caption_tracks_shows_the_one_of_the_language() {
    let tracks = |list: &[&str]| list.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        captions_shown("it", json!({})),
        (Some("it.vtt".into()), tracks(&["en en.vtt", "de de.vtt"])),
        "its track comes first"
    );
    let own = json!({"slide/s1/object/clip/captions": {"src": "own.vtt"}});
    assert_eq!(
        captions_shown("it", own),
        (Some("own.vtt".into()), tracks(&["en en.vtt", "de de.vtt"])),
        "the file chosen for the language wins"
    );
    assert_eq!(
        captions_shown("fr", json!({})),
        (None, tracks(&["en en.vtt", "it it.vtt", "de de.vtt"])),
        "without either, the main language's words, under its name"
    );
    let recording = json!({"slide/s1/object/clip/video": {"src": "v-it.mp4"}});
    assert_eq!(
        captions_shown("it", recording),
        (Some("it.vtt".into()), Vec::new()),
        "captions of another recording go"
    );
}

#[test]
fn captions_a_clip_has_no_room_for_are_a_warning() {
    let mut full = course(json!({}));
    let slot = "slide/s1/object/clip/captions";
    let file = LanguageFile {
        source: None,
        src: "more.vtt".to_owned(),
    };
    for i in 0..MAX_CAPTION_TRACKS {
        let mut language = CourseLanguage::new(format!("it-x{i}"));
        language.off = [
            LanguagePart::Slides,
            LanguagePart::Media,
            LanguagePart::Player,
        ]
        .into();
        language.media.insert(slot.to_owned(), file.clone());
        full.languages.push(language);
    }
    let warnings = |course: &Course| -> Vec<String> {
        let issues = course.validate().into_iter();
        issues
            .filter(|issue| issue.severity == Severity::Warning)
            .map(|issue| issue.message)
            .filter(|message| message.contains("caption"))
            .collect()
    };
    assert_eq!(warnings(&full), Vec::<String>::new());
    let mut last = full.languages[0].clone();
    last.tag = "de".to_owned();
    full.languages.push(last);
    let found = warnings(&full);
    assert_eq!(found.len(), 1, "{found:?}");
    for part in ["\"clip\"", "\"s1\"", "15", "Deutsch"] {
        assert!(found[0].contains(part), "{part}: {found:?}");
    }
    assert_eq!(errors(&full), Vec::<String>::new());
}
