//! Regression tests for SCORM Rise packages, QTI 1.2 ordering, static HTML run limits,
//! HTML sanitization, and hostile archives.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use coursecraft_course::{Action, Course, Event, ObjectKind, QuestionKind, Severity};
use coursecraft_scorm_import::{
    ImportKind, Limits, ScormImportError, import_scorm, import_scorm_with_limits,
};
use craft_zip::{Compression, Writer};
use serde_json::{Value, json};

const DATA: &str = "scormcontent/runtime-data.js";
const LAUNCH_PAGE: &[u8] = b"<html><head></head><body><script>boot()</script></body></html>";

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = Writer::new();
    for (name, bytes) in files {
        w.add(name, bytes, Compression::Deflated).unwrap();
    }
    w.finish().unwrap()
}

fn manifest_with(items: &str, resources: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<manifest identifier="m" xmlns="http://www.imsproject.org/xsd/imscp_rootv1p1p2"
  xmlns:adlcp="http://www.adlnet.org/xsd/adlcp_rootv1p2">
  <metadata><schema>ADL SCORM</schema><schemaversion>1.2</schemaversion></metadata>
  <organizations default="o">
    <organization identifier="o">
      <title>Test Course</title>
      {items}
    </organization>
  </organizations>
  <resources>{resources}</resources>
</manifest>"#
    )
}

fn rise_runtime(data: &Value) -> Vec<u8> {
    let json = serde_json::to_vec(data).unwrap();
    format!("__jsonp(\"runtime-data.js\",\"{}\")", STANDARD.encode(json)).into_bytes()
}

fn rise_pkg(data: &Value, extra: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = manifest_with(
        r#"<item identifier="i1" identifierref="r1"><title>Launch</title><adlcp:masteryscore>75</adlcp:masteryscore></item>"#,
        r#"<resource identifier="r1" type="webcontent" adlcp:scormtype="sco" href="scormcontent/index.html"/>"#,
    );
    let rt = rise_runtime(data);
    let mut files: Vec<(&str, &[u8])> = vec![
        ("imsmanifest.xml", manifest.as_bytes()),
        ("scormcontent/index.html", LAUNCH_PAGE),
        (DATA, &rt),
    ];
    files.extend_from_slice(extra);
    zip(&files)
}

fn valid_png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&[0, 0, 0, 13]);
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&[0u8; 32]);
    v
}

const VALID_MP4: &[u8] = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2";
const VALID_MP3: &[u8] = b"ID3\x03\x00\x00\x00\x00\x00\x00\xff\xfb\x90\x00";

fn assert_course_valid(course: &Course) {
    let errs: Vec<_> = course
        .validate()
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .collect();
    assert!(errs.is_empty(), "validation errors: {errs:#?}");
}

#[test]
fn qti12_ordered_question_ignores_non_scoring_and_negated_conditions() {
    let qti = r#"<?xml version="1.0" encoding="UTF-8"?>
<questestinterop>
  <item ident="seq1" title="Steps">
    <presentation>
      <material><mattext>Put the steps in order</mattext></material>
      <response_lid ident="R" rcardinality="Ordered">
        <render_choice>
          <response_label ident="a"><material><mattext>Second</mattext></material></response_label>
          <response_label ident="b"><material><mattext>First</mattext></material></response_label>
        </render_choice>
      </response_lid>
    </presentation>
    <resprocessing>
      <respcondition>
        <conditionvar>
          <varequal respident="R" index="1">b</varequal>
          <varequal respident="R" index="2">a</varequal>
          <not><varequal respident="R" index="1">a</varequal></not>
        </conditionvar>
        <setvar action="Set">1</setvar>
      </respcondition>
      <respcondition>
        <conditionvar>
          <varequal respident="R" index="1">a</varequal>
          <varequal respident="R" index="2">b</varequal>
        </conditionvar>
        <setvar action="Set">0</setvar>
      </respcondition>
      <respcondition>
        <conditionvar>
          <varequal respident="R" index="1">a</varequal>
        </conditionvar>
        <displayfeedback feedbacktype="Response" linkrefid="hint"/>
      </respcondition>
    </resprocessing>
  </item>
</questestinterop>"#;
    let manifest = manifest_with(
        r#"<item identifier="i1" identifierref="r1"><title>Quiz</title></item>"#,
        r#"<resource identifier="r1" type="imsqti_xmlv1p2" href="q.xml"/>"#,
    );
    let bytes = zip(&[
        ("imsmanifest.xml", manifest.as_bytes()),
        ("q.xml", qti.as_bytes()),
    ]);
    let imported = import_scorm(&bytes, "QTI").unwrap();
    assert_course_valid(&imported.course);
    let seq = imported
        .course
        .slides()
        .filter_map(|s| s.question.as_ref())
        .find(|q| q.kind == QuestionKind::Sequence)
        .expect("ordered question with feedback conditions should import as sequence");
    let texts: Vec<&str> = seq.choices.iter().map(|c| c.text.as_str()).collect();
    assert_eq!(texts, ["First", "Second"]);
}

#[test]
fn static_html_splits_slides_at_run_limit() {
    // 1. Single paragraph with >1,000 inline runs fitting within one slide height.
    let mut inline_body = String::from("<html><body><h1>Inline Runs</h1><p>");
    for _ in 0..505 {
        inline_body.push_str("<b>a</b><i>b</i>");
    }
    inline_body.push_str("</p></body></html>");

    // 2. Many short paragraphs whose newline separator runs push total runs over 1,000.
    let mut para_body = String::from("<html><body><h1>Many Paragraphs</h1>");
    for _ in 0..505 {
        para_body.push_str("<p>a</p>");
    }
    para_body.push_str("</body></html>");

    for body in [&inline_body, &para_body] {
        let manifest = manifest_with(
            r#"<item identifier="i1" identifierref="r1"><title>Static</title></item>"#,
            r#"<resource identifier="r1" type="webcontent" href="page.html"/>"#,
        );
        let bytes = zip(&[
            ("imsmanifest.xml", manifest.as_bytes()),
            ("page.html", body.as_bytes()),
        ]);
        let imported = import_scorm(&bytes, "Static").unwrap();
        assert_course_valid(&imported.course);
        assert!(imported.course.scenes[0].slides.len() >= 2);
        for slide in imported.course.slides() {
            for obj in &slide.objects {
                if let ObjectKind::Text { runs, .. } = &obj.kind {
                    assert!(runs.len() <= 1_000, "run count {}", runs.len());
                }
            }
        }
    }
}

#[test]
fn rise_tabs_and_accordion_report_omits_blocks_dropped_by_slide_limit() {
    for variant in ["tabs", "accordion"] {
        let data = json!({
            "course": {
                "title": "Bounded Rise",
                "lessons": [{
                    "type": "blocks",
                    "title": "Lesson One",
                    "items": [
                        {
                            "type": "text",
                            "variant": "paragraph",
                            "items": [{ "paragraph": "<p>Slide one text.</p>" }]
                        },
                        {
                            "type": "interactive",
                            "variant": variant,
                            "items": [
                                { "heading": "<p>A</p>", "paragraph": "<p>Body A</p>" },
                                { "heading": "<p>B</p>", "paragraph": "<p>Body B</p>" }
                            ]
                        }
                    ]
                }]
            }
        });
        let limits = Limits {
            max_slides: 1,
            ..Limits::default()
        };
        let imported = import_scorm_with_limits(&rise_pkg(&data, &[]), "Fallback", limits).unwrap();
        assert_course_valid(&imported.course);
        let actual_tab_slides = imported
            .course
            .slides()
            .filter(|s| !s.layers.is_empty())
            .count();
        assert_eq!(actual_tab_slides, 0, "{variant}");
        assert!(
            !imported
                .report
                .notes
                .iter()
                .any(|n| n.detail.contains("tabs or accordion blocks became slides")),
            "{variant}: {:?}",
            imported.report.notes
        );
        assert!(
            !imported
                .report
                .notes
                .iter()
                .any(|n| n.detail.contains("had nothing that can be imported")),
            "{variant}: {:?}",
            imported.report.notes
        );
    }
}

#[test]
fn rise_tab_heading_with_nbsp_runs_imports_as_slides() {
    let data = json!({
        "course": {
            "title": "Sample Rise Course",
            "lessons": [{
                "type": "blocks",
                "title": "Lesson One",
                "items": [
                    {
                        "type": "text",
                        "variant": "paragraph",
                        "items": [{ "paragraph": "<p>Important course content.</p>" }]
                    },
                    {
                        "type": "interactive",
                        "variant": "tabs",
                        "items": [
                            {
                                "heading": "<p><b>\u{00a0}</b><i>\u{00a0}</i><b>\u{00a0}</b></p>",
                                "paragraph": "<p>First tab body</p>"
                            },
                            {
                                "heading": "<p>Second Tab</p>",
                                "paragraph": "<p>Second tab body</p>"
                            }
                        ]
                    }
                ]
            }]
        }
    });
    let imported = import_scorm(&rise_pkg(&data, &[]), "Fallback").unwrap();
    assert_course_valid(&imported.course);
    let has_web = imported
        .course
        .slides()
        .flat_map(|s| &s.objects)
        .any(|o| matches!(o.kind, ObjectKind::Web { .. }));
    assert!(!has_web, "notes={:#?}", imported.report.notes);
}

#[test]
fn rise_control_chars_in_text_and_titles_validate() {
    let data = json!({
        "course": {
            "title": "Course\u{0007}Title",
            "description": "<p>Desc\u{0000}text\u{001b}[31mred</p>",
            "lessons": [{
                "type": "blocks",
                "title": "Lesson\u{0007}One",
                "items": [
                    {
                        "type": "text",
                        "variant": "heading paragraph",
                        "items": [{ "heading": "<p>Head\u{0000}ing</p>", "paragraph": "<p>Body\u{0007}text</p>" }]
                    },
                    {
                        "type": "interactive",
                        "variant": "tabs",
                        "items": [
                            { "heading": "<p>Tab\u{0007}1</p>", "paragraph": "<p>Tab body\u{0000}1</p>" }
                        ]
                    },
                    {
                        "type": "knowledgeCheck",
                        "variant": "multipleChoice",
                        "items": [{
                            "type": "FILL_IN_THE_BLANK",
                            "title": "Fill\u{0007}blank",
                            "answers": [
                                { "title": "Ans\u{0000}1", "correct": true, "feedback": "Good\u{001b}!" },
                                { "title": "Ans\u{0007}2", "correct": false, "feedback": "Bad\u{0007}!" }
                            ]
                        }]
                    }
                ]
            }]
        }
    });
    let imported = import_scorm(&rise_pkg(&data, &[]), "Fallback").unwrap();
    assert_course_valid(&imported.course);
    let has_web = imported
        .course
        .slides()
        .flat_map(|s| &s.objects)
        .any(|o| matches!(o.kind, ObjectKind::Web { .. }));
    assert!(!has_web, "notes={:#?}", imported.report.notes);
}

#[test]
fn rise_course_blocks_questions_and_media_import_and_roundtrip() {
    let data = json!({
        "labelSet": { "iso639Code": "fr" },
        "course": {
            "title": "<b>Complete</b> Rise <i>Course</i>",
            "description": "<p>Welcome to the course.</p>",
            "color": "#1a73e8",
            "coverImage": { "media": { "image": { "key": "cover.png" } } },
            "media": { "image": { "key": "logo.png" } },
            "lessons": [
                {
                    "type": "section",
                    "title": "Part One: Basics",
                    "items": []
                },
                {
                    "type": "blocks",
                    "title": "Content Lesson",
                    "items": [
                        {
                            "type": "text",
                            "variant": "heading paragraph",
                            "items": [{
                                "heading": "<p>Overview</p>",
                                "paragraph": "<p>First paragraph with <strong>bold</strong>, <em>italic</em>, and <a href=\"https://example.org/docs\">a link</a>.</p>"
                            }]
                        },
                        {
                            "type": "quote",
                            "variant": "quote",
                            "items": [{
                                "quote": "<p>Measure twice, cut once.</p>",
                                "author": "<p>Carpenter</p>"
                            }]
                        },
                        {
                            "type": "list",
                            "variant": "bulleted",
                            "items": [
                                { "paragraph": "<p>Bullet A</p>" },
                                { "paragraph": "<p>Bullet B</p>" }
                            ]
                        },
                        {
                            "type": "list",
                            "variant": "numbered",
                            "items": [
                                { "paragraph": "<p>Step One</p>" },
                                { "paragraph": "<p>Step Two</p>" },
                                { "paragraph": "<p>Step Three</p>" }
                            ]
                        },
                        {
                            "type": "divider",
                            "variant": "continue",
                            "items": [{ "type": "completeBlock" }]
                        },
                        {
                            "type": "image",
                            "variant": "centered",
                            "items": [{
                                "media": { "image": { "key": "rise/stock/pic.png", "crushedKey": "photo.png" } },
                                "caption": "<p>A photo caption</p>"
                            }]
                        },
                        {
                            "type": "multimedia",
                            "variant": "video",
                            "items": [{
                                "media": { "video": { "key": "demo.mp4" } },
                                "caption": "<p>Demo video</p>"
                            }]
                        },
                        {
                            "type": "multimedia",
                            "variant": "audio",
                            "items": [{
                                "media": { "audio": { "key": "voice.mp3" } },
                                "caption": "<p>Audio narration</p>"
                            }]
                        },
                        {
                            "type": "interactive",
                            "variant": "tabs",
                            "items": [
                                { "heading": "<p>Tab One</p>", "paragraph": "<p>Details for tab one.</p>" },
                                { "heading": "<p>Tab Two</p>", "paragraph": "<p>Details for tab two.</p>" }
                            ]
                        },
                        {
                            "type": "interactive",
                            "variant": "accordion",
                            "items": [
                                { "heading": "<p>Acc One</p>", "paragraph": "<p>Accordion body one.</p>" },
                                { "heading": "<p>Acc Two</p>", "paragraph": "<p>Accordion body two.</p>" }
                            ]
                        },
                        {
                            "type": "knowledgeCheck",
                            "variant": "multipleChoice",
                            "items": [
                                {
                                    "type": "MULTIPLE_CHOICE",
                                    "title": "<p>Practice pick one?</p>",
                                    "answers": [
                                        { "title": "<p>Right</p>", "correct": true, "feedback": "<p>Correct!</p>" },
                                        { "title": "<p>Wrong A</p>", "correct": false, "feedback": "<p>Hint A</p>" },
                                        { "title": "<p>Wrong B</p>", "correct": false, "feedback": "<p>Hint B</p>" }
                                    ]
                                },
                                {
                                    "type": "MULTIPLE_RESPONSE",
                                    "title": "<p>Practice pick many?</p>",
                                    "answers": [
                                        { "title": "<p>Yes 1</p>", "correct": true, "feedback": "<p>Good</p>" },
                                        { "title": "<p>Yes 2</p>", "correct": true, "feedback": "<p>Good</p>" },
                                        { "title": "<p>No</p>", "correct": false, "feedback": "<p>Try again</p>" }
                                    ]
                                },
                                {
                                    "type": "MULTIPLE_CHOICE",
                                    "title": "<p>Practice true or false?</p>",
                                    "answers": [
                                        { "title": "<p>True</p>", "correct": false, "feedback": "<p>Actually false</p>" },
                                        { "title": "<p>False</p>", "correct": true, "feedback": "<p>Right, it is false</p>" }
                                    ]
                                }
                            ]
                        },
                        {
                            "type": "sorting",
                            "variant": "activity",
                            "items": [{ "title": "<p>Card 1</p>", "description": "<p>Sorted text</p>" }]
                        }
                    ]
                },
                {
                    "type": "quiz",
                    "title": "Final Quiz",
                    "items": [
                        {
                            "type": "MULTIPLE_CHOICE",
                            "title": "<p>Scored MC question?</p>",
                            "answers": [
                                { "title": "<p>Alpha</p>", "correct": true, "feedback": "<p>Nice</p>" },
                                { "title": "<p>Beta</p>", "correct": false, "feedback": "<p>Not Beta</p>" }
                            ]
                        },
                        {
                            "type": "MULTIPLE_RESPONSE",
                            "title": "<p>Scored MR question?</p>",
                            "answers": [
                                { "title": "<p>One</p>", "correct": true, "feedback": "<p>Yes</p>" },
                                { "title": "<p>Two</p>", "correct": true, "feedback": "<p>Yes</p>" },
                                { "title": "<p>Three</p>", "correct": false, "feedback": "<p>No</p>" }
                            ]
                        },
                        {
                            "type": "MATCHING",
                            "title": "<p>Match the terms</p>",
                            "answers": [
                                { "title": "<p>Term X</p>", "correct": true, "feedback": "<p>Matches 1</p>" },
                                { "title": "<p>Term Y</p>", "correct": false, "feedback": "<p>Distractor</p>" }
                            ]
                        }
                    ]
                }
            ]
        }
    });

    let png = valid_png();
    let bytes = rise_pkg(
        &data,
        &[
            ("scormcontent/assets/cover.png", &png),
            ("scormcontent/assets/logo.png", &png),
            ("scormcontent/assets/photo.png", &png),
            ("scormcontent/assets/demo.mp4", VALID_MP4),
            ("scormcontent/assets/voice.mp3", VALID_MP3),
        ],
    );
    let imported = import_scorm(&bytes, "Fallback").unwrap();
    assert_course_valid(&imported.course);
    assert_eq!(imported.report.kind, ImportKind::Converted);
    assert_eq!(imported.course.title, "Complete Rise Course");
    assert_eq!(imported.course.theme.accent.0, "#1a73e8");
    assert_eq!(imported.course.language.as_deref(), Some("fr"));
    assert!(imported.course.player.cover.is_some());
    assert!(imported.course.player.logo.is_some());
    assert_eq!(
        imported.course.quiz.as_ref().map(|q| q.passing_percent),
        Some(75)
    );
    assert_eq!(imported.course.scenes.len(), 2);

    let questions: Vec<_> = imported
        .course
        .slides()
        .filter_map(|s| s.question.as_ref())
        .collect();
    assert_eq!(questions.iter().filter(|q| q.practice).count(), 3);
    assert_eq!(questions.iter().filter(|q| !q.practice).count(), 2);

    let mc_practice = questions
        .iter()
        .find(|q| q.prompt == "Practice pick one?")
        .unwrap();
    let per_choice_layers = mc_practice
        .choices
        .iter()
        .filter(|c| c.feedback_layer.is_some())
        .count();
    assert_eq!(per_choice_layers, 2);

    let tab_slides: Vec<_> = imported
        .course
        .slides()
        .filter(|s| s.layers.len() == 2 && s.question.is_none())
        .collect();
    assert_eq!(tab_slides.len(), 2);
    for ts in tab_slides {
        assert!(ts.triggers.iter().any(|t| matches!(
            (&t.when, &t.action),
            (Event::TimelineStarts { .. }, Action::ShowLayer { .. })
        )));
    }

    assert!(!imported.course.comments.is_empty());
    let mut no_comments = imported.course.clone();
    no_comments.comments.clear();
    let json_without_comments = no_comments.to_json().unwrap();
    assert!(!json_without_comments.contains("Matches 1"));

    let saved = imported.course.to_json().unwrap();
    let reloaded = Course::from_json(&saved).unwrap();
    assert_course_valid(&reloaded);
}

#[test]
fn rise_html_scripts_and_unsafe_links_are_stripped() {
    let payload = concat!(
        "<p>Safe text</p>",
        "<script>window.__marker=1;</script>",
        "<style>body{background:url(javascript:alert(1))}</style>",
        "<noscript><img src=x onerror=alert(2)></noscript>",
        "<template><script>alert(3)</script></template>",
        "<img src=\"assets/pic.png\" onerror=\"alert(4)\" alt=\"clean alt\">",
        "<svg onload=\"alert(5)\"><script>alert(6)</script></svg>",
        "<iframe src=\"javascript:alert(7)\"></iframe>",
        "<a href=\"javascript:alert(8)\">bad js link</a>",
        "<a href=\"data:text/html,<script>alert(9)</script>\">bad data link</a>",
        "<a href=\"http://insecure.example/\">http link</a>",
        "<a href=\"https://safe.example/page\">safe https link</a>"
    );
    let data = json!({
        "course": {
            "title": "<script>alert('title')</script>Safe Title",
            "lessons": [{
                "type": "blocks",
                "title": "<img src=x onerror=alert('lesson')>Lesson",
                "items": [{
                    "type": "text",
                    "variant": "paragraph",
                    "items": [{ "paragraph": payload }]
                }]
            }]
        }
    });
    let png = valid_png();
    let imported = import_scorm(
        &rise_pkg(&data, &[("scormcontent/assets/pic.png", &png)]),
        "Safe",
    )
    .unwrap();
    assert_course_valid(&imported.course);
    let json = imported.course.to_json().unwrap();
    for forbidden in [
        "__marker",
        "alert(",
        "onerror",
        "onload",
        "javascript:",
        "data:text/html",
        "<script",
        "<iframe",
    ] {
        assert!(
            !json.contains(forbidden),
            "unsafe token {forbidden:?} leaked"
        );
    }
    assert!(json.contains("https://safe.example/page"));
    assert!(!json.contains("http://insecure.example/"));
}

#[test]
fn hostile_scorm_archives_traversal_and_deep_json_handled_safely() {
    let zeros = vec![0u8; 2 * 1024 * 1024];
    let manifest = manifest_with(
        r#"<item identifier="i" identifierref="r"><title>Bomb</title></item>"#,
        r#"<resource identifier="r" type="webcontent" href="a.html"/>"#,
    );
    let bytes = zip(&[("imsmanifest.xml", manifest.as_bytes()), ("a.html", &zeros)]);
    let err = import_scorm(&bytes, "Bomb").unwrap_err();
    assert!(matches!(err, ScormImportError::Limit(_)), "{err:?}");

    let data = json!({
        "course": {
            "title": "Traversal",
            "lessons": [{
                "type": "blocks",
                "title": "L1",
                "items": [
                    {
                        "type": "text",
                        "variant": "paragraph",
                        "items": [{
                            "paragraph": "<p>Hello</p><img src=\"../../etc/passwd.png\"><img src=\"%2e%2e%2foutside.png\"><img src=\"assets/fake.png\">"
                        }]
                    },
                    {
                        "type": "image",
                        "variant": "centered",
                        "items": [
                            { "media": { "image": { "key": "../index.html" } } },
                            { "media": { "image": { "key": "../../outside.png" } } },
                            { "media": { "image": { "key": "C:\\windows\\win.png" } } },
                            { "media": { "image": { "key": "a%2fb.png" } } },
                            { "media": { "image": { "key": "null%00.png" } } },
                            { "media": { "image": { "key": "fake.png" } } }
                        ]
                    }
                ]
            }]
        }
    });
    let imported = import_scorm(
        &rise_pkg(
            &data,
            &[
                ("outside.png", &valid_png()),
                ("scormcontent/assets/fake.png", VALID_MP3),
            ],
        ),
        "T",
    )
    .unwrap();
    assert_course_valid(&imported.course);
    assert!(imported.media.is_empty());

    let deep = format!("{}{}", "[".repeat(500), "]".repeat(500));
    let rt = format!(
        "__jsonp(\"runtime-data.js\",\"{}\")",
        STANDARD.encode(&deep)
    );
    let cyclic_manifest = manifest_with(
        r#"<item identifier="i1" identifierref="r1"><title>Deep</title></item>"#,
        r#"<resource identifier="r1" type="webcontent" href="scormcontent/index.html"><dependency identifierref="r2"/></resource>
           <resource identifier="r2" type="webcontent" href="scormcontent/p2.html"><dependency identifierref="r1"/></resource>"#,
    );
    let bytes2 = zip(&[
        ("imsmanifest.xml", cyclic_manifest.as_bytes()),
        ("scormcontent/index.html", LAUNCH_PAGE),
        (
            "scormcontent/p2.html",
            b"<html><body><p>P2</p></body></html>",
        ),
        (DATA, rt.as_bytes()),
    ]);
    let imported2 = import_scorm(&bytes2, "Deep").unwrap();
    assert_course_valid(&imported2.course);

    let bad_utf8: &[u8] = &[0xFF, 0xFE, 0x00, 0x80, 0xC0, 0xAF];
    let bytes3 = zip(&[
        ("imsmanifest.xml", cyclic_manifest.as_bytes()),
        ("scormcontent/index.html", LAUNCH_PAGE),
        (
            "scormcontent/p2.html",
            b"<html><body><p>P2</p></body></html>",
        ),
        (DATA, bad_utf8),
    ]);
    let imported3 = import_scorm(&bytes3, "BadUtf8").unwrap();
    assert_course_valid(&imported3.course);

    let bytes4 = zip(&[("imsmanifest.xml", bad_utf8)]);
    let err4 = import_scorm(&bytes4, "BadManifest").unwrap_err();
    assert!(matches!(err4, ScormImportError::BadManifest(_)), "{err4:?}");
}
