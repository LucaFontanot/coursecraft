//! Commands of a course in several languages.

use coursecraft_course::{Course, Object, Slide, Translation};
use coursecraft_format::languages::course_in_language;
use serde_json::json;

use crate::Session;

fn text_object(id: &str, text: &str) -> Object {
    serde_json::from_value(json!({
        "id": id,
        "kind": { "type": "text", "text": text },
        "frame": { "x": 0, "y": 0, "w": 200, "h": 60 },
    }))
    .unwrap()
}

/// One slide `s1` with a greeting, and French for it.
fn session() -> Session {
    let mut course = Session::blank("Course").course;
    let slide = &mut course.scenes[0].slides[0];
    slide.id = "s1".to_owned();
    slide.title = "Welcome".to_owned();
    slide.objects = vec![text_object("t1", "Hello %name%")];
    course.start_slide = None;
    course
        .variables
        .push(serde_json::from_value(json!({ "name": "name", "value": "you" })).unwrap());
    let mut s = Session::new(course);
    s.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    s.execute(
        "language.set_text",
        &json!({ "language": "fr", "id": "slide/s1/object/t1/text", "text": "Bonjour %name%" }),
    )
    .unwrap();
    s
}

fn french_text(course: &Course, slide: &str, object: usize) -> String {
    let french = course_in_language(course, "fr").unwrap();
    let slide: &Slide = french.slide(slide).unwrap();
    match &slide.objects[object].kind {
        coursecraft_course::ObjectKind::Text { text, .. } => text.clone(),
        other => panic!("not a text: {other:?}"),
    }
}

#[test]
fn a_translated_text_is_one_undo_step() {
    let mut s = session();
    assert_eq!(french_text(&s.course, "s1", 0), "Bonjour %name%");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(french_text(&s.course, "s1", 0), "Hello %name%");
    assert_eq!(s.course.languages.len(), 1);
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.course.languages.is_empty());
}

#[test]
fn a_changed_source_shows_the_main_text_and_is_reported() {
    let mut s = session();
    s.execute(
        "text.set",
        &json!({ "slide": "s1", "object": "t1", "text": "Hi %name%" }),
    )
    .unwrap();
    assert_eq!(french_text(&s.course, "s1", 0), "Hi %name%");
    let report = s
        .execute("language.report", &json!({ "language": "fr" }))
        .unwrap();
    assert_eq!(report["out_of_date"], 1);
}

#[test]
fn a_translation_must_keep_its_variables() {
    let mut s = session();
    let before = s.course.clone();
    let refused = s.execute(
        "language.set_text",
        &json!({ "language": "fr", "id": "slide/s1/object/t1/text", "text": "Bonjour" }),
    );
    assert!(refused.is_err());
    assert_eq!(s.course, before);
}

#[test]
fn unknown_ids_languages_and_slots_are_refused() {
    let mut s = session();
    for (command, params) in [
        (
            "language.set_text",
            json!({ "language": "fr", "id": "slide/none/title", "text": "x" }),
        ),
        (
            "language.set_text",
            json!({ "language": "de", "id": "slide/s1/title", "text": "x" }),
        ),
        (
            "language.set_file",
            json!({ "language": "fr", "slot": "slide/s1/object/t1/image", "src": "images/a.png" }),
        ),
        ("language.add", json!({ "language": "FR" })),
        ("language.add", json!({ "language": "en" })),
        ("language.add", json!({ "language": "not a tag" })),
        ("language.remove", json!({ "language": "de" })),
    ] {
        assert!(s.execute(command, &params).is_err(), "{command} {params}");
    }
}

#[test]
fn renaming_a_variable_keeps_the_translation() {
    let mut s = session();
    s.execute(
        "variable.rename",
        &json!({ "name": "name", "new_name": "learner" }),
    )
    .unwrap();
    assert_eq!(french_text(&s.course, "s1", 0), "Bonjour %learner%");
}

#[test]
fn copies_bring_their_translations() {
    let mut s = session();
    let copy = s
        .execute("slide.duplicate", &json!({ "slide": "s1" }))
        .unwrap();
    let id = copy["id"].as_str().unwrap().to_owned();
    assert_eq!(french_text(&s.course, &id, 0), "Bonjour %name%");

    s.execute(
        "object.duplicate",
        &json!({ "slide": "s1", "object": "t1" }),
    )
    .unwrap();
    assert_eq!(french_text(&s.course, "s1", 1), "Bonjour %name%");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course.slide("s1").unwrap().objects.len(), 1);
}

#[test]
fn a_pasted_slide_brings_the_languages_both_courses_have() {
    let from = session();
    let slide = from.course.slide("s1").unwrap().clone();
    let mut languages = coursecraft_format::languages::languages_of_slide(&from.course, &slide);
    let mut german = coursecraft_course::CourseLanguage::new("de");
    german.texts.insert(
        "slide/s1/title".to_owned(),
        Translation {
            source: "Welcome".to_owned(),
            text: "Willkommen".to_owned(),
        },
    );
    languages.push(german);

    let mut to = Session::blank("Other");
    to.execute("variable.add", &json!({ "name": "name", "value": "you" }))
        .unwrap();
    to.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    let pasted = to
        .execute(
            "slide.paste",
            &json!({ "slide": slide, "languages": languages }),
        )
        .unwrap();
    let id = pasted["id"].as_str().unwrap();
    assert_eq!(french_text(&to.course, id, 0), "Bonjour %name%");
    assert_eq!(to.course.languages.len(), 1);
}

#[test]
fn a_course_in_one_language_saves_nothing_new() {
    let s = Session::blank("Plain");
    assert!(!s.course.to_json().unwrap().contains("languages"));
}

#[test]
fn the_limits_hold_in_a_course_that_has_errors() {
    let mut course = Session::blank("Course").course;
    course.title = String::new();
    let mut s = Session::new(course.clone());
    let name = "n".repeat(coursecraft_course::MAX_LANGUAGE_NAME_CHARS + 1);
    assert!(
        s.execute("language.add", &json!({ "language": "fr", "name": name }))
            .is_err()
    );
    s.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    course.languages = (0..coursecraft_course::MAX_COURSE_LANGUAGES)
        .map(|n| coursecraft_course::CourseLanguage::new(format!("de-{n:03}")))
        .collect();
    let mut full = Session::new(course);
    assert!(
        full.execute("language.add", &json!({ "language": "fr" }))
            .is_err()
    );
}

#[test]
fn parts_are_set_updated_reported_and_undone() {
    use coursecraft_course::LanguagePart::{Media, Slides};
    let mut s = session();
    s.execute("language.remove", &json!({ "language": "fr" }))
        .unwrap();
    s.execute(
        "language.add",
        &json!({ "language": "fr", "parts": ["player", "captions"] }),
    )
    .unwrap();
    let off = |s: &Session| s.course.languages[0].off.clone();
    assert_eq!(off(&s), [Slides, Media].into());
    let report = s.execute("language.report", &json!({})).unwrap();
    assert_eq!(
        report["languages"][0]["parts"],
        json!(["player", "captions"])
    );

    let before = s.course.clone();
    for params in [
        json!({ "language": "fr", "parts": [] }),
        json!({ "language": "fr", "parts": ["sounds"] }),
        json!({ "language": "fr", "name": "X", "parts": [] }),
    ] {
        assert!(s.execute("language.update", &params).is_err(), "{params}");
        assert_eq!(s.course, before);
    }
    for parts in [json!([]), json!(["sounds"])] {
        let params = json!({ "language": "de", "parts": parts });
        assert!(s.execute("language.add", &params).is_err(), "{params}");
        assert_eq!(s.course, before);
    }

    // Left out: unchanged.
    s.execute(
        "language.update",
        &json!({ "language": "fr", "name": "French" }),
    )
    .unwrap();
    assert_eq!(off(&s), [Slides, Media].into());

    s.execute(
        "language.update",
        &json!({ "language": "fr", "parts": ["captions", "player", "media", "slides"] }),
    )
    .unwrap();
    assert!(off(&s).is_empty());
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(off(&s), [Slides, Media].into());
}

#[test]
fn the_report_counts_only_the_parts_that_are_on() {
    let mut s = session();
    let before = s.execute("language.report", &json!({})).unwrap();
    s.execute(
        "language.update",
        &json!({ "language": "fr", "parts": ["player"] }),
    )
    .unwrap();
    let report = s
        .execute("language.report", &json!({ "language": "fr" }))
        .unwrap();
    assert!(report["texts"].as_u64() < before["languages"][0]["texts"].as_u64());
    assert_eq!(report["translated"], 0);
    assert_eq!(
        report["part_status"],
        json!({ "player": { "total": report["texts"], "done": 0 } })
    );
}

#[test]
fn switching_a_part_off_deletes_nothing() {
    let mut s = session();
    let texts = s.course.languages[0].texts.clone();
    s.execute(
        "language.update",
        &json!({ "language": "fr", "parts": ["player"] }),
    )
    .unwrap();
    assert_eq!(s.course.languages[0].texts, texts);
    let report = s
        .execute("language.report", &json!({ "language": "fr" }))
        .unwrap();
    assert_eq!(report["parts"], json!(["player"]));
}

fn french_words(course: &Course) -> Vec<String> {
    let french = course_in_language(course, "fr").unwrap();
    french
        .slides()
        .flat_map(|slide| &slide.objects)
        .filter_map(|object| match &object.kind {
            coursecraft_course::ObjectKind::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn copies_show_the_translation_of_their_component_until_they_say_something_else() {
    let (mut s, _) = crate::component_tests::with_component();
    s.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    let inserted = s
        .execute(
            "component.insert",
            &json!({ "slide": "two", "component": "component1" }),
        )
        .unwrap();
    let copy = s
        .course
        .slide("two")
        .unwrap()
        .objects
        .iter()
        .find(|object| matches!(object.kind, coursecraft_course::ObjectKind::Text { .. }))
        .map(|object| object.id.clone())
        .unwrap();
    // What is typed on a copy is the translation of the component.
    s.execute(
        "language.set_text",
        &json!({ "language": "fr", "id": format!("slide/two/object/{copy}/text"),
                 "text": "Bonjour" }),
    )
    .unwrap();
    let ids: Vec<&String> = s.course.languages[0].texts.keys().collect();
    assert_eq!(ids.len(), 1);
    assert!(ids[0].starts_with("component/component1/object/"));
    assert_eq!(french_words(&s.course), ["Bonjour", "Bonjour"]);

    // A package has no components and reads the same.
    let mut published = s.course.clone();
    coursecraft_format::languages::keep_shown_only(&mut published);
    assert!(!published.has_component_data());
    assert_eq!(french_words(&published), ["Bonjour", "Bonjour"]);

    // A detached copy keeps the words, and what it says of its own is its own.
    s.execute(
        "component.detach",
        &json!({ "slide": "two", "group": inserted["group"] }),
    )
    .unwrap();
    assert_eq!(french_words(&s.course), ["Bonjour", "Bonjour"]);
    s.execute(
        "text.set",
        &json!({ "slide": "two", "object": copy, "text": "Bye" }),
    )
    .unwrap();
    assert_eq!(french_words(&s.course), ["Bonjour", "Bye"]);
}

#[test]
fn a_single_edit_in_a_course_with_components_keeps_the_translation_a_text_had() {
    let (mut s, _) = crate::component_tests::with_component();
    s.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    for (id, text, french) in [("one", "Hello", "Bonjour"), ("other", "Yes", "Oui")] {
        s.execute(
            "object.add",
            &json!({
                "slide": "two", "id": id,
                "frame": { "x": 10, "y": 10, "w": 100, "h": 40 },
                "kind": { "type": "text", "text": text },
            }),
        )
        .unwrap();
        s.execute(
            "language.set_text",
            &json!({ "language": "fr", "id": format!("slide/two/object/{id}/text"),
                     "text": french }),
        )
        .unwrap();
    }
    for text in ["Yes", "Hello"] {
        s.execute(
            "text.set",
            &json!({ "slide": "two", "object": "one", "text": text }),
        )
        .unwrap();
    }
    let stored = &s.course.languages[0].texts["slide/two/object/one/text"];
    assert_eq!(stored.text, "Bonjour");
}

#[test]
fn a_copy_whose_text_names_its_own_timer_is_translated_by_itself() {
    let mut s = Session::blank("Timers");
    let timed = [
        json!({ "slide": "slide1", "id": "clock", "frame": { "x": 0, "y": 0, "w": 80, "h": 40 },
                "kind": { "type": "timer", "duration_ms": 9000 } }),
        json!({ "slide": "slide1", "id": "left", "frame": { "x": 100, "y": 0, "w": 80, "h": 40 },
                "kind": { "type": "text", "text": "Left: %Timer.clock.Remaining%" } }),
    ];
    for object in timed {
        s.execute("object.add", &object).unwrap();
    }
    s.execute(
        "component.create",
        &json!({ "slide": "slide1", "objects": ["clock", "left"], "name": "Clock" }),
    )
    .unwrap();
    s.execute(
        "component.insert",
        &json!({ "slide": "slide1", "component": "component1" }),
    )
    .unwrap();
    s.execute("language.add", &json!({ "language": "fr" }))
        .unwrap();
    let listed = coursecraft_format::languages::language_texts(&s.course, "fr").unwrap();
    let sources: Vec<&str> = listed
        .iter()
        .filter(|text| text.source.starts_with("Left"))
        .map(|text| text.source.as_str())
        .collect();
    // The component's, and that of each copy whose timer has another name.
    assert!(sources.len() > 1, "{sources:?}");
    let distinct: std::collections::BTreeSet<&str> = sources.iter().copied().collect();
    assert_eq!(distinct.len(), sources.len(), "{sources:?}");
}

#[test]
fn a_text_that_becomes_a_component_brings_its_translation() {
    let mut s = session();
    s.execute(
        "object.duplicate",
        &json!({ "slide": "s1", "object": "t1" }),
    )
    .unwrap();
    let objects: Vec<String> = s
        .course
        .slide("s1")
        .unwrap()
        .objects
        .iter()
        .map(|object| object.id.clone())
        .collect();
    s.execute(
        "component.create",
        &json!({ "slide": "s1", "objects": objects, "name": "Card" }),
    )
    .unwrap();
    assert_eq!(
        french_words(&s.course),
        ["Bonjour %name%", "Bonjour %name%"]
    );
}

#[test]
fn a_menu_made_from_the_scenes_keeps_their_translated_titles() {
    let mut course = session().course;
    // The scene and the slide have the same title, translated in two ways.
    course.scenes[0].id = "sc1".to_owned();
    course.scenes[0].title = "Welcome".to_owned();
    let mut s = Session::new(course);
    for (id, text) in [
        ("scene/sc1/title", "Accueil"),
        ("slide/s1/title", "Bienvenue"),
    ] {
        s.execute(
            "language.set_text",
            &json!({ "language": "fr", "id": id, "text": text }),
        )
        .unwrap();
    }
    let before = s.course.clone();
    s.execute("menu.create", &json!({})).unwrap();
    let french = course_in_language(&s.course, "fr").unwrap();
    let menu = french.menu.as_ref().unwrap();
    assert_eq!(menu.entries[0].title, "Accueil");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course, before, "one step");
}

#[test]
fn a_part_comes_back_on_only_when_the_course_still_plays() {
    let mut course = session().course;
    course.scenes[0].slides[0].objects.push(
        serde_json::from_value(json!({
            "id": "voice", "frame": { "x": 0, "y": 0, "w": 40, "h": 40 },
            "kind": { "type": "audio", "src": "v.mp3", "captions": "v.vtt" }
        }))
        .unwrap(),
    );
    let mut s = Session::new(course);
    assert!(s.is_playable());
    let parts = |parts: serde_json::Value| json!({ "language": "fr", "parts": parts });
    // No caption file: refused while captions are on, kept while they are off.
    let file = json!({ "language": "fr", "slot": "slide/s1/object/voice/captions",
                       "src": "v-fr.txt" });
    assert!(s.execute("language.set_file", &file).is_err());
    s.execute("language.update", &parts(json!(["player"])))
        .unwrap();
    s.execute("language.set_file", &file).unwrap();
    let before = s.course.clone();
    for on in [json!(["player", "captions"]), json!(["captions"])] {
        assert!(s.execute("language.update", &parts(on)).is_err());
        assert_eq!(s.course, before);
    }
    s.execute("language.update", &parts(json!(["player", "media"])))
        .unwrap();
}

#[test]
fn a_course_shown_in_one_language_gets_further_ones_after_its_language_changes() {
    let mut course = session().course;
    course.languages[0].off = [coursecraft_course::LanguagePart::Slides].into();
    let mut s = Session::new(course_in_language(&course, "fr").unwrap());
    let shown = s.course.shown.clone();
    assert!(shown.is_some());
    let german = json!({ "language": "de" });
    let refused = s.execute("language.add", &german).unwrap_err().to_string();
    assert!(
        refused.contains("change the course language first"),
        "{refused}"
    );

    // The language sent along unchanged with another setting changes nothing.
    let title = json!({ "title": "Other", "language": "fr" });
    s.execute("course.update", &title).unwrap();
    assert_eq!(s.course.shown, shown);

    let before = s.course.clone();
    s.execute("course.update", &json!({ "language": "en" }))
        .unwrap();
    assert_eq!(s.course.shown, None);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.course, before);
    s.execute("edit.redo", &json!({})).unwrap();
    assert_eq!(s.course.shown, None);
    s.execute("language.add", &german).unwrap();
}
