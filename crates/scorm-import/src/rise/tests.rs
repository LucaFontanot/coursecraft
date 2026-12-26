//! Packages published from Rise. Every package here is made up by the test code. The data layout
//! follows the made-up tests of SCORMCraft's reader (MIT, see `ATTRIBUTION.md`).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use coursecraft_course::{Action, Event, ObjectKind, QuestionKind, Slide};
use serde_json::{Value, json};

use crate::tests::{assert_valid, manifest_with, zip};
use crate::{ImportKind, Imported, Limits, import_scorm, import_scorm_with_limits};

const DATA: &str = "scormcontent/runtime-data.js";
const PAGE: &[u8] = b"<html><head></head><body><script>start()</script></body></html>";

fn runtime(data: &Value) -> Vec<u8> {
    let json = serde_json::to_vec(data).unwrap();
    format!("__jsonp(\"runtime-data.js\",\"{}\")", STANDARD.encode(json)).into_bytes()
}

fn png() -> Vec<u8> {
    let mut v = b"\x89PNG\r\n\x1a\n".to_vec();
    v.extend_from_slice(&[0, 0, 0, 13]);
    v.extend_from_slice(b"IHDR");
    v.extend_from_slice(&[0u8; 32]);
    v
}

const MP4: &[u8] = b"\x00\x00\x00\x18ftypisom\x00\x00\x02\x00isomiso2";

fn block(kind: &str, variant: &str, items: Value) -> Value {
    json!({ "id": "b", "type": kind, "family": kind, "variant": variant, "items": items })
}

fn one_lesson(blocks: Vec<Value>) -> Value {
    json!({ "course": { "title": "C", "lessons": [
        { "type": "blocks", "title": "L", "items": blocks }] } })
}

/// A package around the data file `data`, launching one page that runs its own script.
fn package(data: &[u8], extra: &[(&str, &[u8])]) -> Vec<u8> {
    let manifest = manifest_with(
        r#"<item identifier="a" identifierref="r"><title>Item</title></item>"#,
        r#"<resource identifier="r" type="webcontent" href="scormcontent/index.html"/>"#,
    );
    let mut files: Vec<(&str, &[u8])> = vec![
        ("imsmanifest.xml", manifest.as_bytes()),
        ("scormcontent/index.html", PAGE),
        (DATA, data),
    ];
    files.extend_from_slice(extra);
    zip(&files)
}

fn import_of(data: &Value, extra: &[(&str, &[u8])]) -> Imported {
    let got = import_scorm(&package(&runtime(data), extra), "File").unwrap();
    assert_valid(&got.course);
    got
}

fn slides(got: &Imported) -> Vec<&Slide> {
    got.course.slides().collect()
}

fn text_in(slide: &Slide) -> String {
    let mut out = String::new();
    for o in slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|l| &l.objects))
    {
        if let ObjectKind::Text { text, .. } = &o.kind {
            out.push_str(text);
            out.push('\n');
        }
    }
    out
}

fn notes(got: &Imported) -> String {
    got.report
        .notes
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn has_web_object(got: &Imported) -> bool {
    got.course
        .slides()
        .flat_map(|s| &s.objects)
        .any(|o| matches!(o.kind, ObjectKind::Web { .. }))
}

#[test]
fn a_rise_package_becomes_editable_slides() {
    let blocks = vec![
        block(
            "text",
            "heading paragraph",
            json!([{ "heading": "<p>Intro</p>",
                "paragraph": "<p>Hello <em>there</em></p><script>x()</script>" }]),
        ),
        block(
            "list",
            "numbered",
            json!([{ "paragraph": "<p>one</p>" }, { "paragraph": "<p>two</p>" }]),
        ),
        block("divider", "continue", json!([{ "type": "completeBlock" }])),
        block(
            "image",
            "hero",
            json!([{ "media": { "image": { "key": "rise/x/a.png", "crushedKey": "my%20pic.png" } },
                "caption": "<p>A view</p>" }]),
        ),
        block(
            "multimedia",
            "video",
            json!([{ "media": { "video": { "key": "clip.mp4" } } }]),
        ),
    ];
    let mut data = one_lesson(blocks);
    data["labelSet"] = json!({ "iso639Code": "it" });
    data["course"]["description"] = json!("<p>About this course</p>");
    data["course"]["color"] = json!("#285f9f");
    let got = import_of(
        &data,
        &[
            ("scormcontent/assets/my pic.png", &png()),
            ("scormcontent/assets/clip.mp4", MP4),
        ],
    );
    assert_eq!(got.report.kind, ImportKind::Converted);
    assert!(!has_web_object(&got));
    assert_eq!(got.course.title, "C");
    assert_eq!(got.course.theme.accent.0, "#285f9f");
    assert_eq!(got.course.language.as_deref(), Some("it"));
    assert_eq!(got.course.scenes.len(), 1);
    assert_eq!(got.course.scenes[0].title, "L");
    assert_eq!(got.media.len(), 2);

    let all = slides(&got);
    let titles: Vec<&str> = all.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["C", "Intro", "Intro (2)", "Intro (3)"]);
    assert!(text_in(all[0]).contains("About this course"));
    let body = all[1].objects.iter().find(|o| o.id == "body").unwrap();
    let ObjectKind::Text {
        text,
        runs,
        paragraphs,
        ..
    } = &body.kind
    else {
        panic!("text")
    };
    assert_eq!(text, "Hello there\none\ntwo");
    assert!(runs.iter().any(|r| r.text == "there"));
    assert_eq!(paragraphs.len(), 3);
    assert!(text_in(all[2]).contains("A view"));
    assert!(
        all[2]
            .objects
            .iter()
            .any(|o| matches!(o.kind, ObjectKind::Image { .. }))
    );
    assert!(
        all[3]
            .objects
            .iter()
            .any(|o| matches!(o.kind, ObjectKind::Video { .. }))
    );
    assert!(notes(&got).contains("published from Rise: 4 slides in 1 scenes"));
}

#[test]
fn tabs_and_accordions_become_buttons_that_show_layers() {
    for (variant, n) in [("tabs", 3), ("accordion", 8), ("tabs", 10)] {
        let items: Vec<Value> = (1..=n)
            .map(|i| json!({ "title": format!("Entry {i}"), "description": format!("<p>Text {i}</p>") }))
            .collect();
        let got = import_of(
            &one_lesson(vec![
                block("text", "heading", json!([{ "heading": "<h2>Part</h2>" }])),
                block("interactive", variant, json!(items)),
            ]),
            &[],
        );
        let all = slides(&got);
        assert_eq!(all.len(), n.div_ceil(8), "{variant} {n}");
        assert_eq!(all[0].title, "Part");
        assert_eq!(all.iter().map(|s| s.layers.len()).sum::<usize>(), n);
        for s in &all {
            let buttons: Vec<_> = s
                .objects
                .iter()
                .filter(|o| matches!(o.kind, ObjectKind::Button { .. }))
                .collect();
            assert_eq!(buttons.len(), s.layers.len());
            assert_eq!(buttons[0].initial_state, "selected");
            for (b, l) in buttons.iter().zip(&s.layers) {
                assert_eq!(b.button_set.as_deref(), Some("tabs"));
                assert!(s.triggers.iter().any(|t| {
                    t.when
                        == Event::Click {
                            object: b.id.clone(),
                        }
                        && t.action
                            == Action::ShowLayer {
                                layer: l.id.clone(),
                            }
                }));
                assert!(b.frame.x + b.frame.w <= 1280.0 && b.frame.y + b.frame.h <= 720.0);
            }
            assert!(s.triggers.iter().any(|t| {
                t.when == Event::TimelineStarts { layer: None }
                    && t.action
                        == Action::ShowLayer {
                            layer: s.layers[0].id.clone(),
                        }
            }));
        }
        let whole: String = all.iter().map(|s| text_in(s)).collect();
        for i in 1..=n {
            assert!(whole.contains(&format!("Entry {i}\nText {i}\n")), "{whole}");
        }
        assert!(notes(&got).contains("a button and a layer"));
    }
}

#[test]
fn a_long_tab_scrolls_and_an_endless_one_stays_plain_text() {
    let items = |words: usize| {
        json!([{ "title": "One", "description": format!("<p>{}end one</p>", "word ".repeat(words)) },
            { "title": "Two", "description": "<p>short</p>" }])
    };
    let got = import_of(
        &one_lesson(vec![block("interactive", "accordion", items(400))]),
        &[],
    );
    let all = slides(&got);
    let layer = &all[0].layers[0];
    let panel = layer
        .objects
        .iter()
        .find(|o| matches!(o.kind, ObjectKind::ScrollPanel { .. }))
        .unwrap();
    assert!(
        layer
            .objects
            .iter()
            .any(|o| o.panel.as_deref() == Some(panel.id.as_str()))
    );
    assert!(text_in(all[0]).contains("end one"));

    let got = import_of(
        &one_lesson(vec![block("interactive", "accordion", items(20_000))]),
        &[],
    );
    assert!(slides(&got).iter().all(|s| s.layers.is_empty()));
    let whole: String = slides(&got).iter().map(|s| text_in(s)).collect();
    assert!(whole.contains("end one") && whole.contains("Two\nshort"));
    assert!(notes(&got).contains("too long for a layer"));
}

fn question(kind: &str, answers: Value) -> Value {
    json!({ "type": kind, "title": "<p>Which?</p>", "answers": answers })
}

#[test]
fn questions_are_asked_with_their_feedback() {
    let answers = json!([
        { "title": "A", "correct": false, "feedback": "<p>Not A</p>" },
        { "title": "B", "correct": true, "feedback": "Yes, B" },
        { "title": "D", "correct": false, "feedback": "Not D" }]);
    let got = import_of(
        &one_lesson(vec![
            block(
                "knowledgeCheck",
                "multiple choice",
                json!([question("MULTIPLE_CHOICE", answers.clone())]),
            ),
            block(
                "knowledgeCheck",
                "multiple response",
                json!([question("MULTIPLE_RESPONSE", answers.clone())]),
            ),
            block(
                "knowledgeCheck",
                "x",
                json!([question("SOMETHING", answers)]),
            ),
        ]),
        &[],
    );
    let all = slides(&got);
    assert_eq!(all.len(), 3);
    let q = all[0].question.as_ref().unwrap();
    assert_eq!((q.kind, q.practice), (QuestionKind::MultipleChoice, true));
    assert_eq!(q.prompt, "Which?");
    let layer_text = |s: &Slide, id: Option<&String>| {
        let layer = s.layers.iter().find(|l| Some(&l.id) == id).unwrap();
        layer
            .objects
            .iter()
            .filter_map(|o| match &o.kind {
                ObjectKind::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("|")
    };
    assert!(layer_text(all[0], q.correct_layer.as_ref()).contains("Yes, B"));
    assert!(layer_text(all[0], q.choices[0].feedback_layer.as_ref()).contains("Not A"));
    assert!(layer_text(all[0], q.choices[2].feedback_layer.as_ref()).contains("Not D"));
    assert_eq!(q.choices[1].feedback_layer, None);

    let q = all[1].question.as_ref().unwrap();
    assert_eq!(q.kind, QuestionKind::MultipleResponse);
    assert!(layer_text(all[1], q.incorrect_layer.as_ref()).contains("Not A\nNot D"));

    assert!(all[2].question.is_none());
    assert!(text_in(all[2]).contains("Which?\nA\nB\nD"));
    assert!(notes(&got).contains("question SOMETHING"));
}

#[test]
fn a_quiz_lesson_is_scored() {
    let ok = json!([{ "title": "A", "correct": true }, { "title": "B" }]);
    let data = json!({ "course": { "title": "C", "lessons": [
        { "type": "section", "title": "Final part", "items": [] },
        { "type": "quiz", "title": "Test", "items": [question("MULTIPLE_CHOICE", ok)] }] } });
    let got = import_of(&data, &[]);
    let all = slides(&got);
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].title, "Final part");
    assert!(!all[1].question.as_ref().unwrap().practice);
}

#[test]
fn unknown_blocks_keep_their_text_and_are_reported() {
    let got = import_of(
        &one_lesson(vec![
            block(
                "cards",
                "grid",
                json!([{ "side": { "description": "<p>Inner words</p>" } }]),
            ),
            block("gallery", "carousel", json!([{ "nothing": 1 }])),
        ]),
        &[],
    );
    assert!(text_in(slides(&got)[0]).contains("Inner words"));
    let notes = notes(&got);
    assert!(notes.contains("cards/grid") && notes.contains("kept as plain content"));
    assert!(notes.contains("gallery/carousel") && notes.contains("left out"));
}

#[test]
fn long_text_and_lists_are_split_over_slides_that_fit() {
    let items: Vec<Value> = (1..=60)
        .map(|i| json!({ "paragraph": format!("<p>item number {i}</p>") }))
        .collect();
    let long = format!("<p>{}the end</p>", "A sentence of words. ".repeat(400));
    let got = import_of(
        &one_lesson(vec![
            block("list", "numbered", json!(items)),
            block("divider", "continue", json!([])),
            block("text", "paragraph", json!([{ "paragraph": long }])),
        ]),
        &[],
    );
    let all = slides(&got);
    assert!(all.len() > 6, "{}", all.len());
    let whole: String = all.iter().map(|s| text_in(s)).collect();
    assert!(whole.contains("item number 60") && whole.contains("the end"));
    // The second page of the list goes on counting.
    let body = all[1].objects.iter().find(|o| o.id == "body").unwrap();
    let ObjectKind::Text {
        text, paragraphs, ..
    } = &body.kind
    else {
        panic!("text")
    };
    let first: u32 = text
        .lines()
        .next()
        .and_then(|l| l.rsplit(' ').next())
        .unwrap()
        .parse()
        .unwrap();
    assert!(first > 1);
    assert_eq!(paragraphs[0].start_at, Some(first));
    for o in all.iter().flat_map(|s| &s.objects) {
        assert!(o.frame.y + o.frame.h <= 720.0);
        if let ObjectKind::Text { text, .. } = &o.kind {
            assert!(
                text.lines().count() <= 17 && text.len() < 2000,
                "{}",
                text.len()
            );
        }
    }
}

#[test]
fn files_outside_the_assets_folder_or_of_another_kind_are_refused() {
    let video = |key: &str| json!({ "media": { "video": { "key": key } } });
    let got = import_of(
        &one_lesson(vec![
            block("text", "paragraph", json!([{ "paragraph": "<p>x</p>" }])),
            block(
                "multimedia",
                "video",
                json!([
                    video("../secret.mp4"),
                    video("pic.png"),
                    video("fake.mp4"),
                    video("https://example.com/a.mp4"),
                    video("")
                ]),
            ),
        ]),
        &[
            ("scormcontent/secret.mp4", MP4),
            ("scormcontent/assets/pic.png", &png()),
            ("scormcontent/assets/fake.mp4", &png()),
        ],
    );
    assert!(got.media.is_empty(), "{:?}", got.media.len());
    assert_eq!(slides(&got).len(), 1);
    assert_eq!(notes(&got).matches("was left out:").count(), 4);
}

#[test]
fn the_cover_picture_and_the_logo_go_to_the_player() {
    let mut data = one_lesson(vec![block(
        "text",
        "paragraph",
        json!([{ "paragraph": "<p>x</p>" }]),
    )]);
    data["course"]["coverImage"] =
        json!({ "media": { "image": { "key": "rise/x/c.png", "crushedKey": "cover.png" } } });
    data["course"]["media"] = json!({ "image": { "key": "logo.png" } });
    let picture = png();
    let extra: [(&str, &[u8]); 2] = [
        ("scormcontent/assets/cover.png", &picture),
        ("scormcontent/assets/logo.png", &picture),
    ];
    let got = import_of(&data, &extra);
    assert!(got.course.player.cover.is_some() && got.course.player.logo.is_some());
    data["course"]["theme"] = json!({ "hideCoverPage": true });
    let got = import_of(&data, &extra);
    assert!(got.course.player.cover.is_none() && got.media.is_empty());
}

#[test]
fn hostile_sizes_stop_at_the_slide_and_scene_limits() {
    let answers = json!([{ "title": "A", "correct": true }, { "title": "B" }]);
    let limits = Limits {
        max_slides: 20,
        ..Limits::default()
    };
    let many = [
        block(
            "knowledgeCheck",
            "x",
            json!(vec![question("MULTIPLE_CHOICE", answers); 5_000]),
        ),
        block(
            "text",
            "paragraph",
            json!(vec![json!({ "paragraph": "<p>One</p>" }); 20_000]),
        ),
    ];
    for b in many {
        let bytes = package(&runtime(&one_lesson(vec![b])), &[]);
        let got = import_scorm_with_limits(&bytes, "F", limits.clone()).unwrap();
        assert_valid(&got.course);
        assert_eq!(got.course.slides().count(), 20);
        assert!(notes(&got).contains("too long to import whole"));
    }
    let lessons: Vec<Value> = (0..105)
        .map(|i| {
            json!({ "type": "blocks", "title": format!("L{i}"),
                "items": [block("text", "paragraph", json!([{ "paragraph": "<p>x</p>" }]))] })
        })
        .collect();
    let got = import_of(
        &json!({ "course": { "title": "C", "lessons": lessons } }),
        &[],
    );
    assert_eq!(got.course.scenes.len(), 100);
    assert!(notes(&got).contains("Only the first"));
}

#[test]
fn data_that_cannot_be_read_changes_nothing() {
    let deep = format!(
        "{{\"course\":{{\"lessons\":{}{}}}}}",
        "[".repeat(5_000),
        "]".repeat(5_000)
    );
    let bad: Vec<Vec<u8>> = vec![
        b"__jsonp(\"runtime-data.js\",\"!!\")".to_vec(),
        b"var a = 1;".to_vec(),
        runtime(&json!({ "course": { "title": "C", "lessons": [] } })),
        runtime(
            &json!({ "course": { "title": "C", "lessons": [{ "type": "blocks", "items": [] }] } }),
        ),
        runtime(&json!({ "other": 1 })),
        format!("__jsonp(\"runtime-data.js\",\"{}\")", STANDARD.encode(deep)).into_bytes(),
    ];
    // The same package with a script of another name holding the same bytes.
    let manifest = manifest_with(
        r#"<item identifier="a" identifierref="r"><title>Item</title></item>"#,
        r#"<resource identifier="r" type="webcontent" href="scormcontent/index.html"/>"#,
    );
    for data in bad {
        let got = import_scorm(&package(&data, &[]), "File").unwrap();
        let plain = import_scorm(
            &zip(&[
                ("imsmanifest.xml", manifest.as_bytes()),
                ("scormcontent/index.html", PAGE),
                ("scormcontent/other.js", &data),
            ]),
            "File",
        )
        .unwrap();
        assert!(has_web_object(&got));
        assert_eq!(got, plain);
    }
}

#[test]
fn a_package_that_launches_more_than_the_course_is_converted_as_before() {
    let manifest = manifest_with(
        r#"<item identifier="a" identifierref="r"><title>One</title></item>
           <item identifier="b" identifierref="s"><title>Two</title></item>"#,
        r#"<resource identifier="r" type="webcontent" href="scormcontent/index.html"/>
           <resource identifier="s" type="webcontent" href="two.html"/>"#,
    );
    let data = runtime(&one_lesson(vec![block(
        "text",
        "paragraph",
        json!([{ "paragraph": "<p>x</p>" }]),
    )]));
    let got = import_scorm(
        &zip(&[
            ("imsmanifest.xml", manifest.as_bytes()),
            ("scormcontent/index.html", PAGE),
            ("two.html", b"<p>second</p>"),
            (DATA, &data),
        ]),
        "File",
    )
    .unwrap();
    assert!(has_web_object(&got));
    assert_eq!(got.course.slides().count(), 2);
}
