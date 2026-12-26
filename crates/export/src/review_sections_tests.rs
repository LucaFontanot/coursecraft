//! The optional blocks of a review page.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;

use coursecraft_course::Course;
use coursecraft_render::{MediaFetch, MediaSource};

use crate::pages::{ReviewOptions, ReviewPage};
use crate::review_sections::{ReviewSection, review_sections};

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
    let sections = review_sections(&course, &Captions, slide, None, &ReviewOptions::default());
    assert!(sections.is_empty(), "{sections:?}");
}

#[test]
fn each_option_adds_its_block() {
    let course = course();
    let slide = course.slide("q").expect("slide");
    assert_eq!(
        review_sections(&course, &Captions, slide, None, &all()),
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
        sections: review_sections(&course, &Captions, slide, None, &all()),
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
