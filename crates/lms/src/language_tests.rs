//! What a typed number is reported as when the slides are in another language than the
//! player or the main course.

use coursecraft_course::{Course, CourseLanguage, ShownLanguage};
use coursecraft_logic::{Input, Player};
use serde_json::json;

use crate::interaction::{Response, interaction_record};

fn course(language: &str) -> Course {
    serde_json::from_value(json!({
        "schema_version": coursecraft_course::SCHEMA_VERSION, "id": "n", "title": "N",
        "language": language,
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "q", "title": "Number", "player": { "show_submit": true },
              "question": { "kind": "numeric", "prompt": "P", "choices": [], "attempts": 0,
                "numeric_answers": [{ "condition": "equal_to", "value": 2.5 }] } }
        ] }]
    }))
    .expect("course")
}

/// `course` as resolving the language `picked` gives it when a part of it is off.
fn shown(course: &Course, player: &str, picked: &str, slides: &str) -> Course {
    let mut course = course.clone();
    course.languages.clear();
    course.language = Some(player.to_owned());
    course.shown = Some(ShownLanguage {
        tag: picked.to_owned(),
        slides: slides.to_owned(),
        captions: slides.to_owned(),
    });
    course
}

/// Whether `typed` is right and what the LMS is told, for a course opened as `main` and
/// changed to `other`.
fn told(main: &Course, other: Option<&Course>, typed: &str) -> (bool, String) {
    let mut player = Player::new(main).expect("player");
    player.handle(&Input::Start);
    if let Some(other) = other {
        player.change_language(other).expect("the same course");
    }
    player.handle(&Input::TextEntered { text: typed.into() });
    player.handle(&Input::Submit);
    let record = interaction_record(main, "q", player.state()).expect("a record");
    let Response::Text(text) = record.learner else {
        panic!("{:?}", record.learner);
    };
    (record.is_correct, text)
}

#[test]
fn a_package_with_slides_in_another_language_reports_a_plain_decimal() {
    let one = shown(&course("en"), "en", "it", "it");
    assert_eq!(told(&one, None, "2,5"), (true, "2.5".to_owned()));
    assert_eq!(told(&one, None, "2.5"), (true, "2.5".to_owned()));
    assert_eq!(told(&one, None, "3,5"), (false, "3.5".to_owned()));
    let one = shown(&course("it"), "it", "en", "en");
    assert_eq!(told(&one, None, "2,5"), (false, "2,5".to_owned()));
}

#[test]
fn a_number_graded_wrong_as_typed_is_not_reported_as_the_right_one() {
    let mut main = course("it");
    main.languages.push(CourseLanguage::new("en"));
    // The player stays in the main language.
    let other = shown(&main, "it", "en", "en");
    assert_eq!(told(&main, Some(&other), "2,5"), (false, "2,5".to_owned()));
    assert_eq!(told(&main, Some(&other), "2.5"), (true, "2.5".to_owned()));
}

#[test]
fn a_fully_translated_language_reports_what_it_graded() {
    let mut main = course("it");
    main.languages.push(CourseLanguage::new("en"));
    let mut other = main.clone();
    other.languages.clear();
    other.language = Some("en".to_owned());
    assert_eq!(told(&main, Some(&other), "2,5"), (false, "2,5".to_owned()));
    let mut main = course("en");
    main.languages.push(CourseLanguage::new("it"));
    other.language = Some("it".to_owned());
    assert_eq!(told(&main, Some(&other), "2,5"), (true, "2.5".to_owned()));
}

#[test]
fn a_course_in_one_language_reports_as_before() {
    let many = "9".repeat(400);
    let long = format!("0,{}", "3".repeat(300));
    let long_told = format!("{}", 1.0_f64 / 3.0);
    for (typed, italian, english) in [
        ("2,5", "2.5", "2,5"),
        ("2.5", "2.5", "2.5"),
        ("  +2,50 ", "2.5", "+2,50"),
        ("-0,0", "0", "-0,0"),
        (",5", "0.5", ",5"),
        ("5,", "5", "5,"),
        ("007", "7", "7"),
        ("1.234,5", "1.234,5", "1.234,5"),
        ("1,234.5", "1,234.5", "1,234.5"),
        ("1.234", "1.234", "1.234"),
        ("1,234", "1.234", "1,234"),
        ("1 234,5", "1 234,5", "1 234,5"),
        ("1e3", "1e3", "1e3"),
        ("two", "two", "two"),
        (many.as_str(), many.as_str(), many.as_str()),
        (long.as_str(), long_told.as_str(), long.as_str()),
    ] {
        assert_eq!(told(&course("it"), None, typed).1, italian, "{typed} in it");
        assert_eq!(told(&course("en"), None, typed).1, english, "{typed} in en");
    }
}

#[test]
fn an_answer_after_a_resume_reports_the_same() {
    let main = course("it");
    let mut player = Player::new(&main).expect("player");
    player.handle(&Input::Start);
    player.handle(&Input::TextEntered { text: "3,5".into() });
    player.handle(&Input::Submit);
    let saved = coursecraft_logic::encode_suspend(&main, player.state());
    let state = coursecraft_logic::decode_suspend(&main, &saved).expect("saved progress");
    let mut player = Player::resume(&main, state).expect("resumed");
    player.handle(&Input::Start);
    assert!(interaction_record(&main, "q", player.state()).is_none());
    player.handle(&Input::TextEntered { text: "2,5".into() });
    player.handle(&Input::Submit);
    let record = interaction_record(&main, "q", player.state()).expect("a record");
    assert_eq!(record.learner, Response::Text("2.5".into()));
    assert_eq!((record.attempt, record.is_correct), (2, true));
}
