//! The optional blocks of a review page.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use coursecraft_course::Course;
use coursecraft_render::{MediaFetch, MediaSource};

use crate::pages::{ReviewOptions, ReviewPage};
use crate::player_sections::player_sections;
use crate::review_sections::{LEFT_OUT, ReviewSection, review_sections};

struct Captions;

impl MediaSource for Captions {
    fn get(&self, src: &str) -> MediaFetch {
        if src == "media/a.vtt" {
            let vtt = "WEBVTT\n\n00:00.000 --> 00:01.000\nRemoved words\n\n\
                       00:02.000 --> 00:03.000\nКепт words 中文\n";
            MediaFetch::Ready(Arc::from(vtt.as_bytes()))
        } else {
            MediaFetch::Missing
        }
    }
}

fn course() -> Course {
    Course::from_json(
        r#"{"schema_version":1,"id":"c","title":"C","scenes":[{"id":"sc","title":"S","slides":[
        {"id":"q","title":"Quiz","objects":[
          {"id":"pic","name":"Chart","kind":{"type":"image","src":"media/p.png","alt":"A chart"},"frame":{"x":0,"y":0,"w":10,"h":10}},
          {"id":"bare","name":"Photo","kind":{"type":"image","src":"media/q.png"},"frame":{"x":0,"y":0,"w":10,"h":10}},
          {"id":"voice","name":"Voice","kind":{"type":"audio","src":"media/a.mp3","captions":"media/a.vtt","trim":{"start_ms":1500}},"frame":{"x":0,"y":0,"w":10,"h":10}},
          {"id":"submit","name":"Send","kind":{"type":"button","label":"Submit"},"frame":{"x":0,"y":0,"w":10,"h":10}}
        ],
        "question":{"kind":"multiple_choice","prompt":"Which one?","choices":[
          {"id":"a","text":"First"},{"id":"b","text":"Second","correct":true}],"correct_layer":"ok"},
        "layers":[{"id":"ok","name":"Right","objects":[
          {"id":"t","kind":{"type":"text","text":"Well done"},"frame":{"x":0,"y":0,"w":10,"h":10}}
        ]}],
        "triggers":[{"when":{"event":"click","object":"submit"},"action":{"action":"submit_question"}}]}
        ]}]}"#,
    )
    .expect("course")
}

fn all() -> ReviewOptions {
    ReviewOptions {
        include_triggers: true,
        include_answers: true,
        include_alt_text: true,
        include_narration: true,
        ..ReviewOptions::default()
    }
}

fn section(title: &str, lines: &[&str]) -> ReviewSection {
    ReviewSection {
        title: title.to_owned(),
        lines: lines.iter().map(|l| (*l).to_owned()).collect(),
    }
}

#[test]
fn nothing_is_added_by_default() {
    let course = course();
    let slide = course.slide("q").expect("slide");
    let sections = review_sections(
        &course,
        &Captions,
        slide,
        None,
        &ReviewOptions::default(),
        usize::MAX,
    );
    assert!(sections.is_empty(), "{sections:?}");
}

#[test]
fn each_option_adds_its_block() {
    let course = course();
    let slide = course.slide("q").expect("slide");
    assert_eq!(
        review_sections(&course, &Captions, slide, None, &all(), usize::MAX),
        [
            section("Triggers", &["Submit question when the user clicks Send"]),
            section(
                "Answers",
                &[
                    "Question: Which one?",
                    "[  ] First",
                    "[correct] Second",
                    "Correct feedback: Well done",
                ]
            ),
            section("Alternative text", &["Chart: A chart", "Photo: (missing)"]),
            section("Narration", &["Voice: Кепт words 中文"]),
        ]
    );
}

#[test]
fn both_documents_carry_the_blocks() {
    let course = course();
    let slide = course.slide("q").expect("slide");
    let page = ReviewPage {
        heading: "1. Quiz".to_owned(),
        jpeg: Vec::new(),
        width: 0,
        height: 0,
        notes: String::new(),
        text: Vec::new(),
        sections: review_sections(&course, &Captions, slide, None, &all(), usize::MAX),
    };
    let pdf = crate::pdf::write_pdf(&course, std::slice::from_ref(&page)).expect("pdf");
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains("(Triggers) Tj"));
    assert!(text.contains("/ActualText"), "the other scripts are drawn");

    let docx = crate::docx::write_docx(&course, &[page]).expect("docx");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).expect("zip");
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("word/document.xml").expect("part"),
        &mut xml,
    )
    .expect("xml");
    assert!(xml.contains(">Answers</w:t>"));
    assert!(xml.contains("Кепт words 中文"));
}

/// One long caption file, counting how often it is asked for.
struct LongCaptions(AtomicUsize);

impl MediaSource for LongCaptions {
    fn get(&self, src: &str) -> MediaFetch {
        if src != "media/long.vtt" {
            return MediaFetch::Missing;
        }
        self.0.fetch_add(1, Ordering::Relaxed);
        let vtt = format!(
            "WEBVTT\n\n00:00.000 --> 00:01.000\n{}\n",
            "word ".repeat(700)
        );
        MediaFetch::Ready(Arc::from(vtt.into_bytes()))
    }
}

#[test]
fn many_references_to_one_long_text_build_no_more_than_the_budget() {
    let audio: Vec<String> = (0..500)
        .map(|i| {
            format!(
                r#"{{"id":"a{i}","kind":{{"type":"audio","src":"media/a.mp3","captions":"media/long.vtt"}},"frame":{{"x":0,"y":0,"w":1,"h":1}}}}"#
            )
        })
        .collect();
    let choices: Vec<String> = (0..10)
        .map(|i| format!(r#"{{"id":"c{i}","text":"C","feedback_layer":"l"}}"#))
        .collect();
    let course = Course::from_json(&format!(
        r#"{{"schema_version":1,"id":"c","title":"C","scenes":[{{"id":"sc","title":"S","slides":[
        {{"id":"q","title":"Q","objects":[{}],
        "question":{{"kind":"multiple_choice","prompt":"P","choices":[{}]}},
        "layers":[{{"id":"l","name":"L","objects":[
          {{"id":"t","kind":{{"type":"text","text":"{}"}},"frame":{{"x":0,"y":0,"w":1,"h":1}}}}
        ]}}]}}]}}]}}"#,
        audio.join(","),
        choices.join(","),
        "long ".repeat(2000),
    ))
    .expect("course");
    let slide = course.slide("q").expect("slide");
    let media = LongCaptions(AtomicUsize::new(0));
    let budget = 30_000;
    let answers_only = ReviewOptions {
        include_answers: true,
        ..ReviewOptions::default()
    };
    let narration_only = ReviewOptions {
        include_narration: true,
        ..ReviewOptions::default()
    };
    for options in [answers_only, narration_only] {
        let sections = review_sections(&course, &media, slide, None, &options, budget);
        let lines: Vec<&str> = sections
            .iter()
            .flat_map(|s| s.lines.iter().map(String::as_str))
            .collect();
        assert_eq!(lines.last(), Some(&LEFT_OUT));
        let built: usize = lines
            .iter()
            .filter(|l| **l != LEFT_OUT)
            .map(|l| l.chars().count())
            .sum();
        assert_eq!(built, budget);
    }
    assert_eq!(
        media.0.load(Ordering::Relaxed),
        1,
        "one clip is read once, however many objects play it"
    );
}

#[test]
fn answers_without_text_and_master_content_are_named() {
    let course = Course::from_json(
        r#"{"schema_version":1,"id":"c","title":"C",
        "masters":[{"id":"m","title":"Master","objects":[
            {"id":"logo","name":"Logo","kind":{"type":"image","src":"media/l.png","alt":"A logo"},"frame":{"x":0,"y":0,"w":10,"h":10}},
            {"id":"help","name":"Help","kind":{"type":"button","label":"Help"},"frame":{"x":0,"y":0,"w":10,"h":10}}
          ],"triggers":[{"when":{"event":"click","object":"help"},"action":{"action":"exit_course"}}]}],
        "scenes":[{"id":"sc","title":"Start","slides":[
          {"id":"q","title":"Q","master":"m","objects":[],
           "question":{"kind":"multiple_choice","prompt":"Which?","choices":[
             {"id":"one","text":"","correct":true,"picture":{"src":"media/1.png","alt":"A red square"}},
             {"id":"two","text":""}
           ]}}
        ]}]}"#,
    )
    .expect("course");
    let slide = course.slide("q").expect("slide");
    let options = ReviewOptions {
        include_triggers: true,
        include_answers: true,
        include_alt_text: true,
        ..ReviewOptions::default()
    };
    let lines: Vec<String> = review_sections(&course, &Captions, slide, None, &options, 10_000)
        .into_iter()
        .flat_map(|s| s.lines)
        .collect();
    for expected in [
        "Exit course when the user clicks Help (from the slide master)",
        "[correct] A red square",
        "[  ] two",
        "Logo: A logo (from the slide master)",
    ] {
        assert!(lines.iter().any(|l| l == expected), "{expected}: {lines:?}");
    }
}

#[test]
fn a_clip_with_captions_only_in_another_language_shows_those() {
    let mut course = course();
    let kind = serde_json::from_value(serde_json::json!({
        "type": "audio", "src": "media/b.mp3", "trim": { "start_ms": 1500 },
        "caption_tracks": [{ "src": "media/a.vtt", "language": "ru" }]
    }))
    .expect("sound");
    course.scenes[0].slides[0].objects[2].kind = kind;
    let slide = course.slide("q").expect("slide");
    let sections = review_sections(&course, &Captions, slide, None, &all(), usize::MAX);
    assert_eq!(
        sections.last(),
        Some(&section("Narration", &["Voice: Кепт words 中文"]))
    );
}

#[test]
fn the_authors_own_menu_and_buttons_are_listed_once() {
    let mut course = course();
    assert!(player_sections(&course, &all()).is_empty());
    course.menu = serde_json::from_value(serde_json::json!({
        "numbered": true,
        "entries": [
            { "id": "m1", "title": "Start" },
            { "id": "m2", "slide": "q", "level": 1 },
            { "id": "m3", "title": "Help", "url": "https://example.com" },
            { "id": "m4", "title": "Secret", "hidden": true }
        ]
    }))
    .unwrap();
    course.player.buttons = serde_json::from_value(serde_json::json!([
        { "id": "b1", "label": "Quiet", "steps": [{ "action": { "action": "stop_all_media" } }] }
    ]))
    .unwrap();
    let sections = player_sections(&course, &all());
    assert_eq!(
        sections[0],
        section(
            "Player menu",
            &["1 Start", "– 1.1 Quiz", "2 Help (https://example.com)",]
        )
    );
    assert_eq!(sections[1].title, "Player buttons");
    assert_eq!(sections[1].lines.len(), 1);
    assert!(sections[1].lines[0].starts_with("Quiet: "));

    let plain = ReviewOptions {
        include_text: false,
        ..ReviewOptions::default()
    };
    assert!(player_sections(&course, &plain).is_empty());
}

#[test]
fn the_authors_own_words_are_escaped_in_both_documents() {
    let mut course = course();
    course.player.buttons = serde_json::from_value(serde_json::json!([
        { "id": "b", "label": "A <b> & \\ (c)\nd", "steps": [
            { "action": { "action": "stop_all_media" } }
        ] }
    ]))
    .expect("buttons");
    let page = ReviewPage {
        heading: "1. Quiz".to_owned(),
        jpeg: Vec::new(),
        width: 0,
        height: 0,
        notes: String::new(),
        text: Vec::new(),
        sections: player_sections(&course, &all()),
    };
    let pdf = crate::pdf::write_pdf(&course, std::slice::from_ref(&page)).expect("pdf");
    let text = String::from_utf8_lossy(&pdf);
    assert!(text.contains(r"A <b> & \\ \(c\)"), "one line of the page");
    let docx = crate::docx::write_docx(&course, &[page]).expect("docx");
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).expect("zip");
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut zip.by_name("word/document.xml").expect("part"),
        &mut xml,
    )
    .expect("xml");
    assert!(
        xml.contains("A &lt;b&gt; &amp; \\ (c)</w:t><w:br/>"),
        "{xml}"
    );
}

#[test]
fn narration_takes_only_captions_of_the_course_language() {
    let said = |language: &str| {
        let json = format!(
            r#"{{"schema_version":1,"id":"c","title":"C","language":"{language}","scenes":[{{"id":"sc","title":"S","slides":[
            {{"id":"s1","title":"One","objects":[
              {{"id":"voice","name":"Voice","kind":{{"type":"audio","src":"media/a.mp3",
                "caption_tracks":[{{"src":"media/a.vtt","language":"de"}}]}},
               "frame":{{"x":0,"y":0,"w":10,"h":10}}}}
            ]}}]}}]}}"#
        );
        let course = Course::from_json(&json).expect("course");
        let slide = course.slide("s1").expect("slide");
        review_sections(&course, &Captions, slide, None, &all(), usize::MAX)
            .iter()
            .any(|section| section.title == "Narration")
    };
    assert!(!said("en"));
    assert!(said("de-AT"));
}
