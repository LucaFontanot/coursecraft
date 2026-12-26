//! Headless tests for narration that is made again.

use coursecraft_ai::AiReply;
use coursecraft_course::{Course, Narration, SpeechEngine};
use serde_json::{Value, json};

use crate::test_harness::TestHarness;
use crate::{AiPurpose, EditorRequest, SpeechSource};

const MP3: &[u8] = &[0xFF, 0xFB, 0x90, 0x64, 0x00, 0x00, 0xFF, 0x80];

fn slide(id: &str, notes: &str) -> Value {
    json!({
        "id": id,
        "title": id,
        "notes": notes,
        "objects": [{
            "id": format!("voice-{id}"),
            "name": "Narration",
            "kind": {
                "type": "audio",
                "src": format!("{id}.mp3"),
                "narration": {
                    "text": "Old words.",
                    "engine": "kokoro",
                    "voice": "af_heart",
                    "voice_name": "Heart",
                    "from_notes": true
                }
            },
            "frame": { "x": 40, "y": 40, "w": 48, "h": 48 }
        }]
    })
}

fn harness() -> TestHarness {
    let course = json!({
        "schema_version": 1,
        "id": "again",
        "title": "Again",
        "scenes": [{
            "id": "sc",
            "title": "Scene",
            "slides": [
                slide("one", "New words."),
                slide("two", "Old words."),
                slide("three", "Other words.")
            ]
        }]
    });
    TestHarness::new(Course::from_json(&course.to_string()).expect("course"))
}

fn narration(h: &TestHarness, slide: &str) -> (String, Narration) {
    let object = format!("voice-{slide}");
    let slide = h.editor.session.course.slide(slide).expect("slide");
    let (object, _) = slide.object(&object).expect("object");
    let coursecraft_course::ObjectKind::Audio { src, .. } = &object.kind else {
        panic!("not a sound");
    };
    let narration = object.kind.narration().expect("narration");
    (src.clone(), narration.clone())
}

fn kokoro_request(requests: Vec<EditorRequest>) -> (AiPurpose, String, String) {
    requests
        .into_iter()
        .find_map(|request| match request {
            EditorRequest::SpeakWithKokoro {
                purpose,
                text,
                voice,
                ..
            } => Some((purpose, text, voice)),
            _ => None,
        })
        .expect("a Kokoro request")
}

#[test]
fn every_out_of_date_narration_is_made_again_in_one_undo_step() {
    let mut h = harness();
    h.editor.open_all_narration_again();
    h.idle_frame();
    let start = h.find_text("Make all again").expect("button");
    h.click_at(start);
    let mut spoken = Vec::new();
    for _ in 0..2 {
        // The next request is waiting for the host, whichever frame it left in.
        let job = h
            .editor
            .ui
            .narration_again
            .running_job()
            .expect("a narration is being made");
        spoken.push(job.1);
        let purpose = AiPurpose::Speech { slide: job.0 };
        h.editor
            .set_audio_result(purpose, Ok(AiReply::Speech(MP3.to_vec())));
    }
    assert_eq!(spoken, ["New words.", "Other words."]);
    assert!(!h.editor.ui.narration_again.open);
    let (src, made) = narration(&h, "one");
    assert_ne!(src, "one.mp3");
    assert_eq!(made.text, "New words.");
    assert_eq!(made.engine, SpeechEngine::Kokoro);
    assert_eq!(made.voice, "af_heart");
    assert!(made.from_notes);
    assert_eq!(narration(&h, "two").0, "two.mp3");
    assert_ne!(narration(&h, "three").0, "three.mp3");
    assert!(coursecraft_course::outdated_narrations(&h.editor.session.course).is_empty());

    h.editor.session.undo().expect("undo is one step");
    assert_eq!(narration(&h, "one").0, "one.mp3");
    assert_eq!(narration(&h, "three").0, "three.mp3");
}

#[test]
fn a_problem_stops_the_rest_and_keeps_what_is_finished() {
    let mut h = harness();
    h.editor.open_all_narration_again();
    h.idle_frame();
    let start = h.find_text("Make all again").expect("button");
    h.click_at(start);
    h.editor.set_audio_result(
        AiPurpose::Speech {
            slide: "one".to_owned(),
        },
        Ok(AiReply::Speech(MP3.to_vec())),
    );
    h.editor.set_audio_result(
        AiPurpose::Speech {
            slide: "three".to_owned(),
        },
        Err("The voice is not on this computer.".to_owned()),
    );
    assert_ne!(narration(&h, "one").0, "one.mp3");
    assert_eq!(narration(&h, "three").0, "three.mp3");
    h.idle_frame();
    assert!(h.find_text("The voice is not on this computer.").is_some());
}

#[test]
fn one_narration_opens_with_its_words_and_voice_and_is_replaced() {
    let mut h = harness();
    h.editor.open_narration_again("one", "voice-one");
    assert_eq!(h.editor.ui.speech.text, "New words.");
    assert_eq!(h.editor.ui.speech_source, SpeechSource::Kokoro);
    assert_eq!(h.editor.ui.kokoro.voice, "af_heart");

    // The words of a narration that is not out of date are the ones it was made from.
    h.editor.open_narration_again("two", "voice-two");
    assert_eq!(h.editor.ui.speech.text, "Old words.");

    let made = Narration {
        text: "Typed words.".to_owned(),
        from_notes: false,
        ..narration(&h, "two").1
    };
    assert!(crate::narration_again::replace_narration(
        &mut h.editor,
        "two",
        "voice-two",
        MP3,
        None,
        made,
    ));
    let (src, made) = narration(&h, "two");
    assert_ne!(src, "two.mp3");
    assert_eq!(made.text, "Typed words.");
    assert!(!made.from_notes, "typed words do not follow the notes");
}

#[test]
fn the_window_sends_the_voice_the_narration_was_made_with() {
    let mut h = harness();
    h.editor.open_all_narration_again();
    h.idle_frame();
    let start = h.find_text("Make all again").expect("button");
    let mut requests = h.click_at_requests(start);
    requests.extend(h.idle_frame());
    let (purpose, text, voice) = kokoro_request(requests);
    assert_eq!(
        purpose,
        AiPurpose::Speech {
            slide: "one".to_owned()
        }
    );
    assert_eq!((text.as_str(), voice.as_str()), ("New words.", "af_heart"));
}

fn start_all(h: &mut TestHarness) {
    h.editor.open_all_narration_again();
    h.idle_frame();
    let start = h.find_text("Make all again").expect("button");
    h.click_at(start);
}

fn answer(h: &mut TestHarness, slide: &str) {
    let purpose = AiPurpose::Speech {
        slide: slide.to_owned(),
    };
    h.editor
        .set_audio_result(purpose, Ok(AiReply::Speech(MP3.to_vec())));
}

#[test]
fn notes_changed_while_it_was_made_leave_it_out_of_date() {
    let mut h = harness();
    start_all(&mut h);
    h.editor
        .session
        .execute(
            "slide.update",
            &json!({ "slide": "one", "notes": "Newer words." }),
        )
        .expect("notes");
    answer(&mut h, "one");
    answer(&mut h, "three");
    assert_eq!(narration(&h, "one").1.text, "New words.");
    assert_eq!(
        coursecraft_course::outdated_narrations(&h.editor.session.course),
        [("one".to_owned(), "voice-one".to_owned())]
    );
}

/// The sound of each slide.
fn sounds(h: &mut TestHarness) -> impl Iterator<Item = &mut coursecraft_course::ObjectKind> {
    let slides = h.editor.session.course.scenes[0].slides.iter_mut();
    slides.map(|slide| &mut slide.objects[0].kind)
}

#[test]
fn a_narration_without_a_voice_is_made_with_the_authors_own() {
    let mut h = harness();
    let mut voices = ["theirs", "", ""].into_iter();
    for kind in sounds(&mut h) {
        if let coursecraft_course::ObjectKind::Audio {
            narration: Some(narration),
            ..
        } = kind
        {
            narration.engine = SpeechEngine::ElevenLabs;
            narration.voice = voices.next().unwrap_or_default().to_owned();
        }
    }
    let state = &mut h.editor.ui.elevenlabs;
    state.config.api_key = "key".to_owned();
    state.config.voice_id = "own".to_owned();
    state.saved = state.config.clone();
    start_all(&mut h);
    assert_eq!(h.editor.ui.elevenlabs.config.voice_id, "theirs");
    answer(&mut h, "one");
    assert_eq!(h.editor.ui.elevenlabs.config.voice_id, "own");
    answer(&mut h, "three");
    assert_eq!(h.editor.ui.elevenlabs.config.voice_id, "own");

    // The same in the window for one narration.
    h.editor.open_narration_again("one", "voice-one");
    h.editor.open_narration_again("three", "voice-three");
    assert_eq!(h.editor.ui.elevenlabs.config.voice_id, "own");
}

#[test]
fn both_windows_say_what_a_new_sound_loses_before_it_is_made() {
    const TRIM: &str = "Its trim, removed parts and split points go: the new sound plays whole.";
    const EDITED: &str =
        "What was changed in the Audio Editor, such as the volume of a part, goes.";
    const CAPTIONS: &str = "Its captions stay as they are and may no longer match the new sound.";
    let mut h = harness();
    h.editor.open_all_narration_again();
    h.idle_frame();
    assert!(h.find_text(TRIM).is_none() && h.find_text(CAPTIONS).is_none());
    if let Some(coursecraft_course::ObjectKind::Audio {
        src,
        splits,
        captions,
        ..
    }) = sounds(&mut h).next()
    {
        *src = "one-edit-1.mp3".to_owned();
        *splits = vec![500];
        *captions = Some("one.vtt".to_owned());
    }
    h.idle_frame();
    for line in [TRIM, EDITED, CAPTIONS] {
        assert!(h.find_text(line).is_some(), "{line}");
    }
    h.editor.ui.narration_again = crate::narration_again::NarrationAgainState::default();
    h.editor.open_narration_again("one", "voice-one");
    h.idle_frame();
    for line in [TRIM, EDITED, CAPTIONS] {
        assert!(h.find_text(line).is_some(), "{line}");
    }
}
