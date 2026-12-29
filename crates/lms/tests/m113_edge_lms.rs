//! What a learning platform is told in unusual cases.

#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::useless_format
)]

use coursecraft_course::{Course, Severity};
use coursecraft_lms::{
    CmiApi, LmsBridge, Standard,
    strict_adapters::{StrictScorm12Adapter, StrictScorm2004Adapter},
};
use coursecraft_logic::{Input, Player};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Default)]
struct RecordingCmi {
    values: BTreeMap<String, String>,
}

impl CmiApi for RecordingCmi {
    fn initialize(&mut self) -> bool {
        true
    }
    fn get_value(&mut self, key: &str) -> String {
        if key == "cmi.interactions._count" {
            "0".to_owned()
        } else {
            self.values.get(key).cloned().unwrap_or_default()
        }
    }
    fn set_value(&mut self, key: &str, value: &str) -> bool {
        self.values.insert(key.to_owned(), value.to_owned());
        true
    }
    fn commit(&mut self) -> bool {
        true
    }
    fn finish(&mut self) -> bool {
        true
    }
    fn last_error(&mut self) -> String {
        "0".to_owned()
    }
}

fn load(val: serde_json::Value) -> Course {
    let c: Course = serde_json::from_value(val).expect("parse course");
    let errs: Vec<_> = c
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "invalid: {errs:?}");
    c
}

#[test]
fn lms_01_scorm2004_numeric_refused_allows_scientific_notation_causing_406() {
    let c = load(json!({
        "schema_version": 1,
        "id": "num2004",
        "title": "Numeric 2004",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "numeric",
                    "prompt": "Enter 42",
                    "choices": [],
                    "points": 10,
                    "attempts": 0,
                    "numeric_answers": [{ "condition": "equal_to", "value": 42.0 }]
                }
            }]
        }]
    }));
    for entry in [
        "1e5", "1E-3", "1e308", "+42", ".5", "5.", "42", "abc", "NaN", "inf",
    ] {
        let mut p = Player::new(&c).expect("player");
        let mut api = StrictScorm2004Adapter::new();
        let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
        let _ = bridge.start(&mut api, &c);
        let fx = p.handle(&Input::Start);
        let _ = bridge.after_input(&mut api, &c, p.state(), &fx, 100);
        p.handle(&Input::TextEntered {
            text: entry.to_owned(),
        });
        let fx = p.handle(&Input::Submit);
        let warnings = bridge.after_input(&mut api, &c, p.state(), &fx, 1000);
        let written = api.get_value("cmi.interactions.0.learner_response");
        let violations: Vec<_> = api
            .borrow()
            .violations()
            .iter()
            .map(|v| format!("{}: {} ({})", v.rule, v.message, v.element))
            .collect();
        println!(
            "SCORM2004 NUMERIC entry={entry:?} -> written={written:?} warnings={warnings:?} violations={violations:?}"
        );
    }
    // Assert specifically for "1e5"
    let mut p = Player::new(&c).expect("player");
    let mut api = StrictScorm2004Adapter::new();
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut api, &c);
    let fx = p.handle(&Input::Start);
    let _ = bridge.after_input(&mut api, &c, p.state(), &fx, 100);
    p.handle(&Input::TextEntered { text: "1e5".into() });
    let fx = p.handle(&Input::Submit);
    let warnings = bridge.after_input(&mut api, &c, p.state(), &fx, 1000);
    let violations = api.borrow().violations().to_vec();
    assert!(
        warnings.is_empty() && violations.is_empty(),
        "SCORM 2004 rejected numeric entry '1e5': warnings={warnings:?}, violations={violations:?}"
    );
}

#[test]
fn lms_02_scorm12_join_whole_single_pair_over_255_and_utf16_boundary() {
    // 1. DragDrop with one drag item and one target whose IDs are 128 chars each:
    //    pair is "<128>.<128>" = 257 chars (> 255). join_whole lets i==0 through and
    //    truncate_utf16 slices it mid-pair at 255!
    let item_id = "i".repeat(128);
    let target_id = "t".repeat(128);
    let c = load(json!({
        "schema_version": 1,
        "id": "dd255",
        "title": "DD 255",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [
                    {
                        "id": item_id,
                        "name": "Item",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 80, "y": 160, "w": 100, "h": 50 }
                    },
                    {
                        "id": target_id,
                        "name": "Target",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                        "frame": { "x": 400, "y": 160, "w": 100, "h": 50 }
                    }
                ],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "drag_drop",
                    "prompt": "Drag",
                    "choices": [],
                    "points": 10,
                    "attempts": 1,
                    "drag_items": [{ "item": item_id, "target": target_id }],
                    "drop_targets": [target_id]
                }
            }]
        }]
    }));
    let mut p = Player::new(&c).expect("player");
    let mut api = StrictScorm12Adapter::new();
    let mut rec = RecordingCmi::default();
    let mut bridge = LmsBridge::for_standard(Standard::Scorm12);
    let mut bridge_rec = LmsBridge::for_standard(Standard::Scorm12);
    let _ = bridge.start(&mut api, &c);
    let _ = bridge_rec.start(&mut rec, &c);
    let fx = p.handle(&Input::Start);
    let _ = bridge.after_input(&mut api, &c, p.state(), &fx, 100);
    let _ = bridge_rec.after_input(&mut rec, &c, p.state(), &fx, 100);
    p.handle(&Input::DragDropped {
        item: item_id.clone(),
        target: Some(target_id.clone()),
        x: 400.0,
        y: 160.0,
    });
    let fx = p.handle(&Input::Submit);
    let warnings = bridge.after_input(&mut api, &c, p.state(), &fx, 1000);
    let _ = bridge_rec.after_input(&mut rec, &c, p.state(), &fx, 1000);
    let student = rec.get_value("cmi.interactions.0.student_response");
    let pattern = rec.get_value("cmi.interactions.0.correct_responses.0.pattern");
    println!(
        "SCORM12_SINGLE_PAIR_257: student_len={} target_part_len={:?} pattern_len={} warnings={warnings:?}",
        student.len(),
        student.split('.').nth(1).map(str::len),
        pattern.len()
    );

    // 2. SCORM 1.2 WordBank with non-BMP emoji (2 UTF-16 code units per char)
    let emoji_word = "\u{1F600}".repeat(70); // 70 chars = 140 UTF-16 units
    let c_wb = load(json!({
        "schema_version": 1,
        "id": "wb255",
        "title": "WB 255",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "word_bank",
                    "prompt": "Fill",
                    "choices": [],
                    "points": 10,
                    "attempts": 1,
                    "word_bank_text": format!("{{{emoji_word}}} and {{{emoji_word}}}"),
                    "word_bank_distractors": ["ok"]
                }
            }]
        }]
    }));
    let mut pw = Player::new(&c_wb).expect("pw");
    let mut api_w = StrictScorm12Adapter::new();
    let mut rec_w = RecordingCmi::default();
    let mut bw = LmsBridge::for_standard(Standard::Scorm12);
    let mut bw_rec = LmsBridge::for_standard(Standard::Scorm12);
    let _ = bw.start(&mut api_w, &c_wb);
    let _ = bw_rec.start(&mut rec_w, &c_wb);
    let fx = pw.handle(&Input::Start);
    let _ = bw.after_input(&mut api_w, &c_wb, pw.state(), &fx, 100);
    let _ = bw_rec.after_input(&mut rec_w, &c_wb, pw.state(), &fx, 100);
    pw.handle(&Input::WordBankPlaced {
        blank: 0,
        word: Some(0),
    });
    pw.handle(&Input::WordBankPlaced {
        blank: 1,
        word: Some(1),
    });
    let fx = pw.handle(&Input::Submit);
    let wb_warnings = bw.after_input(&mut api_w, &c_wb, pw.state(), &fx, 1000);
    let _ = bw_rec.after_input(&mut rec_w, &c_wb, pw.state(), &fx, 1000);
    let wb_student = rec_w.get_value("cmi.interactions.0.student_response");
    println!(
        "SCORM12_WB_EMOJI: utf16_len={} chars={} commas={} warnings={wb_warnings:?}",
        wb_student.encode_utf16().count(),
        wb_student.chars().count(),
        wb_student.matches(',').count()
    );

    assert_eq!(
        student.split('.').nth(1).map(str::len),
        Some(127),
        "SCORM 1.2 join_whole sliced a 257-char single pair mid-target: len={} target_len={:?}",
        student.len(),
        student.split('.').nth(1).map(str::len)
    );
}

#[test]
fn lms_03_prompt_object_shape_text_omitted_from_scorm2004_description() {
    // Question with prompt_object pointing to a Shape carrying visible text ("Which capital?")
    // and blank question.prompt: question_text() calls object_text_plain(), which returns None
    // for ObjectKind::Shape, so SCORM 2004 description is reported as ""!
    let c = load(json!({
        "schema_version": 1,
        "id": "po-shape",
        "title": "PO Shape",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "Q1",
                "objects": [{
                    "id": "prompt_banner",
                    "name": "Banner",
                    "kind": {
                        "type": "shape",
                        "shape": "rectangle",
                        "fill": "#eeeeee",
                        "text": { "text": "Which capital?", "style": { "font": "Inter", "size": 24, "color": "#1F1F1F", "bold": true } }
                    },
                    "frame": { "x": 80, "y": 40, "w": 600, "h": 60 }
                }],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "",
                    "prompt_object": "prompt_banner",
                    "points": 10,
                    "choices": [
                        { "id": "a", "text": "Paris", "correct": true },
                        { "id": "b", "text": "Lyon", "correct": false }
                    ]
                }
            }]
        }]
    }));
    let mut p = Player::new(&c).expect("p");
    let mut rec = RecordingCmi::default();
    let mut bridge = LmsBridge::for_standard(Standard::Scorm2004);
    let _ = bridge.start(&mut rec, &c);
    let fx = p.handle(&Input::Start);
    let _ = bridge.after_input(&mut rec, &c, p.state(), &fx, 100);
    p.handle(&Input::SelectChoice { choice: "a".into() });
    let fx = p.handle(&Input::Submit);
    let _ = bridge.after_input(&mut rec, &c, p.state(), &fx, 1000);
    let desc = rec.get_value("cmi.interactions.0.description");
    println!("SCORM2004_SHAPE_PROMPT_OBJECT_DESCRIPTION: {desc:?}");
    assert_eq!(
        desc, "Which capital?",
        "prompt_object Shape text was dropped from LMS description!"
    );
}
