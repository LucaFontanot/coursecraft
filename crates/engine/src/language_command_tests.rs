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

/// One slide with a radio group `r1` of `labels`, French for those given.
fn radio_session(labels: &[&str], french: &[(usize, &str)]) -> Session {
    let mut s = session();
    let options: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(i, label)| json!({ "value": format!("v{i}"), "label": label }))
        .collect();
    s.course
        .variables
        .push(serde_json::from_value(json!({ "name": "pick", "value": "v0" })).unwrap());
    s.course.scenes[0].slides[0].objects.push(
        serde_json::from_value(json!({
            "id": "r1",
            "kind": { "type": "radio_group", "variable": "pick", "options": options },
            "frame": { "x": 0, "y": 100, "w": 200, "h": 90 },
        }))
        .unwrap(),
    );
    for (index, text) in french {
        s.execute(
            "language.set_text",
            &json!({ "language": "fr", "id": format!("slide/s1/object/r1/options/{index}/label"), "text": text }),
        )
        .unwrap();
    }
    s
}

fn set_options(s: &mut Session, options: &[(&str, &str)]) {
    let options: Vec<_> = options
        .iter()
        .map(|(value, label)| json!({ "value": value, "label": label }))
        .collect();
    s.execute(
        "object.set_input",
        &json!({ "slide": "s1", "object": "r1", "patch": { "options": options } }),
    )
    .unwrap();
}

fn french_labels(course: &Course) -> Vec<String> {
    let french = course_in_language(course, "fr").unwrap();
    let (object, _) = french.slide("s1").unwrap().object("r1").unwrap();
    match &object.kind {
        coursecraft_course::ObjectKind::RadioGroup { options, .. } => {
            options.iter().map(|o| o.label.clone()).collect()
        }
        other => panic!("not a radio group: {other:?}"),
    }
}

#[test]
fn a_moved_option_takes_its_translation_and_leaves_none_behind() {
    let mut s = radio_session(&["One", "Two"], &[(0, "Un")]);
    set_options(&mut s, &[("v1", "Two"), ("v0", "One")]);
    assert_eq!(french_labels(&s.course), ["Two", "Un"]);
    let french = &s.course.languages[0].texts;
    assert!(!french.contains_key("slide/s1/object/r1/options/0/label"));
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(french_labels(&s.course), ["Un", "Two"]);
}

#[test]
fn options_with_the_same_words_keep_their_own_translations() {
    let mut s = radio_session(&["Yes", "Yes", "No"], &[(0, "Oui"), (1, "Si"), (2, "Non")]);
    set_options(&mut s, &[("v1", "Yes"), ("v2", "No"), ("v0", "Yes")]);
    assert_eq!(french_labels(&s.course), ["Si", "Non", "Oui"]);
    set_options(&mut s, &[("v1", "Yes"), ("v0", "Yes")]);
    assert_eq!(french_labels(&s.course), ["Si", "Oui"]);
    set_options(
        &mut s,
        &[("changed", "Yes"), ("v0", "Yes"), ("v3", "Maybe")],
    );
    assert_eq!(french_labels(&s.course), ["Si", "Oui", "Maybe"]);
}

fn put(s: &mut Session, command: &str, params: serde_json::Value) {
    s.execute(command, &params).expect(command);
}

fn french(s: &mut Session, id: &str, text: &str) {
    let params = json!({ "language": "fr", "id": id, "text": text });
    put(s, "language.set_text", params);
}

/// What French holds for each of `ids`.
fn held(s: &Session, ids: &[String]) -> Vec<Option<String>> {
    let texts = &s.course.languages[0].texts;
    ids.iter()
        .map(|id| texts.get(id).map(|t| t.text.clone()))
        .collect()
}

fn words(texts: &[Option<&str>]) -> Vec<Option<String>> {
    texts.iter().map(|t| t.map(str::to_owned)).collect()
}

#[test]
fn equal_table_cells_keep_their_own_translations_when_rows_and_columns_move() {
    let mut s = session();
    let cell = |text: &str| json!({ "text": text });
    s.course.scenes[0].slides[0].objects.push(
        serde_json::from_value(json!({
            "id": "tb",
            "frame": { "x": 0, "y": 100, "w": 300, "h": 200 },
            "kind": { "type": "table", "columns": [0.5, 0.5], "rows": [
                { "height": 0.5, "cells": [cell("Yes"), cell("No")] },
                { "height": 0.5, "cells": [cell("Yes"), cell("No")] }
            ] }
        }))
        .unwrap(),
    );
    let id = |r: usize, c: usize| format!("slide/s1/object/tb/table/{r}/{c}/text");
    french(&mut s, &id(0, 0), "Oui");
    french(&mut s, &id(1, 0), "Si");
    let table = json!({ "slide": "s1", "object": "tb" });
    let with = |index: usize| {
        let mut params = table.clone();
        params["index"] = json!(index);
        params
    };
    put(&mut s, "table.delete_row", with(0));
    assert_eq!(held(&s, &[id(0, 0), id(1, 0)]), words(&[Some("Si"), None]));
    put(&mut s, "table.insert_row", with(0));
    assert_eq!(held(&s, &[id(0, 0), id(1, 0)]), words(&[None, Some("Si")]));
    put(&mut s, "table.insert_column", with(0));
    assert_eq!(held(&s, &[id(1, 0), id(1, 1)]), words(&[None, Some("Si")]));
    put(&mut s, "table.delete_column", with(0));
    assert_eq!(held(&s, &[id(1, 0), id(1, 1)]), words(&[Some("Si"), None]));
}

#[test]
fn equal_answers_and_words_keep_their_own_translations_when_one_is_removed() {
    for (kind, list, command) in [
        ("fill_in", "accepted", "question.remove_accepted"),
        (
            "word_bank",
            "word_bank_distractors",
            "question.remove_word_bank_distractor",
        ),
    ] {
        let mut s = session();
        put(
            &mut s,
            "question.insert",
            json!({ "slide": "s1", "kind": kind, "prompt": "Ask" }),
        );
        let question = s.course.scenes[0].slides[0].question.as_mut().unwrap();
        let equal = vec!["same".to_owned(), "same".to_owned()];
        if kind == "fill_in" {
            question.accepted = equal;
        } else {
            question.word_bank_distractors = equal;
        }
        let id = |i: usize| format!("slide/s1/question/{list}/{i}");
        french(&mut s, &id(0), "un");
        french(&mut s, &id(1), "deux");
        put(&mut s, command, json!({ "slide": "s1", "index": 0 }));
        assert_eq!(held(&s, &[id(0), id(1)]), words(&[Some("deux"), None]));
    }
}

#[test]
fn chart_names_take_their_translations_when_the_data_is_reordered() {
    let mut s = session();
    put(
        &mut s,
        "object.add",
        json!({
            "slide": "s1", "id": "ch",
            "frame": { "x": 0, "y": 100, "w": 400, "h": 300 },
            "kind": { "type": "chart", "chart_kind": "column", "categories": ["a", "b"],
                "series": [{ "name": "one", "values": [1, 2] }, { "name": "one", "values": [3, 4] }] }
        }),
    );
    let category = |i: usize| format!("slide/s1/object/ch/categories/{i}");
    let series = |i: usize| format!("slide/s1/object/ch/series/{i}/name");
    french(&mut s, &category(0), "A");
    french(&mut s, &series(0), "premier");
    french(&mut s, &series(1), "second");
    put(
        &mut s,
        "chart.set_data",
        json!({ "slide": "s1", "object": "ch", "categories": ["b", "a"],
            "series": [{ "name": "one", "values": [4, 3] }, { "name": "one", "values": [2, 1] }] }),
    );
    assert_eq!(
        held(&s, &[category(0), category(1)]),
        words(&[None, Some("A")])
    );
    // Equal names, told apart by their numbers, though both lists changed order.
    assert_eq!(
        held(&s, &[series(0), series(1)]),
        words(&[Some("second"), Some("premier")])
    );
    put(
        &mut s,
        "chart.set_data",
        json!({ "slide": "s1", "object": "ch", "categories": ["b", "a"],
            "series": [{ "name": "one", "values": [2, 1] }] }),
    );
    assert_eq!(
        held(&s, &[series(0), series(1)]),
        words(&[Some("premier"), None])
    );
}

#[test]
fn an_out_of_date_translation_follows_its_item_and_stays_out_of_date() {
    let mut s = session();
    let cell = |text: &str| json!({ "text": text });
    s.course.scenes[0].slides[0].objects.push(
        serde_json::from_value(json!({
            "id": "tb",
            "frame": { "x": 0, "y": 100, "w": 300, "h": 200 },
            "kind": { "type": "table", "columns": [1.0], "rows": [
                { "height": 0.5, "cells": [cell("First")] },
                { "height": 0.5, "cells": [cell("Second")] }
            ] }
        }))
        .unwrap(),
    );
    let id = |r: usize| format!("slide/s1/object/tb/table/{r}/0/text");
    french(&mut s, &id(1), "Deuxième");
    put(
        &mut s,
        "table.set_cell",
        json!({ "slide": "s1", "object": "tb", "row": 1, "column": 0, "text": "Changed" }),
    );
    put(
        &mut s,
        "table.delete_row",
        json!({ "slide": "s1", "object": "tb", "index": 0 }),
    );
    let text = &s.course.languages[0].texts[&id(0)];
    assert_eq!(
        (text.source.as_str(), text.text.as_str()),
        ("Second", "Deuxième")
    );
}

/// A French chart whose two categories and two series are fully identical, so
/// only the caller can say which is which.
fn twin_chart() -> Session {
    let mut s = session();
    put(
        &mut s,
        "object.add",
        json!({
            "slide": "s1", "id": "ch",
            "frame": { "x": 0, "y": 100, "w": 400, "h": 300 },
            "kind": { "type": "chart", "chart_kind": "column", "categories": ["a", "a"],
                "series": [{ "name": "n", "values": [1, 1] }, { "name": "n", "values": [1, 1] }] }
        }),
    );
    for (id, text) in chart_ids().iter().zip(["A", "B", "one", "two"]) {
        french(&mut s, id, text);
    }
    s
}

/// The ids of the two categories and then the two series of [`twin_chart`].
fn chart_ids() -> [String; 4] {
    [
        "slide/s1/object/ch/categories/0".to_owned(),
        "slide/s1/object/ch/categories/1".to_owned(),
        "slide/s1/object/ch/series/0/name".to_owned(),
        "slide/s1/object/ch/series/1/name".to_owned(),
    ]
}

/// `chart.set_data` with `rows` identical categories and `columns` identical series.
fn twin_data(rows: usize, columns: usize, from: serde_json::Value) -> serde_json::Value {
    let series = json!({ "name": "n", "values": vec![1; rows] });
    let mut params = json!({ "slide": "s1", "object": "ch",
        "categories": vec!["a"; rows], "series": vec![series; columns] });
    for (key, value) in from.as_object().unwrap() {
        params[key] = value.clone();
    }
    params
}

#[test]
fn identical_chart_rows_and_series_swap_translations_as_one_step() {
    for (from, expected) in [
        (
            json!({ "categories_from": [1, 0] }),
            ["B", "A", "one", "two"],
        ),
        (json!({ "series_from": [1, 0] }), ["A", "B", "two", "one"]),
        (
            json!({ "categories_from": [1, 0], "series_from": [1, 0] }),
            ["B", "A", "two", "one"],
        ),
    ] {
        let mut s = twin_chart();
        let undo = s.undo_len();
        put(&mut s, "chart.set_data", twin_data(2, 2, from));
        assert_eq!(held(&s, &chart_ids()), words(&expected.map(Some)));
        assert_eq!(s.undo_len(), undo + 1);
        s.undo().unwrap();
        assert_eq!(
            held(&s, &chart_ids()),
            words(&["A", "B", "one", "two"].map(Some))
        );
    }
}

#[test]
fn an_identical_chart_row_that_is_deleted_takes_its_own_translation() {
    let mut s = twin_chart();
    let from = json!({ "categories_from": [1], "series_from": [1] });
    put(&mut s, "chart.set_data", twin_data(1, 1, from));
    assert_eq!(
        held(&s, &chart_ids()),
        words(&[Some("B"), None, Some("two"), None])
    );
}

#[test]
fn an_added_chart_row_has_no_translation_and_the_others_move_round_it() {
    let mut s = twin_chart();
    let from = json!({ "categories_from": [0, null, 1], "series_from": [null, 0, 1] });
    put(&mut s, "chart.set_data", twin_data(3, 3, from));
    let category = |i: usize| format!("slide/s1/object/ch/categories/{i}");
    let series = |i: usize| format!("slide/s1/object/ch/series/{i}/name");
    assert_eq!(
        held(&s, &[category(0), category(1), category(2)]),
        words(&[Some("A"), None, Some("B")])
    );
    assert_eq!(
        held(&s, &[series(0), series(1), series(2)]),
        words(&[None, Some("one"), Some("two")])
    );
}

#[test]
fn chart_data_that_stays_put_is_no_undo_step() {
    for from in [
        json!({}),
        json!({ "categories_from": [0, 1], "series_from": [0, 1] }),
        json!({ "categories_from": null, "series_from": null }),
    ] {
        let mut s = twin_chart();
        let undo = s.undo_len();
        put(&mut s, "chart.set_data", twin_data(2, 2, from));
        assert_eq!(s.undo_len(), undo);
        assert_eq!(
            held(&s, &chart_ids()),
            words(&["A", "B", "one", "two"].map(Some))
        );
    }
    // Nothing is translated, so identical rows trading places changes nothing.
    let mut s = twin_chart();
    put(&mut s, "language.remove", json!({ "language": "fr" }));
    let undo = s.undo_len();
    let from = json!({ "categories_from": [1, 0] });
    put(&mut s, "chart.set_data", twin_data(2, 2, from));
    assert_eq!(s.undo_len(), undo);
}

#[test]
fn chart_origins_that_cannot_be_right_are_refused() {
    let mut s = twin_chart();
    let before = s.course.clone();
    let undo = s.undo_len();
    for key in ["categories_from", "series_from"] {
        for bad in [
            json!([0]),
            json!([0, 1, null]),
            json!([0, 2]),
            json!([0, 18446744073709551615_u64]),
            json!([1, 1]),
            json!([-1, 0]),
            json!([0.5, 0]),
            json!(["0", "1"]),
            json!("1,0"),
        ] {
            let mut params = twin_data(2, 2, json!({}));
            params[key] = bad.clone();
            let error = s.execute("chart.set_data", &params).expect_err("refused");
            assert!(error.to_string().contains(key), "{key} {bad}: {error}");
            assert_eq!(s.course, before, "{key} {bad}");
            assert_eq!(s.undo_len(), undo, "{key} {bad}");
        }
    }
}
