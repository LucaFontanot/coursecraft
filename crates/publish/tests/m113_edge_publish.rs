//! Embedded fonts keep every character answer review shows.

#![allow(
    clippy::cognitive_complexity,
    clippy::bool_assert_comparison,
    clippy::approx_constant,
    clippy::collapsible_if,
    clippy::useless_format
)]

use coursecraft_course::{Course, Severity};
use coursecraft_publish::{PackageFile, PackageInput, PackageStandard, build_package_standard};
use serde_json::json;
use skrifa::{FontRef, MetadataProvider};
use std::sync::Arc;

#[test]
fn publish_01_font_subsetting_right_answer_text_coverage() {
    let ttf_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../open-fonts/fonts/lato/regular.ttf");
    let font_bytes: Arc<[u8]> = Arc::from(std::fs::read(&ttf_path).expect("read lato"));

    // Course with embedded theme font "MySerif", while answers use "Inter" so answer_family != theme_body.
    // Includes Numeric (all conditions), Matching, Sequence, WordBank, DragDrop with unique glyphs!
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "sub-test",
        "title": "Sub",
        "language": "de-DE",
        "theme": {
            "accent": "#2F6FEB",
            "background": "#FFFFFF",
            "text": "#1F1F1F",
            "font": "MySerif"
        },
        "fonts": [{
            "family": "MySerif",
            "style": "regular",
            "src": "fonts/myserif.ttf"
        }],
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [
                {
                    "id": "s_num",
                    "title": "Num",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "numeric",
                        "prompt": "N",
                        "choices": [],
                        "points": 10,
                        "answer_style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false },
                        "numeric_answers": [
                            { "condition": "between", "value": 1.5, "upper": 2.5 },
                            { "condition": "greater_than_or_equal", "value": 3.0 },
                            { "condition": "less_than_or_equal", "value": 4.0 },
                            { "condition": "not_equal_to", "value": 5.0 }
                        ]
                    }
                },
                {
                    "id": "s_seq",
                    "title": "Seq",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "sequence",
                        "prompt": "S",
                        "points": 10,
                        "answer_style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false },
                        "choices": [
                            { "id": "c1", "text": "ZebraQux", "correct": false },
                            { "id": "c2", "text": "WombatJaz", "correct": false }
                        ]
                    }
                },
                {
                    "id": "s_wb",
                    "title": "WB",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "word_bank",
                        "prompt": "W",
                        "choices": [],
                        "points": 10,
                        "answer_style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false },
                        "word_bank_text": "The {Xylophone} and {Quartz}",
                        "word_bank_distractors": ["Other"]
                    }
                },
                {
                    "id": "s_match",
                    "title": "M",
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "matching",
                        "prompt": "M",
                        "choices": [],
                        "points": 10,
                        "answer_style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false },
                        "pairs": [
                            { "id": "p1", "left": "L1", "right": "Jukebox" },
                            { "id": "p2", "left": "L2", "right": "Sphinx" }
                        ]
                    }
                },
                {
                    "id": "s_dd",
                    "title": "DD",
                    "objects": [
                        {
                            "id": "d1",
                            "name": "ItemX",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc", "text": { "text": "Quirk", "style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false } } },
                            "frame": { "x": 80, "y": 160, "w": 120, "h": 50 }
                        },
                        {
                            "id": "t1",
                            "name": "TargetY",
                            "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee", "text": { "text": "Fjord", "style": { "font": "Inter", "size": 20, "color": "#1F1F1F", "bold": false } } },
                            "frame": { "x": 400, "y": 160, "w": 120, "h": 50 }
                        }
                    ],
                    "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                    "question": {
                        "kind": "drag_drop",
                        "prompt": "D",
                        "choices": [],
                        "points": 10,
                        "drag_items": [{ "item": "d1", "target": "t1" }],
                        "drop_targets": ["t1"]
                    }
                }
            ]
        }]
    }))
    .expect("parse");
    let errs: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "invalid: {errs:?}");

    let player = [PackageFile {
        path: "index.html".to_owned(),
        bytes: Arc::from(b"<html><head></head><body></body></html>".as_slice()),
    }];
    let json_text = course.to_json_compact().expect("json");
    let media = |src: &str| -> Option<Arc<[u8]>> {
        if src == "fonts/myserif.ttf" {
            Some(Arc::clone(&font_bytes))
        } else {
            None
        }
    };
    let files = build_package_standard(
        &PackageInput {
            course: &course,
            course_json: &json_text,
            player_files: &player,
            media: &media,
            transcoder: None,
            progress: None,
            cancel: None,
        },
        PackageStandard::Web,
    )
    .expect("publish");
    let out_font = files
        .iter()
        .find(|f| f.path == "media/fonts/myserif.ttf")
        .expect("subset font");
    println!(
        "FONT_SUBSET: orig_bytes={} subset_bytes={}",
        font_bytes.len(),
        out_font.bytes.len()
    );
    let orig_ref = FontRef::new(&font_bytes).expect("orig font");
    let sub_ref = FontRef::new(&out_font.bytes).expect("sub font");
    let orig_cmap = orig_ref.charmap();
    let sub_cmap = sub_ref.charmap();

    let expected_review_chars = format!(
        "{},12345.0–≥≤≠ZebraQuxWombatJazXylophoneQuartzJukeboxSphinxQuirk→Fjord;",
        course.chrome_string("correctAnswer")
    );
    let mut missing = Vec::new();
    for ch in expected_review_chars.chars() {
        if ch.is_whitespace() || ch == '{' || ch == '}' {
            continue;
        }
        if orig_cmap.map(ch).is_some() && sub_cmap.map(ch).is_none() {
            missing.push(ch);
        }
    }
    println!(
        "SUBSET_MISSING_CHARS: {missing:?} (de-DE correctAnswer={:?})",
        course.chrome_string("correctAnswer")
    );
    assert!(
        missing.is_empty(),
        "subset font dropped needed review glyphs: {missing:?}"
    );
}
