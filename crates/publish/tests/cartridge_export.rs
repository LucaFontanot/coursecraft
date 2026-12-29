//! Regression tests for Common Cartridge (`.imscc`) export and `cartridge_notes`.

use std::collections::HashMap;
use std::sync::Arc;

use coursecraft_course::Course;
use coursecraft_publish::{
    CartridgeLoss, PackageFile, PackageInput, PackageStandard, build_package_standard,
    cartridge_notes,
};
use serde_json::{Value as Json, json};

fn obj(id: &str, kind: Json) -> Json {
    json!({
        "id": id,
        "name": id,
        "kind": kind,
        "frame": { "x": 10, "y": 10, "w": 300, "h": 60 }
    })
}

fn text(id: &str, s: &str) -> Json {
    obj(id, json!({ "type": "text", "text": s }))
}

fn slide(id: &str, title: &str, objects: Json) -> Json {
    json!({ "id": id, "title": title, "objects": objects })
}

fn choice(id: &str, s: &str, correct: bool) -> Json {
    json!({ "id": id, "text": s, "correct": correct })
}

fn parse_course(v: Json) -> Course {
    Course::from_json(&v.to_string()).expect("valid course json")
}

fn build_cc(course: &Course, media: &dyn Fn(&str) -> Option<Arc<[u8]>>) -> Vec<PackageFile> {
    let json = course.to_json_compact().expect("json");
    build_package_standard(
        &PackageInput {
            course,
            course_json: &json,
            player_files: &[],
            media,
            transcoder: None,
            progress: None,
            cancel: None,
        },
        PackageStandard::Cartridge,
    )
    .expect("cartridge build")
}

fn files_map(files: Vec<PackageFile>) -> HashMap<String, String> {
    files
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.bytes).into_owned()))
        .collect()
}

#[test]
fn charts_export_as_accessible_tables() {
    let column_chart = obj(
        "chart_1",
        json!({
            "type": "chart",
            "chart_kind": "column",
            "title": "Q1 Revenue",
            "category_axis_title": "Region",
            "categories": ["North", "South"],
            "series": [{ "name": "Sales", "values": [40.0, 60.0] }]
        }),
    );
    let pie_chart = obj(
        "chart_2",
        json!({
            "type": "chart",
            "chart_kind": "pie",
            "title": "Share",
            "categories": ["Alpha", "Beta"],
            "series": [{ "name": "Count", "values": [1.0, 3.0] }]
        }),
    );
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "chart-cc",
        "title": "Chart Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "scenes": [{
            "id": "s1",
            "title": "Results",
            "slides": [
                slide("sl1", "Overview", json!([text("t1", "Intro"), column_chart.clone()])),
                slide("sl2", "Chart Only", json!([pie_chart]))
            ]
        }]
    }));

    assert!(cartridge_notes(&c).is_empty());
    let files = files_map(build_cc(&c, &|_| None));
    let page1 = &files["pages/001.html"];
    assert!(page1.contains("<caption>Q1 Revenue</caption>"), "{page1}");
    assert!(
        page1.contains("Region") && page1.contains("Sales"),
        "{page1}"
    );
    assert!(page1.contains("North") && page1.contains("40"), "{page1}");

    let page2 = &files["pages/002.html"];
    assert!(page2.contains("<caption>Share</caption>"), "{page2}");
    assert!(page2.contains("Alpha") && page2.contains("25%"), "{page2}");
    assert!(page2.contains("Beta") && page2.contains("75%"), "{page2}");
}

#[test]
fn question_penalty_warns_scoring_loss() {
    let mut mc = slide("q1", "Penalty MC", json!([]));
    mc["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Pick right",
        "points": 10,
        "penalty": 5,
        "attempts": 0,
        "choices": [choice("a", "Right", true), choice("b", "Wrong", false)]
    });
    let mut matching = slide("q2", "Penalty Matching", json!([]));
    matching["question"] = json!({
        "kind": "matching",
        "prompt": "Match pairs",
        "choices": [],
        "points": 10,
        "penalty": 2,
        "attempts": 0,
        "pairs": [
            { "id": "p1", "left": "A", "right": "1" },
            { "id": "p2", "left": "B", "right": "2" }
        ]
    });
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "pen-cc",
        "title": "Penalty Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "scenes": [{ "id": "s1", "title": "Quiz", "slides": [mc, matching] }]
    }));

    let notes = cartridge_notes(&c);
    let scoring = notes
        .iter()
        .find(|n| n.loss == CartridgeLoss::Scoring)
        .map(|n| n.slides.clone())
        .unwrap_or_default();
    assert_eq!(scoring, vec!["Penalty MC", "Penalty Matching"]);
}

#[test]
fn bank_draw_never_excludes_slides_and_draw_group_peers() {
    let mut q_keep = slide("q_keep", "Active Question", json!([]));
    q_keep["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Keep me",
        "choices": [choice("a", "Yes", true), choice("b", "No", false)]
    });
    let mut q_never = slide("q_never", "Excluded Question", json!([]));
    q_never["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Retired question",
        "draw_group": "grp_retired",
        "choices": [choice("a", "Yes", true), choice("b", "No", false)]
    });
    let mut q_peer = slide("q_peer", "Group Peer", json!([]));
    q_peer["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Retired group peer",
        "draw_group": "grp_retired",
        "choices": [choice("a", "Yes", true), choice("b", "No", false)]
    });
    let mut draw = slide("d1", "Draw", json!([]));
    draw["draw"] = json!({
        "bank": "bank1",
        "count": 1,
        "never": ["q_never"]
    });
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "bank-never-cc",
        "title": "Bank Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "banks": [{ "id": "bank1", "title": "Bank 1", "slides": [q_keep, q_never, q_peer] }],
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [draw] }]
    }));

    let files = files_map(build_cc(&c, &|_| None));
    let xml = &files["quiz1/assessment.xml"];
    assert!(xml.contains("Keep me"));
    assert!(!xml.contains("Retired question"));
    assert!(!xml.contains("Retired group peer"));
}

#[test]
fn question_prefers_slide_object_text_over_legacy_fields() {
    let mut q_slide = slide(
        "q1",
        "Styled Question",
        json!([
            text("p_box", "What is the boiling point of water?"),
            text("c_a", "100 degrees C"),
            text("c_b", "0 degrees C"),
        ]),
    );
    q_slide["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Old draft prompt",
        "prompt_object": "p_box",
        "choices": [
            { "id": "a", "text": "Old draft A", "object": "c_a", "correct": true },
            { "id": "b", "text": "Old draft B", "object": "c_b", "correct": false }
        ]
    });
    let mut tf_slide = slide(
        "q2",
        "Edited TF",
        json!([text("tf_a", "Agree"), text("tf_b", "Disagree")]),
    );
    tf_slide["question"] = json!({
        "kind": "true_false",
        "prompt": "Statement",
        "choices": [
            { "id": "t", "text": "True", "object": "tf_a", "correct": true },
            { "id": "f", "text": "False", "object": "tf_b", "correct": false }
        ]
    });
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "obj-q-cc",
        "title": "Object Question Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [q_slide, tf_slide] }]
    }));

    let files = files_map(build_cc(&c, &|_| None));
    let xml = &files["quiz1/assessment.xml"];
    assert!(xml.contains("What is the boiling point of water?"));
    assert!(xml.contains("100 degrees C"));
    assert!(!xml.contains("Old draft prompt"));
    assert!(!xml.contains("Old draft A"));
    // Because the slide objects say Agree / Disagree, it must export as multiple_choice, not true_false.
    assert!(xml.contains("Agree") && xml.contains("Disagree"));
    assert!(!xml.contains("cc.true_false.v0p1"));
}

#[test]
fn pick_on_slide_image_choices_keep_images_in_cartridge() {
    let mut q_slide = slide(
        "q_img",
        "Pick the cat",
        json!([
            obj(
                "img_cat",
                json!({ "type": "image", "src": "cat.png", "alt": "Cat" })
            ),
            obj(
                "img_dog",
                json!({ "type": "image", "src": "dog.png", "alt": "Dog" })
            ),
        ]),
    );
    q_slide["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Which picture shows a cat?",
        "pick_on_slide": true,
        "choices": [
            { "id": "a", "text": "", "object": "img_cat", "correct": true },
            { "id": "b", "text": "", "object": "img_dog", "correct": false }
        ]
    });
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "pick-img-cc",
        "title": "Image Pick Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [q_slide] }]
    }));

    let files = files_map(build_cc(&c, &|src| match src {
        "cat.png" | "dog.png" => Some(Arc::from(b"\x89PNG".as_slice())),
        _ => None,
    }));
    let xml = &files["quiz1/assessment.xml"];
    assert!(files.contains_key("media/cat.png"));
    assert!(files.contains_key("media/dog.png"));
    assert!(xml.contains("media/cat.png"));
    assert!(xml.contains("media/dog.png"));
}

#[test]
fn cartridge_notes_reports_table_links_and_variables_and_question_variables() {
    let table_obj = obj(
        "tbl1",
        json!({
            "type": "table",
            "columns": [200.0],
            "rows": [{
                "height": 40.0,
                "cells": [{
                    "text": "Score: %Total% (Go next)",
                    "runs": [
                        { "text": "Score: %Total% " },
                        { "text": "(Go next)", "link": { "type": "slide", "slide": "sl2" } }
                    ]
                }]
            }]
        }),
    );
    let mut q_slide = slide("sl2", "Var Question", json!([]));
    q_slide["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Hello %Learner%, pick %Right%",
        "attempts": 0,
        "choices": [choice("a", "%Right%", true), choice("b", "Other", false)]
    });
    let mut pair_slide = slide("sl3", "Var Matching", json!([]));
    pair_slide["question"] = json!({
        "kind": "matching",
        "prompt": "Match",
        "choices": [],
        "attempts": 0,
        "pairs": [{ "id": "p1", "left": "%Learner%", "right": "Done" }]
    });
    let mut wb_slide = slide("sl4", "Var WordBank", json!([]));
    wb_slide["question"] = json!({
        "kind": "word_bank",
        "prompt": "Fill in",
        "choices": [],
        "attempts": 0,
        "word_bank_text": "Hello %Learner%, pick {yes}."
    });
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "tbl-var-cc",
        "title": "Table and Var Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "Total", "value": 0 },
            { "name": "Learner", "value": "Guest" },
            { "name": "Right", "value": "Yes" }
        ],
        "scenes": [{
            "id": "s1",
            "title": "Scene",
            "slides": [
                slide("sl1", "Table Slide", json!([table_obj])),
                q_slide,
                pair_slide,
                wb_slide
            ]
        }]
    }));

    let notes = cartridge_notes(&c);
    let var_slides = notes
        .iter()
        .find(|n| n.loss == CartridgeLoss::Variable)
        .map(|n| n.slides.clone())
        .unwrap_or_default();
    let interaction_slides = notes
        .iter()
        .find(|n| n.loss == CartridgeLoss::Interaction)
        .map(|n| n.slides.clone())
        .unwrap_or_default();

    assert_eq!(
        var_slides,
        vec![
            "Table Slide",
            "Var Question",
            "Var Matching",
            "Var WordBank"
        ]
    );
    assert_eq!(interaction_slides, vec!["Table Slide"]);
}

#[test]
fn askable_typed_question_input_object_does_not_warn_input_loss() {
    let mut fib = slide(
        "q_fib",
        "Capital Question",
        json!([obj(
            "entry_1",
            json!({ "type": "text_entry", "variable": "Ans" })
        )]),
    );
    fib["question"] = json!({
        "kind": "fill_in",
        "prompt": "Capital of France?",
        "choices": [],
        "input_object": "entry_1",
        "attempts": 0,
        "accepted": ["Paris"]
    });
    let mut num = slide(
        "q_num",
        "Exact Number",
        json!([obj(
            "entry_2",
            json!({ "type": "text_entry", "variable": "Num" })
        )]),
    );
    num["question"] = json!({
        "kind": "numeric",
        "prompt": "2 + 2 =",
        "choices": [],
        "input_object": "entry_2",
        "attempts": 0,
        "numeric_answers": [{ "condition": "equal_to", "value": 4.0 }]
    });
    let mut essay = slide(
        "q_essay",
        "Essay Question",
        json!([obj(
            "entry_3",
            json!({ "type": "text_entry", "variable": "Essay" })
        )]),
    );
    essay["question"] = json!({
        "kind": "essay",
        "prompt": "Explain",
        "choices": [],
        "input_object": "entry_3",
        "attempts": 0
    });
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "typed-input-cc",
        "title": "Typed Input Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [
            { "name": "Ans", "value": "" },
            { "name": "Num", "value": "" },
            { "name": "Essay", "value": "" }
        ],
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [fib, num, essay] }]
    }));

    let notes = cartridge_notes(&c);
    let input_slides = notes
        .iter()
        .find(|n| n.loss == CartridgeLoss::Input)
        .map(|n| n.slides.clone())
        .unwrap_or_default();
    assert_eq!(input_slides, vec!["Essay Question"]);
}

#[test]
fn extra_caption_tracks_export_and_time_limits_warn() {
    let mut q_slide = slide("q_timed", "Timed Question", json!([]));
    q_slide["question"] = json!({
        "kind": "multiple_choice",
        "prompt": "Answer quickly",
        "time_limit_s": 30,
        "attempts": 0,
        "choices": [choice("a", "Yes", true), choice("b", "No", false)]
    });
    let media_slide = slide(
        "sl_media",
        "Multi Captions",
        json!([
            obj(
                "v1",
                json!({
                    "type": "video",
                    "src": "clip.mp4",
                    "captions": "en.vtt",
                    "caption_tracks": [
                        { "src": "es.vtt", "language": "es", "name": "Español" }
                    ]
                })
            ),
            obj(
                "a1",
                json!({
                    "type": "audio",
                    "src": "voice.mp3",
                    "captions": "en.vtt",
                    "caption_tracks": [
                        { "src": "es.vtt", "language": "es", "name": "Español" }
                    ]
                })
            )
        ]),
    );
    let c = parse_course(json!({
        "schema_version": 1,
        "id": "captions-time-cc",
        "title": "Captions and Time Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [q_slide, media_slide] }]
    }));

    let notes = cartridge_notes(&c);
    let time_slides = notes
        .iter()
        .find(|n| n.loss == CartridgeLoss::TimeLimit)
        .map(|n| n.slides.clone())
        .unwrap_or_default();
    assert_eq!(time_slides, vec!["Timed Question"]);

    let files = files_map(build_cc(&c, &|src| match src {
        "clip.mp4" => Some(Arc::from(b"mp4".as_slice())),
        "voice.mp3" => Some(Arc::from(b"mp3".as_slice())),
        "en.vtt" => Some(Arc::from(
            b"WEBVTT\n\n00:00.000 --> 00:01.000\nHello\n".as_slice(),
        )),
        "es.vtt" => Some(Arc::from(
            b"WEBVTT\n\n00:00.000 --> 00:01.000\nHola\n".as_slice(),
        )),
        _ => None,
    }));
    let page = &files["pages/001.html"];
    assert!(files.contains_key("media/en.vtt"));
    assert!(files.contains_key("media/es.vtt"));
    assert_eq!(
        page.matches(
            "<track kind=\"captions\" src=\"../media/es.vtt\" srclang=\"es\" label=\"Español\">"
        )
        .count(),
        2,
        "expected Spanish track on both video and audio:\n{page}"
    );

    // Course-level quiz time_limit_s also reports CartridgeLoss::TimeLimit.
    let c_quiz = parse_course(json!({
        "schema_version": 1,
        "id": "quiz-time-cc",
        "title": "Quiz Time Course",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [],
        "quiz": { "passing_percent": 80, "time_limit_s": 600 },
        "scenes": [{ "id": "s1", "title": "Scene", "slides": [slide("sl1", "Intro", json!([text("t", "Hi")]))] }]
    }));
    let quiz_notes = cartridge_notes(&c_quiz);
    assert!(
        quiz_notes
            .iter()
            .any(|n| n.loss == CartridgeLoss::TimeLimit && n.slides.is_empty()),
        "expected course-level TimeLimit note, got: {quiz_notes:?}"
    );
}
