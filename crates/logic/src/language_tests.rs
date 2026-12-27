//! A course shown in another language than its main one.

use coursecraft_course::{Course, CourseLanguage, LanguagePart, ObjectKind, ShownLanguage, Value};
use serde_json::json;

use crate::{
    Effect, Input, LearnerResponse, MediaOp, Player, PlayerState, decode_suspend, encode_suspend,
};

fn main_course() -> Course {
    let mut course: Course = serde_json::from_value(json!({
        "schema_version": coursecraft_course::SCHEMA_VERSION,
        "id": "c",
        "title": "Course",
        "language": "en",
        "variables": [
            { "name": "hits", "value": 0 },
            { "name": "heard", "value": "" }
        ],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s1", "title": "One",
              "objects": [
                { "id": "clip", "frame": { "x": 0, "y": 0, "w": 80, "h": 40 },
                  "kind": { "type": "audio", "src": "audio/en.mp3", "autoplay": true } },
                { "id": "b", "frame": { "x": 100, "y": 0, "w": 80, "h": 40 },
                  "kind": { "type": "button", "label": "Go" } }
              ],
              "triggers": [
                { "when": { "event": "click", "object": "b" },
                  "condition": { "compare": { "variable": "Slide.Title", "op": "eq", "value": "One" } },
                  "action": { "action": "set_variable", "variable": "hits", "op": "add", "value": 1 } },
                { "when": { "event": "variable_changes", "variable": "Player.Language" },
                  "action": { "action": "set_variable", "variable": "heard", "op": "assign",
                              "value": "language" } },
                { "when": { "event": "variable_changes", "variable": "Slide.Title" },
                  "action": { "action": "set_variable", "variable": "heard", "op": "assign",
                              "value": "title" } }
              ] },
            { "id": "q1", "title": "Typed", "player": { "show_submit": true },
              "question": { "kind": "fill_in", "prompt": "Name it", "choices": [],
                            "accepted": ["dog", "hound"] } },
            { "id": "q2", "title": "Bank", "player": { "show_submit": true },
              "question": { "kind": "word_bank", "prompt": "Fill", "choices": [],
                            "word_bank_text": "A {cat} on a {mat}",
                            "word_bank_distractors": ["cup"] } }
        ] }]
    }))
    .unwrap();
    course.languages.push(CourseLanguage::new("it"));
    course
}

/// What resolving Italian gives.
fn italian(main: &Course) -> Course {
    let mut course = main.clone();
    course.languages.clear();
    course.language = Some("it".to_owned());
    let slides = &mut course.scenes[0].slides;
    slides[0].title = "Uno".to_owned();
    if let ObjectKind::Audio { src, .. } = &mut slides[0].objects[0].kind {
        *src = "audio/it.mp3".to_owned();
    }
    slides[1].question.as_mut().unwrap().accepted = vec!["cane".to_owned(), "segugio".to_owned()];
    let bank = slides[2].question.as_mut().unwrap();
    bank.word_bank_text = "Sul {tappeto} c'e un {gatto}".to_owned();
    bank.word_bank_distractors = vec!["tazza".to_owned()];
    course
}

fn started(course: &Course) -> Player<'_> {
    let mut player = Player::new(course).unwrap();
    player.handle(&Input::Start);
    player
}

#[test]
fn changing_the_language_keeps_everything_else() {
    let main = main_course();
    let other = italian(&main);
    let mut player = started(&main);
    player.handle(&Input::Click { object: "b".into() });
    let before = player.state().clone();
    let effects = player.change_language(&other).unwrap();
    assert_eq!(
        effects,
        [
            Effect::Media {
                object: "clip".into(),
                op: MediaOp::Stop
            },
            Effect::Media {
                object: "clip".into(),
                op: MediaOp::Play
            },
            Effect::LanguageChanged {
                language: "it".into()
            },
        ]
    );
    assert_eq!(player.state().slide, before.slide);
    assert_eq!(player.state().variables, before.variables);
    assert_eq!(player.state().answers, before.answers);
    assert_eq!(player.state().base, before.base);
    assert_eq!(player.state().language.as_deref(), Some("it"));
    assert_eq!(player.value("Slide.Title"), Some(Value::Text("Uno".into())));
    assert_eq!(player.report_course().title, main.title);

    player.change_language(&main).unwrap();
    assert_eq!(player.state().language, None);
    assert_eq!(player.value("Slide.Title"), Some(Value::Text("One".into())));
}

#[test]
fn conditions_read_the_main_language_and_only_the_language_counts_as_a_change() {
    let main = main_course();
    let other = italian(&main);
    let mut player = started(&main);
    player.handle(&Input::Tick { ms: 10 });
    player.change_language(&other).unwrap();
    player.handle(&Input::Click { object: "b".into() });
    assert_eq!(player.value("hits"), Some(Value::Number(1.0)));
    assert_eq!(player.value("heard"), Some(Value::Text("language".into())));
}

#[test]
fn another_course_is_refused() {
    let main = main_course();
    let mut fewer_blanks = italian(&main);
    fewer_blanks.scenes[0].slides[2]
        .question
        .as_mut()
        .unwrap()
        .word_bank_text = "Un {gatto}".to_owned();
    let mut other_ids = italian(&main);
    other_ids.scenes[0].slides[1].id = "else".to_owned();
    let mut player = started(&main);
    assert!(player.change_language(&fewer_blanks).is_err());
    assert!(player.change_language(&other_ids).is_err());
    assert_eq!(player.state().language, None);
}

#[test]
fn a_typed_answer_is_graded_in_the_language_shown_and_reported_in_the_main_one() {
    let main = main_course();
    let other = italian(&main);
    for (typed, correct, reported) in [
        ("Cane", true, "dog"),
        ("segugio", true, "hound"),
        ("dog", false, "dog"),
        ("gatto", false, "gatto"),
    ] {
        let mut player = started(&main);
        player.change_language(&other).unwrap();
        player.handle(&Input::Next);
        player.handle(&Input::TextEntered { text: typed.into() });
        player.handle(&Input::Submit);
        assert_eq!(player.state().answers["q1"].correct, correct, "{typed}");
        assert_eq!(
            player.state().last_response,
            Some(LearnerResponse::Text(reported.into()))
        );
    }
}

#[test]
fn word_bank_answers_are_the_same_answers_in_every_language() {
    let main = main_course();
    let other = italian(&main);
    let mut state = started(&main).into_state();
    state.slide = 2;
    state.word_bank = vec![Some(0), Some(1)];
    state.word_bank_order = vec![0, 1, 2];
    let mut player = Player::resume(&main, state).unwrap();
    player.change_language(&other).unwrap();
    player.handle(&Input::Submit);
    assert!(player.state().answers["q2"].correct);
    assert_eq!(
        player.state().last_response,
        Some(LearnerResponse::Words(vec!["cat".into(), "mat".into()]))
    );
}

#[test]
fn the_language_is_saved_with_progress() {
    let main = main_course();
    let other = italian(&main);
    let mut player = started(&main);
    let plain = encode_suspend(player.report_course(), player.state());
    player.change_language(&other).unwrap();
    let text = encode_suspend(player.report_course(), player.state());
    assert!(text.len() > plain.len());
    let state = decode_suspend(&main, &text).unwrap();
    assert_eq!(state.language.as_deref(), Some("it"));
    assert_eq!(decode_suspend(&main, &plain).unwrap().language, None);

    // The course lost the language since: the learner gets the main one.
    let mut without = main.clone();
    without.languages.clear();
    assert_eq!(decode_suspend(&without, &text).unwrap().language, None);
}

#[test]
fn the_language_is_saved_before_the_first_input_too() {
    let main = main_course();
    let state = PlayerState {
        language: Some("it".to_owned()),
        ..PlayerState::default()
    };
    let text = encode_suspend(&main, &state);
    let read = decode_suspend(&main, &text).unwrap();
    assert_eq!(read.language.as_deref(), Some("it"));
    assert_eq!(encode_suspend(&main, &read), text);
}

#[test]
fn restarting_the_course_keeps_the_language() {
    let mut main = main_course();
    main.scenes[0].slides[0].triggers[0] = serde_json::from_value(json!({
        "when": { "event": "click", "object": "b" },
        "action": { "action": "restart_course" }
    }))
    .unwrap();
    let other = italian(&main);
    let mut player = started(&main);
    player.change_language(&other).unwrap();
    player.handle(&Input::Click { object: "b".into() });
    assert_eq!(player.state().language.as_deref(), Some("it"));
}

#[test]
fn a_time_that_fired_does_not_fire_again_when_the_clip_starts_over() {
    let mut main = main_course();
    main.scenes[0].slides[0].triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "media_reaches", "object": "clip", "ms": 1500 },
            "action": { "action": "set_variable", "variable": "hits", "op": "add", "value": 1 }
        }))
        .unwrap(),
    );
    main.scenes[0].slides[0].triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "media_reaches", "object": "clip", "ms": 3000 },
            "action": { "action": "set_variable", "variable": "hits", "op": "add", "value": 10 }
        }))
        .unwrap(),
    );
    let other = italian(&main);
    let mut player = started(&main);
    let at = |player: &mut Player<'_>, at_ms: f64| {
        player.handle(&Input::MediaTime {
            object: "clip".into(),
            at_ms,
            since_ms: None,
            duration_ms: None,
        });
        player.value("hits")
    };
    assert_eq!(at(&mut player, 1600.0), Some(Value::Number(1.0)));
    player.change_language(&other).unwrap();
    assert_eq!(at(&mut player, 100.0), Some(Value::Number(1.0)));
    assert_eq!(at(&mut player, 1600.0), Some(Value::Number(1.0)));
    assert_eq!(at(&mut player, 3100.0), Some(Value::Number(11.0)));
}

#[test]
fn a_word_two_blanks_share_in_one_language_is_right_in_both() {
    let main = main_course();
    let mut other = italian(&main);
    other.scenes[0].slides[2]
        .question
        .as_mut()
        .unwrap()
        .word_bank_text = "Un {gatto} e un {gatto}".to_owned();
    let answer = |shown: &Course, fills: [usize; 2]| {
        let mut state = started(&main).into_state();
        state.slide = 2;
        state.word_bank = fills.iter().copied().map(Some).collect();
        state.word_bank_order = vec![0, 1, 2];
        let mut player = Player::resume(&main, state).unwrap();
        if !std::ptr::eq(shown, &main) {
            player.change_language(shown).unwrap();
        }
        player.handle(&Input::Submit);
        (
            player.state().answers["q2"].correct,
            player.state().last_response.clone(),
        )
    };
    let words = |a: &str, b: &str| Some(LearnerResponse::Words(vec![a.into(), b.into()]));
    // Each word is in the other's blank: right as it reads, and reported so.
    assert_eq!(answer(&other, [1, 0]), (true, words("cat", "mat")));
    assert_eq!(answer(&other, [0, 2]), (false, words("cat", "cup")));
    assert_eq!(answer(&main, [1, 0]), (false, words("mat", "cat")));
}

#[test]
fn a_word_two_blanks_share_in_the_main_language_only_is_reported_as_graded() {
    let mut main = main_course();
    main.scenes[0].slides[2]
        .question
        .as_mut()
        .unwrap()
        .word_bank_text = "A {cat} and a {cat}".to_owned();
    let other = italian(&main);
    let mut state = started(&main).into_state();
    state.slide = 2;
    state.word_bank = vec![Some(1), Some(0)];
    state.word_bank_order = vec![0, 1, 2];
    let mut player = Player::resume(&main, state).unwrap();
    player.change_language(&other).unwrap();
    player.handle(&Input::Submit);
    assert!(!player.state().answers["q2"].correct);
    assert_eq!(
        player.state().last_response,
        Some(LearnerResponse::Words(vec![
            "gatto".into(),
            "tappeto".into()
        ]))
    );
}

#[test]
fn a_failed_change_keeps_the_saved_language_until_the_learner_picks_one() {
    let main = main_course();
    let mut broken = italian(&main);
    broken.scenes[0].slides[1].id = "else".to_owned();
    let mut state = started(&main).into_state();
    state.language = Some("it".to_owned());
    let mut player = Player::resume(&main, state).unwrap();
    assert!(player.change_language(&broken).is_err());
    assert_eq!(player.state().language.as_deref(), Some("it"));
    let effects = player.change_language(&main).unwrap();
    assert_eq!(player.state().language, None);
    assert_eq!(
        effects,
        [Effect::LanguageChanged {
            language: "en".into()
        }]
    );
    assert!(player.change_language(&main).unwrap().is_empty());
}

#[test]
fn a_video_held_at_a_cue_stays_held_with_its_new_file() {
    let mut main = main_course();
    let slide = &mut main.scenes[0].slides[0];
    slide.objects.push(
        serde_json::from_value(json!({
            "id": "film", "frame": { "x": 0, "y": 100, "w": 80, "h": 40 },
            "kind": { "type": "video", "src": "video/en.mp4", "autoplay": true,
                      "cues": [{ "id": "stop", "name": "Stop", "at_ms": 1000, "pause": true }] }
        }))
        .unwrap(),
    );
    slide
        .layers
        .push(serde_json::from_value(json!({ "id": "ask", "name": "Ask" })).unwrap());
    slide.triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "cue_reached", "object": "film", "cue": "stop" },
            "action": { "action": "show_layer", "layer": "ask" }
        }))
        .unwrap(),
    );
    slide.triggers.push(
        serde_json::from_value(json!({
            "when": { "event": "click", "object": "b" },
            "action": { "action": "hide_layer", "layer": "ask" }
        }))
        .unwrap(),
    );
    let mut other = italian(&main);
    if let ObjectKind::Video { src, .. } = &mut other.scenes[0].slides[0].objects[2].kind {
        *src = "video/it.mp4".to_owned();
    }
    let film = |state: &crate::PlayerState| state.media_playback.get("film").copied();
    let mut player = started(&main);
    player.handle(&Input::MediaTime {
        object: "film".into(),
        at_ms: 1050.0,
        since_ms: None,
        duration_ms: None,
    });
    assert_eq!(
        film(player.state()),
        Some(crate::MediaPlaybackState::PausedAtCue)
    );
    let effects = player.change_language(&other).unwrap();
    assert_eq!(
        film(player.state()),
        Some(crate::MediaPlaybackState::PausedAtCue)
    );
    assert!(!effects.contains(&Effect::Media {
        object: "film".into(),
        op: crate::MediaOp::Play,
    }));
    // Once the layer is closed, Play goes on from the cue, not from the beginning.
    player.handle(&Input::Click { object: "b".into() });
    player.handle(&Input::PlayerPause);
    let effects = player.handle(&Input::PlayerResume);
    assert_eq!(
        film(player.state()),
        Some(crate::MediaPlaybackState::Playing)
    );
    assert!(effects.contains(&Effect::MediaSeek {
        object: "film".into(),
        ms: 1000,
    }));
}

#[test]
fn the_picked_language_is_saved_when_the_player_is_in_the_main_one() {
    let mut main = main_course();
    main.languages[0] = CourseLanguage::new("fr");
    main.languages[0].off = [LanguagePart::Player].into();
    let mut french = italian(&main);
    french.language = Some("en".to_owned());
    french.shown = Some(ShownLanguage {
        tag: "fr".to_owned(),
        slides: "fr".to_owned(),
        captions: "fr".to_owned(),
    });
    let mut player = started(&main);
    let effects = player.change_language(&french).unwrap();
    assert_eq!(
        effects.last(),
        Some(&Effect::LanguageChanged {
            language: "fr".into()
        })
    );
    assert_eq!(player.state().language.as_deref(), Some("fr"));
    assert!(player.change_language(&french).unwrap().is_empty());
    let saved = encode_suspend(&main, player.state());
    let back = decode_suspend(&main, &saved).unwrap();
    assert_eq!(back.language.as_deref(), Some("fr"));
}

#[test]
fn progress_in_a_language_no_longer_offered_opens_in_the_main_one() {
    let main = main_course();
    let other = italian(&main);
    let mut player = started(&main);
    player.change_language(&other).unwrap();
    player.handle(&Input::Next);
    player.handle(&Input::TextEntered {
        text: "cane".into(),
    });
    player.handle(&Input::Submit);
    assert!(player.state().answers["q1"].correct);
    let saved = encode_suspend(&main, player.state());

    let mut captions_only = main.clone();
    captions_only.languages[0].off = [
        LanguagePart::Slides,
        LanguagePart::Media,
        LanguagePart::Player,
    ]
    .into();
    let mut gone = main.clone();
    gone.languages.clear();
    for now in [captions_only, gone] {
        let state = decode_suspend(&now, &saved).unwrap();
        assert_eq!(state.language, None);
        assert_eq!(state.slide, player.state().slide);
        assert_eq!(state.answers, player.state().answers);
        // Nor is it saved again.
        let mut kept = state.clone();
        kept.language = Some("it".to_owned());
        assert_eq!(encode_suspend(&now, &kept), encode_suspend(&now, &state));
        assert!(Player::resume(&now, state).is_ok());
    }
}

/// `course` as resolving a language gives it when a part of it is off.
fn in_two_languages(course: &mut Course, player: &str, picked: &str, slides: &str) {
    course.language = Some(player.to_owned());
    course.shown = Some(ShownLanguage {
        tag: picked.to_owned(),
        slides: slides.to_owned(),
        captions: slides.to_owned(),
    });
}

fn numeric_course() -> Course {
    serde_json::from_value(json!({
        "schema_version": coursecraft_course::SCHEMA_VERSION, "id": "n", "title": "N",
        "language": "it",
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "q", "title": "Number", "player": { "show_submit": true },
              "question": { "kind": "numeric", "prompt": "P", "choices": [], "attempts": 1,
                "numeric_answers": [{ "condition": "equal_to", "value": 2.5 }] } }
        ] }]
    }))
    .unwrap()
}

#[test]
fn typed_numbers_follow_the_language_of_the_slides() {
    let right = |course: &Course, typed: &str| {
        let mut player = started(course);
        player.handle(&Input::TextEntered { text: typed.into() });
        player.handle(&Input::Submit);
        player.state().answers["q"].correct
    };
    let one = numeric_course();
    assert!(right(&one, "2,5"), "both in Italian");
    let mut two = numeric_course();
    in_two_languages(&mut two, "it", "it", "en");
    assert!(right(&two, "2.5"));
    assert!(!right(&two, "2,5"));
    in_two_languages(&mut two, "en", "it", "it");
    assert!(right(&two, "2,5"));
}

#[test]
fn numbers_are_reported_and_printed_by_the_language_of_the_slides() {
    let mut main = numeric_course();
    main.language = Some("en".to_owned());
    main.languages.push(CourseLanguage::new("it"));
    let mut shown = main.clone();
    shown.languages.clear();
    in_two_languages(&mut shown, "en", "it", "it");
    let mut player = started(&main);
    player.change_language(&shown).unwrap();
    player.handle(&Input::TextEntered { text: "3,5".into() });
    player.handle(&Input::Submit);
    assert_eq!(
        player.state().last_response,
        Some(LearnerResponse::Text("3.5".into()))
    );
    let report = player.results_report(None);
    assert_eq!(report.questions[0].right_answer.as_deref(), Some("= 2,5"));
}

#[test]
fn player_language_is_the_picked_one_and_direction_the_players() {
    let mut course = main_course();
    course.languages.clear();
    let values = |course: &Course| {
        let player = Player::new(course).unwrap();
        (
            player.value("Player.Language").unwrap(),
            player.value("Player.RightToLeft").unwrap(),
        )
    };
    in_two_languages(&mut course, "en", "ar", "ar");
    assert_eq!(
        values(&course),
        (Value::Text("ar".into()), Value::Bool(false))
    );
    in_two_languages(&mut course, "ar", "ar", "en");
    assert_eq!(
        values(&course),
        (Value::Text("ar".into()), Value::Bool(true))
    );
    course.shown = None;
    course.language = None;
    assert_eq!(
        values(&course),
        (Value::Text(String::new()), Value::Bool(false))
    );
}

/// The report reads no number again: it gets the one that was graded, as a plain decimal.
#[test]
fn a_typed_number_is_kept_as_it_was_graded() {
    let given = |course: &Course, typed: &str| {
        let mut player = started(course);
        player.handle(&Input::TextEntered { text: typed.into() });
        player.handle(&Input::Submit);
        // The learner still sees the answer as typed.
        assert_eq!(player.state().review_answers["q"].text_entry, typed);
        match player.state().last_response.clone() {
            Some(LearnerResponse::Text(text)) => text,
            other => panic!("{other:?}"),
        }
    };
    let mut course = numeric_course();
    assert_eq!(given(&course, "2,5"), "2.5");
    assert_eq!(given(&course, "1.234,5"), "1.234,5");
    in_two_languages(&mut course, "en", "it", "it");
    assert_eq!(given(&course, "2,5"), "2.5");
    in_two_languages(&mut course, "it", "en", "en");
    assert_eq!(given(&course, "2,5"), "2,5");
    assert_eq!(given(&course, "+2.50"), "2.5");
}
