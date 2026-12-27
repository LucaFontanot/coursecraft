//! Headless tests for Translate with AI (§ M9 step 5).

use coursecraft_ai::{AiConfig, AiError, ChatReply, ChatRequest, MessageContent};
use coursecraft_course::Course;
use egui::{Event, Key, Modifiers, PointerButton};
use serde_json::{Value, json};

use crate::test_harness::TestHarness;
use crate::{AiPurpose, EditorRequest};

fn ready_config() -> AiConfig {
    AiConfig {
        base_url: "http://localhost:1234/v1".to_string(),
        model: "test-model".to_string(),
        api_key: String::new(),
        speech_to_text_model: "whisper-1".to_string(),
        text_to_speech_model: "tts-1".to_string(),
        voice: "alloy".to_string(),
    }
}

fn small_course() -> Course {
    let value = json!({
        "schema_version": 1,
        "id": "translate-test",
        "title": "Hello %learner%",
        "scenes": [{
            "id": "sc",
            "title": "Scene title",
            "slides": [{
                "id": "s1",
                "title": "Slide title",
                "objects": [{
                    "id": "t1",
                    "kind": { "type": "text", "text": "Body text" },
                    "frame": { "x": 40, "y": 40, "w": 300, "h": 80 },
                }],
            }],
        }],
    });
    Course::from_json(&value.to_string()).expect("small course")
}

fn many_slides_course(count: usize) -> Course {
    let slides: Vec<Value> = (0..count)
        .map(|index| {
            json!({
                "id": format!("s{index}"),
                "title": format!("Slide {index} text"),
            })
        })
        .collect();
    let value = json!({
        "schema_version": 1,
        "id": "translate-many",
        "title": "",
        "scenes": [{ "id": "sc", "title": "", "slides": slides }],
    });
    Course::from_json(&value.to_string()).expect("many slides course")
}

fn harness(course: Course) -> TestHarness {
    let mut harness = TestHarness::new(course);
    harness.editor.set_ai_config(Some(ready_config()));
    harness
}

fn click_for_requests(harness: &mut TestHarness, pos: egui::Pos2) -> Vec<EditorRequest> {
    harness.frame(vec![Event::PointerMoved(pos)]);
    harness.frame(vec![Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: Modifiers::NONE,
    }]);
    harness.frame(vec![Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Modifiers::NONE,
    }])
}

fn open(harness: &mut TestHarness) {
    harness.editor.open_translate_dialog();
    harness.idle_frame();
}

fn click_translate(harness: &mut TestHarness) -> Vec<EditorRequest> {
    let button = harness.find_text("Translate").expect("Translate button");
    click_for_requests(harness, button)
}

fn first_chat(requests: &[EditorRequest]) -> Option<(AiPurpose, &ChatRequest)> {
    requests.iter().find_map(|request| match request {
        EditorRequest::AiChat { purpose, request } => Some((purpose.clone(), request)),
        _ => None,
    })
}

fn batch_of(request: &ChatRequest) -> Vec<Value> {
    let text = match &request.messages[1].content {
        MessageContent::Text(text) => text,
        other => panic!("expected text, got {other:?}"),
    };
    let value: Value = serde_json::from_str(text).expect("batch json");
    value.as_array().cloned().unwrap_or_default()
}

fn answer_for(request: &ChatRequest, drop_id: Option<&str>) -> String {
    let items: Vec<Value> = batch_of(request)
        .into_iter()
        .filter(|unit| unit.get("id").and_then(Value::as_str) != drop_id)
        .map(|unit| {
            let id = unit.get("id").and_then(Value::as_str).unwrap_or_default();
            let text = unit.get("text").and_then(Value::as_str).unwrap_or_default();
            json!({ "id": id, "text": format!("[fr] {text}") })
        })
        .collect();
    serde_json::to_string(&Value::Array(items)).expect("json")
}

fn answer(harness: &mut TestHarness, purpose: AiPurpose, text: String) {
    harness.editor.set_ai_result(
        purpose,
        Ok(ChatReply {
            text,
            truncated: false,
        }),
    );
}

/// Translate every batch, answering each one. Returns the requests from the
/// last frame, when no batch is left.
fn translate_all(harness: &mut TestHarness) -> Vec<EditorRequest> {
    translate_all_dropping(harness, None)
}

/// Translate every batch, dropping `drop_id` from the first batch that has it.
fn translate_all_dropping(harness: &mut TestHarness, drop_id: Option<&str>) -> Vec<EditorRequest> {
    let mut requests = click_translate(harness);
    let mut dropped = false;
    for _ in 0..64 {
        let Some((purpose, request)) = first_chat(&requests) else {
            break;
        };
        let contains = drop_id.is_some_and(|id| {
            batch_of(request)
                .iter()
                .any(|unit| unit.get("id").and_then(Value::as_str) == Some(id))
        });
        let text = answer_for(request, if contains && !dropped { drop_id } else { None });
        if contains {
            dropped = true;
        }
        answer(harness, purpose, text);
        requests = harness.idle_frame();
    }
    requests
}

#[test]
fn the_project_menu_has_no_second_way_in() {
    let mut h = harness(small_course());
    h.idle_frame();
    let project = h.find_text("Project").expect("Project menu");
    h.click_at(project);
    h.idle_frame();
    assert!(h.find_text_last("Suggest alt text…").is_some(), "open");
    assert!(h.find_text_last("Translate with AI…").is_none());
}

#[test]
fn not_ready_shows_settings_and_sends_nothing() {
    let mut h = harness(small_course());
    h.editor.set_ai_config(None);
    open(&mut h);

    assert!(h.find_text("Translate").is_none());
    let button = h
        .find_text("Open AI settings")
        .expect("Open AI settings button");
    let requests = click_for_requests(&mut h, button);
    assert!(
        !requests
            .iter()
            .any(|request| matches!(request, EditorRequest::AiChat { .. }))
    );
    assert!(h.editor.ui.ai.open);
    assert!(!h.editor.ui.translate.open);
}

#[test]
fn the_consent_line_names_the_count_and_the_host() {
    let mut h = harness(small_course());
    open(&mut h);
    let count = h.editor.ui.translate.units.len();
    assert!(
        h.find_text(&format!(
            "This sends {count} pieces of text from this course to localhost, on this computer."
        ))
        .is_some()
    );

    let mut remote = ready_config();
    remote.base_url = "https://api.example.com/v1".to_string();
    h.editor.set_ai_config(Some(remote));
    h.idle_frame();
    assert!(
        h.find_text(&format!(
            "This sends {count} pieces of text from this course to api.example.com."
        ))
        .is_some()
    );
}

#[test]
fn batches_go_one_at_a_time() {
    let mut h = harness(many_slides_course(45));
    open(&mut h);
    let total = h.editor.ui.translate.units.len();
    assert!(total > 40, "the test needs more than one batch");
    let requests = click_translate(&mut h);
    h.idle_frame();
    let (purpose, request) = first_chat(&requests).expect("first batch");
    assert_eq!(purpose, AiPurpose::Translate { batch: 0 });
    let first_len = batch_of(request).len();
    assert_eq!(first_len, 40);
    assert!(
        h.find_text(&format!("Batch 1 of {}", total.div_ceil(40)))
            .is_some()
    );
    assert!(
        first_chat(&h.idle_frame()).is_none(),
        "nothing else is sent while the first batch runs"
    );

    let text = answer_for(request, None);
    answer(&mut h, purpose, text);
    let mut requests = h.idle_frame();
    let mut seen = first_len;
    let mut batch = 1;
    while let Some((purpose, request)) = first_chat(&requests) {
        assert_eq!(purpose, AiPurpose::Translate { batch });
        let len = batch_of(request).len();
        assert!(len > 0 && len <= 40, "batch {batch} has {len} units");
        let text = answer_for(request, None);
        answer(&mut h, purpose, text);
        seen += len;
        requests = h.idle_frame();
        batch += 1;
        assert!(batch <= total.div_ceil(40), "more batches than units");
    }
    assert_eq!(seen, total, "every unit was sent exactly once");
}

#[test]
fn a_failed_batch_retries_once_then_marks_its_units_failed() {
    let mut h = harness(small_course());
    open(&mut h);
    let mut requests = click_translate(&mut h);
    let mut batches = 0;
    while let Some(purpose) = first_chat(&requests).map(|(purpose, _)| purpose) {
        h.editor
            .set_ai_result(purpose.clone(), Err("The endpoint is busy.".to_string()));
        let retry = h.idle_frame();
        assert_eq!(
            first_chat(&retry).map(|(purpose, _)| purpose),
            Some(purpose.clone()),
            "the same batch is retried once"
        );

        h.editor
            .set_ai_result(purpose, Err("The endpoint is busy.".to_string()));
        requests = h.idle_frame();
        batches += 1;
        assert!(batches <= 64, "the retry loop must terminate");
    }
    assert!(!h.editor.ui.translate.running);
    assert!(
        h.editor
            .ui
            .translate
            .rows
            .iter()
            .all(|row| row.problem.as_deref() == Some("The endpoint is busy."))
    );
}

#[test]
fn a_rejected_key_stops_the_run() {
    let mut h = harness(many_slides_course(45));
    open(&mut h);
    let requests = click_translate(&mut h);
    let (purpose, _) = first_chat(&requests).expect("first batch");
    h.editor
        .set_ai_result(purpose, Err(AiError::RejectedKey.to_string()));
    let requests = h.idle_frame();

    assert!(first_chat(&requests).is_none(), "nothing else is sent");
    assert!(!h.editor.ui.translate.is_running());
    assert!(h.editor.ui.translate.queue.is_empty());
}

#[test]
fn cancel_drops_the_late_answer() {
    let mut h = harness(small_course());
    open(&mut h);
    let requests = click_translate(&mut h);
    h.idle_frame();
    let (purpose, request) = first_chat(&requests).expect("first batch");
    let text = answer_for(request, None);

    let cancel = h.find_text("Cancel").expect("Cancel button");
    let requests = click_for_requests(&mut h, cancel);
    assert!(requests.iter().any(|request| matches!(
        request,
        EditorRequest::CancelAi(AiPurpose::Translate { batch: 0 })
    )));

    answer(&mut h, purpose, text);
    h.idle_frame();
    assert!(
        h.editor
            .ui
            .translate
            .rows
            .iter()
            .all(|row| row.target.is_empty())
    );
}

#[test]
fn the_review_shows_counts_and_marks_a_dropped_unit() {
    let mut h = harness(small_course());
    open(&mut h);
    let _ = translate_all_dropping(&mut h, Some("course/title"));

    let total = h.editor.ui.translate.rows.len();
    assert!(
        h.find_text(&format!(
            "{} translated, 1 need attention.",
            total.saturating_sub(1)
        ))
        .is_some()
    );
    let row = h
        .editor
        .ui
        .translate
        .rows
        .iter()
        .find(|row| row.id == "course/title")
        .expect("title row");
    assert_eq!(
        row.problem.as_deref(),
        Some("The model didn't translate this one.")
    );
}

#[test]
fn an_edit_that_breaks_a_reference_is_flagged_live() {
    let mut h = harness(small_course());
    open(&mut h);
    let _ = translate_all(&mut h);

    if let Some(row) = h
        .editor
        .ui
        .translate
        .rows
        .iter_mut()
        .find(|row| row.id == "course/title")
    {
        row.target = "Bonjour".to_string();
    }
    h.idle_frame();
    let row = h
        .editor
        .ui
        .translate
        .rows
        .iter()
        .find(|row| row.id == "course/title")
        .expect("title row");
    assert!(
        row.problem
            .as_deref()
            .is_some_and(|problem| problem.contains("%name%")),
        "{:?}",
        row.problem
    );
    let total = h.editor.ui.translate.rows.len();
    assert!(
        h.find_text(&format!(
            "{} translated, 1 need attention.",
            total.saturating_sub(1)
        ))
        .is_some()
    );
}

#[test]
fn apply_is_one_undo_step_and_undo_restores_the_course_exactly() {
    let mut h = harness(small_course());
    let before = h.editor.session.course.clone();
    let before_undo = h.editor.undo_len_for_test();
    open(&mut h);
    let _ = translate_all(&mut h);

    let total = h.editor.ui.translate.rows.len();
    let apply = h
        .find_text(&format!("Apply {total}"))
        .expect("Apply button");
    h.click_at(apply);
    h.idle_frame();

    assert_eq!(h.editor.undo_len_for_test(), before_undo + 1);
    assert_eq!(h.editor.session.course.language, before.language);
    assert_ne!(h.editor.session.course.title, before.title);
    assert!(h.editor.ui.translation_report.is_some());

    h.editor.session.undo().expect("undo");
    assert_eq!(h.editor.session.course, before);
}

#[test]
fn a_course_change_disables_apply() {
    let mut h = harness(small_course());
    open(&mut h);
    let _ = translate_all(&mut h);

    h.editor.run(
        "course.set_title",
        json!({ "title": "Changed while reviewing" }),
    );
    h.idle_frame();

    assert!(h.editor.ui.translate.changed);
    assert!(
        h.find_text("The course changed. Translate again.")
            .is_some()
    );

    let total = h.editor.ui.translate.rows.len();
    let before_undo = h.editor.undo_len_for_test();
    let apply = h
        .find_text(&format!("Apply {total}"))
        .expect("Apply button");
    h.click_at(apply);
    h.idle_frame();
    assert_eq!(
        h.editor.undo_len_for_test(),
        before_undo,
        "Apply is disabled after the course changed"
    );
}

#[test]
fn escape_closes_the_window() {
    let mut h = harness(small_course());
    open(&mut h);
    h.press(Key::Escape, Modifiers::NONE);
    h.idle_frame();
    assert!(!h.editor.ui.translate.open);
}

#[test]
fn m53_b30_replace_course_resets_course_bound_ai_and_ignores_stale_replies() {
    use crate::audio_ai::AudioPhase;
    use crate::document::DocumentRequestState;
    use coursecraft_ai::AiReply;

    let mut h = harness(small_course());
    assert_eq!(h.editor.course_epoch(), 0);
    assert!(AiPurpose::Translate { batch: 0 }.is_course_bound());
    assert!(
        AiPurpose::AltText {
            src: "a.png".into()
        }
        .is_course_bound()
    );
    assert!(
        AiPurpose::Captions {
            object: "a1".into(),
            slide: "s1".into(),
        }
        .is_course_bound()
    );
    assert!(AiPurpose::Speech { slide: "s1".into() }.is_course_bound());
    assert!(!AiPurpose::Outline.is_course_bound());
    assert!(!AiPurpose::TestConnection.is_course_bound());

    open(&mut h);
    let _reqs = click_translate(&mut h);
    let batch = h
        .editor
        .ui
        .translate
        .pending
        .as_ref()
        .map(|p| p.batch)
        .unwrap_or(0);
    assert!(h.editor.ui.translate.is_running());
    assert_eq!(h.editor.ui.translate.course_epoch, 0);

    h.editor.ui.alt.open = true;
    h.editor.ui.alt.running = true;
    h.editor.ui.alt.course_epoch = 0;

    h.editor.ui.captions.open = true;
    h.editor.ui.captions.slide = "s1".to_string();
    h.editor.ui.captions.object = "a1".to_string();
    h.editor.ui.captions.phase = AudioPhase::Running;
    h.editor.ui.captions.course_epoch = 0;

    h.editor.ui.speech.open = true;
    h.editor.ui.speech.slide = "s1".to_string();
    h.editor.ui.speech.phase = AudioPhase::Running;
    h.editor.ui.speech.course_epoch = 0;

    // Outline (Course from Document) is NOT course-bound and must survive replace_course.
    h.editor.ui.document.state = DocumentRequestState::Running;

    // Replace with a fresh course (which also starts at revision == 0).
    h.editor.replace_course(small_course());
    assert_eq!(h.editor.session.revision, 0);
    assert_eq!(h.editor.course_epoch(), 1);
    assert!(!h.editor.ui.translate.is_running());
    assert!(!h.editor.ui.alt.is_running());
    assert!(!h.editor.ui.captions.is_running());
    assert!(!h.editor.ui.speech.is_running());
    assert!(
        h.editor.ui.document.is_running(),
        "Outline request must survive replace_course"
    );

    // Late replies from epoch 0 must be ignored even if state is re-armed with a stale epoch.
    h.editor.ui.translate.running = true;
    h.editor.ui.translate.course_epoch = 0; // stale epoch
    h.editor.ui.translate.pending = Some(crate::translate_ai::PendingTranslate {
        batch,
        units: vec![coursecraft_ai::UnitIn {
            id: "course/title".to_string(),
            text: "Hello".to_string(),
        }],
        retried: false,
    });
    h.editor.set_ai_result(
        AiPurpose::Translate { batch },
        Ok(ChatReply {
            text: r#"{"translations":{"course/title":"Bonjour"}}"#.to_string(),
            truncated: false,
        }),
    );
    assert!(h.editor.pending_requests.is_empty());
    assert!(
        h.editor.ui.translate.pending.is_some(),
        "stale translate reply must be ignored without clearing pending or starting next batch"
    );

    h.editor.ui.alt.open = true;
    h.editor.ui.alt.course_epoch = 0; // stale epoch
    h.editor.ui.alt.inline = Some(crate::alt_text::InlineAlt {
        slide: "s1".to_string(),
        object: "img1".to_string(),
        src: "a.png".to_string(),
        baseline: String::new(),
    });
    h.editor.selection.slide = "s1".to_string();
    h.editor.selection.object = Some("img1".to_string());
    h.editor.ui.properties.image_alt.clear();
    h.editor.set_ai_result(
        AiPurpose::AltText {
            src: "a.png".to_string(),
        },
        Ok(ChatReply {
            text: "A stale description".to_string(),
            truncated: false,
        }),
    );
    assert!(
        h.editor.ui.properties.image_alt.is_empty(),
        "stale inline alt-text reply must be ignored"
    );

    h.editor.ui.captions.open = true;
    h.editor.ui.captions.slide = "s1".to_string();
    h.editor.ui.captions.object = "a1".to_string();
    h.editor.ui.captions.phase = AudioPhase::Running;
    h.editor.ui.captions.course_epoch = 0; // stale epoch
    h.editor.set_audio_result(
        AiPurpose::Captions {
            object: "a1".to_string(),
            slide: "s1".to_string(),
        },
        Ok(AiReply::Captions(
            "WEBVTT\n\n00:00:00.000 --> 00:00:01.000\nHi\n".to_string(),
        )),
    );
    assert!(h.editor.ui.captions.vtt.is_none());

    h.editor.ui.speech.open = true;
    h.editor.ui.speech.slide = "s1".to_string();
    h.editor.ui.speech.phase = AudioPhase::Running;
    h.editor.ui.speech.course_epoch = 0; // stale epoch
    h.editor.set_audio_result(
        AiPurpose::Speech {
            slide: "s1".to_string(),
        },
        Ok(AiReply::Speech(vec![1, 2, 3])),
    );
    assert!(h.editor.ui.speech.mp3.is_none());
}

#[test]
fn another_target_language_is_asked_only_for_its_parts() {
    let mut course = small_course();
    let mut italian = coursecraft_course::CourseLanguage::new("it");
    italian.off = [coursecraft_course::LanguagePart::Slides].into();
    course.languages.push(italian);
    let mut h = harness(course);
    open(&mut h);
    let all = h.editor.ui.translate.units.len();
    let combo = h.find_text("Common languages").expect("language list");
    h.click_at(combo);
    h.idle_frame();
    let choice = h.find_text("Italian (it)").expect("Italian");
    h.click_at(choice);
    h.idle_frame();
    assert_eq!(h.editor.ui.translate.target_language, "it");
    let units = &h.editor.ui.translate.units;
    assert!(units.len() < all, "{} of {all}", units.len());
    assert!(!units.iter().any(|unit| unit.id.contains("/object/")));
}

#[test]
fn another_target_language_after_a_run_starts_over() {
    let mut course = small_course();
    let mut italian = coursecraft_course::CourseLanguage::new("it");
    italian.off = [coursecraft_course::LanguagePart::Slides].into();
    course.languages.push(italian);
    let mut h = harness(course);
    open(&mut h);
    let all = h.editor.ui.translate.units.len();
    translate_all(&mut h);
    assert_eq!(h.editor.ui.translate.rows.len(), all);

    let combo = h.find_text("Common languages").expect("language list");
    h.click_at(combo);
    h.idle_frame();
    let choice = h.find_text("Italian (it)").expect("Italian");
    h.click_at(choice);
    h.idle_frame();

    assert!(h.editor.ui.translate.rows.is_empty(), "rows of fr remain");
    let count = h.editor.ui.translate.units.len();
    assert!(count < all, "{count} of {all}");
    let consent = format!(
        "This sends {count} pieces of text from this course to localhost, on this computer."
    );
    assert!(h.find_text(&consent).is_some());
    assert!(h.find_text(&format!("Apply {all}")).is_none());
}

/// Put `text` in the language field, one change of the field at a time.
fn retype(h: &mut TestHarness, texts: &[&str]) {
    for text in texts {
        let now = h.editor.ui.translate.target_language.clone();
        let field = h.find_text(&now).expect("the language field");
        h.set_field(field, text);
    }
}

#[test]
fn retyping_the_same_language_keeps_the_translated_rows() {
    let mut h = harness(small_course());
    open(&mut h);
    translate_all(&mut h);
    let rows = h.editor.ui.translate.rows.clone();
    assert!(rows.iter().all(|row| row.target.starts_with("[fr] ")));
    retype(&mut h, &["fr ", "f", "FR"]);
    assert_eq!(h.editor.ui.translate.rows, rows);
    assert!(h.find_text(&format!("Apply {}", rows.len())).is_some());
    retype(&mut h, &["fr-CA"]);
    assert!(h.editor.ui.translate.rows.is_empty(), "another language");
}

#[test]
fn a_run_goes_on_in_its_language_while_the_field_is_retyped() {
    let mut h = harness(many_slides_course(90));
    open(&mut h);
    let requests = click_translate(&mut h);
    let (purpose, request) = first_chat(&requests).expect("first batch");
    let text = answer_for(request, None);
    retype(&mut h, &["f"]);
    assert!(h.editor.ui.translate.is_running());
    answer(&mut h, purpose, text);
    let requests = h.idle_frame();
    let (_, next) = first_chat(&requests).expect("second batch");
    let MessageContent::Text(system) = &next.messages[0].content else {
        panic!("a text message");
    };
    assert!(system.contains("fr"), "{system}");
}

#[test]
fn a_field_that_is_no_language_disables_apply_and_save() {
    let mut h = harness(small_course());
    h.editor.set_file_ops_available(true);
    open(&mut h);
    translate_all(&mut h);
    let count = h.editor.ui.translate.rows.len();
    retype(&mut h, &["f"]);
    for label in [format!("Apply {count}"), "Save as XLIFF…".to_owned()] {
        let button = h.find_text(&label).expect("button");
        h.advance_time(2.0);
        h.idle_frame();
        let why = h.probe_tooltip(button).unwrap_or_default();
        assert!(why.contains("language tag"), "{label}: {why:?}");
        let requests = click_for_requests(&mut h, button);
        assert!(
            !requests
                .iter()
                .any(|r| matches!(r, EditorRequest::SaveTranslation { .. })),
            "{requests:?}"
        );
    }
    assert_eq!(h.editor.ui.translate.rows.len(), count);
    assert!(h.editor.ui.translate.open);
}

#[test]
fn from_the_translations_window_the_language_is_given_and_apply_goes_back() {
    use crate::languages::TranslationsCategory;
    let mut course = small_course();
    for tag in ["it", "fr"] {
        course
            .languages
            .push(coursecraft_course::CourseLanguage::new(tag));
    }
    let mut h = harness(course);
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.idle_frame();
    let ai = h.find_text("Translate with AI…").expect("AI");
    h.click_at(ai);
    h.idle_frame();
    assert!(h.editor.ui.translate.open);
    assert!(!h.editor.ui.languages.open);
    assert!(h.find_text("Français").is_some());
    assert!(h.find_text("Common languages").is_none(), "nothing to type");

    translate_all(&mut h);
    let count = h.editor.ui.translate.rows.len();
    let apply = h.find_text(&format!("Apply {count}")).expect("Apply");
    h.click_at(apply);
    h.idle_frame();
    assert!(!h.editor.ui.translate.open);
    assert_eq!(h.editor.session.course.languages[1].texts.len(), count);
    let languages = &h.editor.ui.languages;
    assert!(languages.open);
    assert_eq!(languages.category, TranslationsCategory::Texts);
    assert_eq!(languages.chosen.as_deref(), Some("fr"));
}

/// The small course with French and Italian, in the AI window for French.
fn french_window() -> TestHarness {
    use crate::languages::TranslationsCategory;
    let mut h = harness(small_course());
    for tag in ["fr", "it"] {
        h.editor
            .run("language.add", json!({ "language": tag }))
            .expect("adds");
    }
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.idle_frame();
    click_label(&mut h, "Translate with AI…");
    assert!(h.editor.ui.translate.open);
    h
}

fn click_label(h: &mut TestHarness, label: &str) -> Vec<EditorRequest> {
    let at = h
        .find_text_last(label)
        .unwrap_or_else(|| panic!("{label:?} is not shown"));
    let requests = click_for_requests(h, at);
    h.idle_frame();
    requests
}

fn why(h: &mut TestHarness, label: &str) -> String {
    h.hover_at(egui::pos2(4.0, 4.0));
    h.advance_time(2.0);
    h.idle_frame();
    let at = h.find_text_last(label).expect("a button");
    h.probe_tooltip(at).unwrap_or_default()
}

#[test]
fn a_language_that_is_gone_never_gives_its_texts_to_the_main_one() {
    let mut h = harness(small_course());
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("adds");
    h.editor.translate_language_with_ai("fr");
    h.idle_frame();
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    let before = h.editor.session.course.clone();
    assert!(before.languages.is_empty());
    let reason = why(&mut h, "Translate");
    assert!(reason.contains("no longer"), "{reason:?}");
    assert!(first_chat(&click_translate(&mut h)).is_none());
    assert!(!h.editor.start_translation());

    // It goes while its rows are reviewed.
    h.editor.session.redo().expect("redo");
    h.idle_frame();
    translate_all(&mut h);
    let count = h.editor.ui.translate.rows.len();
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    let apply = format!("Apply {count}");
    let reason = why(&mut h, &apply);
    assert!(reason.contains("no longer"), "{reason:?}");
    click_label(&mut h, &apply);
    assert_eq!(h.editor.session.course, before);
}

#[test]
fn only_what_is_to_translate_is_sent() {
    let mut h = french_window();
    let texts = |h: &TestHarness| {
        coursecraft_format::languages::language_texts(&h.editor.session.course, "fr")
            .expect("French")
    };
    let all = texts(&h);
    assert!(all.iter().all(|text| !text.id.starts_with("chrome/")));
    let first = &all[1];
    h.editor
        .run(
            "language.set_text",
            json!({ "language": "fr", "id": first.id, "text": "Fait" }),
        )
        .expect("sets");
    h.idle_frame();
    let consent = |count: usize| {
        format!(
            "This sends {count} pieces of text from this course to localhost, on this computer."
        )
    };
    assert!(h.find_text(&consent(all.len() - 1)).is_some());
    click_label(&mut h, "Also texts already translated");
    assert!(h.find_text(&consent(all.len())).is_some());
    click_label(&mut h, "Also texts already translated");
    let requests = click_translate(&mut h);
    let (purpose, request) = first_chat(&requests).expect("a batch");
    let sent = batch_of(request);
    assert_eq!(sent.len(), all.len() - 1);
    assert!(!sent.iter().any(|unit| unit["id"] == json!(first.id)));
    answer(&mut h, purpose, answer_for(request, None));
    h.idle_frame();
    click_label(&mut h, &format!("Apply {}", sent.len()));
    let report = h.editor.ui.translation_report.clone().expect("a report");
    assert!(!report.contains("Missing target"), "{report}");

    // All done: nothing to send, unless asked for.
    h.editor.ui.translation_report = None;
    h.editor.translate_language_with_ai("fr");
    h.idle_frame();
    assert!(h.find_text("Every text is translated.").is_some());
    let reason = why(&mut h, "Translate");
    assert!(reason.contains("translated"), "{reason:?}");
    assert!(first_chat(&click_translate(&mut h)).is_none());
    click_label(&mut h, "Also texts already translated");
    assert!(first_chat(&click_translate(&mut h)).is_some());
}

#[test]
fn the_first_line_says_what_happens_in_plain_words() {
    let mut h = french_window();
    assert!(
        h.find_text(
            "The translations are shown here first. Nothing changes until you click Apply."
        )
        .is_some()
    );
}

#[test]
fn reviewed_rows_survive_a_second_way_into_the_window() {
    use crate::languages::TranslationsCategory;
    let mut h = french_window();
    translate_all(&mut h);
    let rows = h.editor.ui.translate.rows.clone();
    assert!(!rows.is_empty());
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("it"));
    h.idle_frame();
    let reason = why(&mut h, "Translate with AI…");
    assert!(reason.contains("Français"), "{reason:?}");
    click_label(&mut h, "Translate with AI…");
    assert_eq!(h.editor.ui.translate.rows, rows);
    assert_eq!(h.editor.ui.translate.made_for, "fr");
    h.editor
        .open_translations_at(TranslationsCategory::Texts, Some("fr"));
    h.idle_frame();
    click_label(&mut h, "Translate with AI…");
    assert_eq!(h.editor.ui.translate.rows, rows);
    assert!(!h.editor.ui.languages.open);
}

#[test]
fn an_undo_of_the_language_keeps_the_main_texts() {
    let mut h = harness(small_course());
    h.editor
        .run("language.add", json!({ "language": "fr" }))
        .expect("adds");
    h.editor.translate_language_with_ai("fr");
    h.idle_frame();
    h.editor.session.undo().expect("undo");
    h.idle_frame();
    translate_all(&mut h);
    let count = h.editor.ui.translate.rows.len();
    if let Some(apply) = h.find_text(&format!("Apply {count}")) {
        h.click_at(apply);
    }
    assert_eq!(h.editor.session.course.title, "Hello %learner%");
}

#[test]
fn reviewed_rows_are_lost_only_when_the_author_agrees() {
    let mut h = french_window();
    // Nothing to lose yet.
    h.press(Key::Escape, Modifiers::NONE);
    h.idle_frame();
    assert!(!h.editor.ui.translate.open);
    click_label(&mut h, "Translate with AI…");
    translate_all(&mut h);
    let rows = h.editor.ui.translate.rows.clone();
    let count = rows.len();
    let close = format!("{count} translations are not applied. Close and lose them?");
    for way in ["Close", "Escape", "Close"] {
        if way == "Escape" {
            h.press(Key::Escape, Modifiers::NONE);
        } else {
            click_label(&mut h, way);
        }
        h.idle_frame();
        assert!(h.find_text(&close).is_some(), "{way}");
        // Escape answers the question, and keeps the rows.
        if way == "Escape" {
            h.press(Key::Escape, Modifiers::NONE);
            h.idle_frame();
        } else {
            click_label(&mut h, "Keep editing");
        }
        assert!(h.find_text(&close).is_none(), "{way}");
        assert_eq!(h.editor.ui.translate.rows, rows, "{way}");
    }

    assert!(first_chat(&click_translate(&mut h)).is_none());
    h.idle_frame();
    let again = format!("{count} translations are not applied. Translate again and lose them?");
    assert!(h.find_text(&again).is_some());
    click_label(&mut h, "Keep editing");
    assert_eq!(h.editor.ui.translate.rows, rows);
    let _ = click_translate(&mut h);
    h.idle_frame();
    let requests = click_label(&mut h, "Translate and lose");
    assert!(first_chat(&requests).is_some() || h.editor.ui.translate.is_running());
    assert!(
        h.editor
            .ui
            .translate
            .rows
            .iter()
            .all(|row| row.target.is_empty())
    );
}

#[test]
fn closing_after_a_part_of_a_run_asks_too() {
    let mut h = harness(many_slides_course(90));
    open(&mut h);
    let requests = click_translate(&mut h);
    let (purpose, request) = first_chat(&requests).expect("first batch");
    let text = answer_for(request, None);
    answer(&mut h, purpose, text);
    h.idle_frame();
    assert!(h.editor.ui.translate.is_running());
    click_label(&mut h, "Close");
    assert!(h.editor.ui.translate.is_running(), "it goes on meanwhile");
    click_label(&mut h, "Close and lose");
    assert!(!h.editor.ui.translate.open);
    assert!(!h.editor.ui.translate.is_running());
}

#[test]
fn a_copy_in_one_language_names_the_language_of_its_slides() {
    let mut course = small_course();
    course.language = Some("en".to_owned());
    let mut french = coursecraft_course::CourseLanguage::new("fr");
    french.off = [coursecraft_course::LanguagePart::Player].into();
    course.languages.push(french);
    let copy = coursecraft_format::languages::course_for_language_package(&course, "fr")
        .expect("a package");
    assert_eq!(copy.language.as_deref(), Some("en"));
    let mut h = harness(copy);
    h.editor.ui.translate.target_language = "de".to_owned();
    open(&mut h);
    let mut requests = click_translate(&mut h);
    // The first answer cannot be read, so the batch is sent once more.
    for _ in 0..2 {
        let (purpose, request) = first_chat(&requests).expect("a batch");
        let MessageContent::Text(system) = &request.messages[0].content else {
            panic!("text");
        };
        assert!(system.contains("The text is in fr."), "{system}");
        answer(&mut h, purpose, "no list".to_owned());
        requests = h.frame(vec![]);
    }
}
