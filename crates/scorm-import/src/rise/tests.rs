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

/// Whether `text` is anywhere in the course as a package plays it: publishing drops the comments.
/// Slide notes, text alternatives and names count too.
fn learner_sees(got: &Imported, text: &str) -> bool {
    let mut played = got.course.clone();
    played.comments.clear();
    played.to_json().unwrap().contains(text)
}

fn comments_on<'g>(got: &'g Imported, slide: &Slide) -> Vec<&'g str> {
    got.course
        .comments
        .iter()
        .filter(|c| c.slide_id == slide.id)
        .map(|c| c.text.as_str())
        .collect()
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
    for (variant, n) in [("tabs", 3usize), ("accordion", 8), ("tabs", 10)] {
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
                                others: None,
                            }
                }));
                assert!(b.frame.x + b.frame.w <= 1280.0 && b.frame.y + b.frame.h <= 720.0);
            }
            assert!(s.triggers.iter().any(|t| {
                t.when == Event::TimelineStarts { layer: None }
                    && t.action
                        == Action::ShowLayer {
                            layer: s.layers[0].id.clone(),
                            others: None,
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
    assert!(text_in(all[2]).contains("Which?\nA\nB\nD\n"));
    assert_eq!(comments_on(&got, all[2]).len(), 1);
    assert!(comments_on(&got, all[2])[0].contains("2. B (right)\nFeedback: Yes, B"));
    assert!(!learner_sees(&got, "(right)"));
    let notes = notes(&got);
    assert!(notes.contains("question SOMETHING") && notes.contains("kept as text"));
    assert!(notes.contains("Questions: 2 inside lessons are practice"));
    assert!(notes.contains("0 in quiz lessons are scored") && notes.contains("one attempt"));
    for s in &all[..2] {
        assert_eq!(s.question.as_ref().unwrap().attempts, 1);
    }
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
    assert!(notes(&got).contains("Questions: 0 inside lessons are practice"));
    assert!(notes(&got).contains("1 in quiz lessons are scored"));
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
fn data_that_cannot_be_used_is_converted_as_before_with_a_note() {
    let deep = format!(
        "{{\"course\":{{\"lessons\":{}{}}}}}",
        "[".repeat(5_000),
        "]".repeat(5_000)
    );
    let unreadable = "could not be read";
    let bad: Vec<(Vec<u8>, &str)> = vec![
        (b"__jsonp(\"runtime-data.js\",\"!!\")".to_vec(), unreadable),
        (b"var a = 1;".to_vec(), unreadable),
        (
            format!("__jsonp(\"runtime-data.js\",\"{}\")", STANDARD.encode(deep)).into_bytes(),
            unreadable,
        ),
        (
            runtime(&json!({ "course": { "title": "C", "lessons": [] } })),
            "holds no lessons",
        ),
        (runtime(&json!({ "other": 1 })), "holds no lessons"),
        (
            runtime(&json!({ "course": { "title": "C",
                "lessons": [{ "type": "blocks", "items": [] }] } })),
            "no lesson in it gives a slide",
        ),
    ];
    // The same package with a script of another name holding the same bytes.
    let manifest = manifest_with(
        r#"<item identifier="a" identifierref="r"><title>Item</title></item>"#,
        r#"<resource identifier="r" type="webcontent" href="scormcontent/index.html"/>"#,
    );
    for (data, why) in bad {
        let mut got = import_scorm(&package(&data, &[]), "File").unwrap();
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
        let note = got.report.notes.remove(0).to_string();
        assert!(
            note.contains("was not rebuilt") && note.contains(why),
            "{note}"
        );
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
    assert!(notes(&got).contains("launches several pages"));
}

/// A package whose outline launches `launch`, with Rise data of one text at every path of `data`.
fn placed_at(launch: &str, data: &[&str]) -> Imported {
    let manifest = manifest_with(
        r#"<item identifier="a" identifierref="r"><title>Item</title></item>"#,
        &format!(r#"<resource identifier="r" type="webcontent" href="{launch}"/>"#),
    );
    let bytes = runtime(&one_lesson(vec![block(
        "text",
        "paragraph",
        json!([{ "paragraph": "<p>From Rise</p>" }]),
    )]));
    let mut files: Vec<(&str, &[u8])> =
        vec![("imsmanifest.xml", manifest.as_bytes()), (launch, PAGE)];
    files.extend(data.iter().map(|path| (*path, bytes.as_slice())));
    let got = import_scorm(&zip(&files), "File").unwrap();
    assert_valid(&got.course);
    got
}

#[test]
fn only_the_data_of_the_launched_course_is_used() {
    for (launch, data) in [
        ("scormdriver/indexAPI.html", "scormcontent/runtime-data.js"),
        ("index.html", "runtime-data.js"),
        ("content/index.html", "content/runtime-data.js"),
    ] {
        let got = placed_at(launch, &[data]);
        assert!(!has_web_object(&got), "{launch}");
        assert!(text_in(slides(&got)[0]).contains("From Rise"));
    }
    let got = placed_at("index.html", &["parts/unit/scormcontent/runtime-data.js"]);
    assert!(has_web_object(&got));
    assert!(notes(&got).contains("may be only a part of the course"));
    let got = placed_at(
        "index.html",
        &["runtime-data.js", "scormcontent/runtime-data.js"],
    );
    assert!(has_web_object(&got));
    assert!(notes(&got).contains("2 files named runtime-data.js"));
}

#[test]
fn oversized_feedback_is_cut_and_the_course_kept() {
    let long = "word ".repeat(20_000);
    let answers = json!([
        { "title": "A", "correct": true, "feedback": long },
        { "title": "B", "feedback": long },
        { "title": "C", "feedback": "Not C" }]);
    let got = import_of(
        &one_lesson(vec![
            block(
                "knowledgeCheck",
                "multiple choice",
                json!([question("MULTIPLE_CHOICE", answers)]),
            ),
            block(
                "text",
                "paragraph",
                json!([{ "paragraph": "<p>After</p>" }]),
            ),
        ]),
        &[],
    );
    let all = slides(&got);
    assert_eq!(all.len(), 2);
    assert!(all[0].question.is_some());
    let texts = text_in(all[0]);
    assert!(texts.contains("Not C"));
    assert!(texts.lines().all(|l| l.chars().count() <= 2_001));
    assert!(notes(&got).contains("2 feedback texts were too long"));
}

#[test]
fn text_of_very_many_runs_is_split_over_slides() {
    // Each letter is a run of its own, and few enough lines for one slide.
    let one: String = (0..600).map(|_| "<b>a</b>b").collect();
    let short: String = (0..300).map(|_| "<b>a</b>b").collect();
    let limit = |got: &Imported| {
        for o in slides(got).iter().flat_map(|s| {
            s.objects
                .iter()
                .chain(s.layers.iter().flat_map(|l| &l.objects))
        }) {
            if let ObjectKind::Text { runs, .. } = &o.kind {
                assert!(runs.len() <= 1_000, "{}", runs.len());
            }
        }
    };
    for items in [
        json!([{ "paragraph": format!("<p>{one}</p>") }]),
        json!([{ "paragraph": format!("<p>{short}</p>") }, { "paragraph": format!("<p>{short}</p>") }]),
    ] {
        let got = import_of(&one_lesson(vec![block("text", "paragraph", items)]), &[]);
        limit(&got);
        let whole: String = slides(&got).iter().map(|s| text_in(s)).collect();
        assert_eq!(
            whole.matches("ab").count() + whole.matches("a\n").count(),
            600
        );
        assert_eq!(slides(&got).len(), 2);
    }
    let got = import_of(
        &one_lesson(vec![block(
            "interactive",
            "tabs",
            json!([{ "title": "One", "description": format!("<p>{one}</p>") },
                { "title": "Two", "description": "<p>short</p>" }]),
        )]),
        &[],
    );
    limit(&got);
    assert!(notes(&got).contains("too long for a layer"));
}

#[test]
fn a_paragraph_of_several_megabytes_builds_only_the_pages_there_is_room_for() {
    // Numbered words, so the package does not look like a compression bomb.
    let text: String = (0..500_000).map(|i| format!("w{i} ")).collect();
    assert!(text.len() > 3_000_000);
    let piece = crate::html::Piece::Paragraph {
        runs: vec![crate::html::Run {
            text: text.clone(),
            ..Default::default()
        }],
        list: None,
    };
    let (pages, more) = super::layout::paginate(super::layout::paras(vec![piece]), 1_000.0, 10, 5);
    assert_eq!((pages.len(), more), (5, true));

    let bytes = package(
        &runtime(&one_lesson(vec![block(
            "text",
            "paragraph",
            json!([{ "paragraph": format!("<p>{text}</p>") }]),
        )])),
        &[],
    );
    let limits = Limits {
        max_slides: 20,
        ..Limits::default()
    };
    let got = import_scorm_with_limits(&bytes, "F", limits).unwrap();
    assert_valid(&got.course);
    assert_eq!(got.course.slides().count(), 20);
    assert!(notes(&got).contains("too long to import whole"));
}

#[test]
fn the_report_counts_the_pictures_without_a_text_alternative() {
    let picture = png();
    let extra: [(&str, &[u8]); 1] = [("scormcontent/assets/a.png", &picture)];
    let written = |alt: &str| {
        block(
            "text",
            "paragraph",
            json!([{ "paragraph": format!("<p>x</p><img src=\"assets/a.png\" alt=\"{alt}\">") }]),
        )
    };
    let alts = |got: &Imported| -> Vec<String> {
        slides(got)
            .iter()
            .flat_map(|s| &s.objects)
            .filter_map(|o| match &o.kind {
                ObjectKind::Image { alt, .. } => Some(alt.clone()),
                _ => None,
            })
            .collect()
    };
    let got = import_of(&one_lesson(vec![written("A red door")]), &extra);
    assert_eq!(alts(&got), ["A red door"]);
    assert!(!notes(&got).contains("text alternative"));
    let got = import_of(
        &one_lesson(vec![written("A red door"), written("")]),
        &extra,
    );
    assert_eq!(alts(&got), ["A red door", ""]);
    assert!(notes(&got).contains("1 pictures have no text alternative"));
}

#[test]
fn only_safe_links_stay_links() {
    let html = "<p><a href=\"https://example.com/a\">safe</a> <a href=\"http://example.com/b\">plain</a> \
                <a href=\"javascript:x()\">script</a></p>";
    let got = import_of(
        &one_lesson(vec![block(
            "text",
            "paragraph",
            json!([{ "paragraph": html }]),
        )]),
        &[],
    );
    assert!(text_in(slides(&got)[0]).contains("safe plain script"));
    let json = serde_json::to_string(&got.course).unwrap();
    assert!(json.contains("https://example.com/a"));
    assert!(!json.contains("http://example.com/b") && !json.contains("javascript:"));
}

#[test]
fn a_true_or_false_question_keeps_the_feedback_of_its_wrong_answer() {
    let answers = json!([
        { "title": "False", "correct": false, "feedback": "It is true" },
        { "title": "True", "correct": true, "feedback": "Yes" }]);
    let got = import_of(
        &one_lesson(vec![block(
            "knowledgeCheck",
            "multiple choice",
            json!([question("MULTIPLE_CHOICE", answers)]),
        )]),
        &[],
    );
    let all = slides(&got);
    let q = all[0].question.as_ref().unwrap();
    assert_eq!(q.kind, QuestionKind::TrueFalse);
    let right: Vec<&str> = q
        .choices
        .iter()
        .filter(|c| c.correct)
        .map(|c| c.id.as_str())
        .collect();
    assert_eq!(right, ["true"]);
    let text = text_in(all[0]);
    assert!(text.contains("It is true") && text.contains("Yes"));
}

#[test]
fn a_question_is_asked_with_as_many_answers_as_the_slide_holds() {
    use coursecraft_course::question_layout::{question_layout, row_metrics};

    let of = |n: usize| {
        let answers: Value = (1..=n)
            .map(|i| {
                json!({ "title": format!("Answer {i}"), "correct": i == n,
                    "feedback": format!("Because {i}") })
            })
            .collect();
        import_of(
            &one_lesson(vec![
                block(
                    "text",
                    "paragraph",
                    json!([{ "paragraph": "<p>Before</p>" }]),
                ),
                block(
                    "knowledgeCheck",
                    "multiple choice",
                    json!([question("MULTIPLE_CHOICE", answers)]),
                ),
            ]),
            &[],
        )
    };
    let asked = |got: &Imported| slides(got).iter().any(|s| s.question.is_some());
    let most = (2..=30).rev().find(|&n| asked(&of(n))).unwrap();
    assert!(most >= 10, "{most}");

    let got = of(most);
    let slide = slides(&got)[1];
    let (w, h) = (
        got.course.slide_size.w as f32,
        got.course.slide_size.h as f32,
    );
    let layout = question_layout(slide, w, h, &[]).unwrap();
    assert_eq!(layout.choices.len(), most);
    for row in &layout.choices {
        assert!(row.rect.y + row.rect.h <= layout.grid.bottom + 0.5);
    }
    // One more row would go below the place for the rows.
    let (row, stride) = row_metrics(&layout.grid, most + 1);
    assert!(layout.grid.row_top + stride * most as f32 + row > layout.grid.bottom);
    assert!(got.course.comments.is_empty());

    for n in [most + 1, 120] {
        let got = of(n);
        assert!(!asked(&got));
        // The text before the question has its own slide.
        let first = slides(&got)[1];
        assert!(text_in(first).contains("Which?\nAnswer 1\n"));
        let whole: String = slides(&got).iter().map(|s| text_in(s)).collect();
        assert!(whole.contains(&format!("Answer {n}\n")), "{whole}");
        assert!(!learner_sees(&got, "(right)") && !learner_sees(&got, "Because"));
        let comments = comments_on(&got, first);
        assert_eq!(comments.len(), got.course.comments.len());
        assert!(comments[0].contains(&format!("{n}. Answer {n} (right)\nFeedback: Because {n}")));
        assert_eq!(comments[0].matches("(right)").count(), 1);
        let notes = notes(&got);
        assert!(notes.contains("more answers than fit on a slide"));
        assert!(notes.contains("View › Comments"));
        assert!(!notes.contains("Because") && !notes.contains("Questions:"));
    }
}

#[test]
fn a_solution_never_reaches_the_learner() {
    // The only answer with text is the right one, or the package does not say which is right.
    let shapes = [
        json!([{ "title": "Quartz", "correct": true, "feedback": "Quartz it is" }]),
        json!([{ "title": "Quartz", "correct": true }, { "title": "", "correct": false }]),
        json!([{ "title": "<p> </p>" }, { "title": "<b>Quartz</b>", "correct": true }]),
        json!([{ "title": "Quartz", "correct": true }, { "title": "Quartz two", "correct": true }]),
        json!([{ "title": "Quartz" }]),
        json!([{ "title": "Quartz" }, { "title": "Quartz two" }]),
        json!([{ "paragraph": "<p>Quartz</p>" }]),
        json!(["Quartz"]),
    ];
    for kind in [
        "MULTIPLE_CHOICE",
        "MULTIPLE_RESPONSE",
        "FILL_IN",
        "MATCHING",
        "SOMETHING",
        "",
    ] {
        for (n, answers) in shapes.iter().enumerate() {
            // Two right answers with text are a question that can be asked.
            if n == 3 && kind.starts_with("MULTIPLE") {
                continue;
            }
            let ask = question(kind, answers.clone());
            let lessons = [
                json!({ "type": "blocks", "title": "L",
                    "items": [block("knowledgeCheck", "x", json!([ask]))] }),
                json!({ "type": "blocks", "title": "L",
                    "items": [block("cards", "x", json!([{ "inner": ask }]))] }),
                json!({ "type": "blocks", "title": "L", "items": [block("cards", "x", json!([ask]))] }),
                json!({ "type": "quiz", "title": "L", "items": [ask] }),
                json!({ "type": "quiz", "title": "L", "items": [{ "inner": [ask] }] }),
            ];
            for lesson in lessons {
                let got = import_of(
                    &json!({ "course": { "title": "C", "lessons": [lesson] } }),
                    &[],
                );
                let all = slides(&got);
                assert_eq!(all.len(), 1, "{kind} {n}");
                assert!(all[0].question.is_none(), "{kind} {n}");
                assert!(text_in(all[0]).contains("Which?"));
                assert!(!learner_sees(&got, "Quartz"), "{kind} {n}");
                assert!(!notes(&got).contains("Quartz"), "{kind} {n}");
                assert!(
                    comments_on(&got, all[0])[0].contains("Quartz"),
                    "{kind} {n}"
                );
            }
        }
    }
}

#[test]
fn a_question_with_an_answer_too_long_for_its_row_stays_text() {
    let of = |words: usize, others: usize| {
        let mut answers = vec![json!({ "title": "word ".repeat(words), "correct": true })];
        answers.extend((0..others).map(|i| json!({ "title": format!("Other {i}") })));
        import_of(
            &one_lesson(vec![block(
                "knowledgeCheck",
                "x",
                json!([question("MULTIPLE_CHOICE", json!(answers))]),
            )]),
            &[],
        )
    };
    let asked = |got: &Imported| slides(got)[0].question.is_some();
    // Two lines fit the usual row, and only one the lowest.
    assert!(asked(&of(5, 1)) && asked(&of(20, 1)) && asked(&of(5, 11)));
    for got in [of(80, 1), of(20, 11)] {
        assert!(!asked(&got));
        assert!(notes(&got).contains("too long for its row"));
        assert!(!learner_sees(&got, "(right)"));
        assert_eq!(got.course.comments.len(), 1);
    }
}

#[test]
fn a_question_nested_in_a_quiz_lesson_is_scored() {
    let ok = json!([{ "title": "A", "correct": true }, { "title": "B" }]);
    let got = import_of(
        &json!({ "course": { "title": "C", "lessons": [
            { "type": "quiz", "title": "Test",
                "items": [{ "inner": [question("MULTIPLE_CHOICE", ok)] }] }] } }),
        &[],
    );
    assert!(!slides(&got)[0].question.as_ref().unwrap().practice);
    assert!(notes(&got).contains("1 in quiz lessons are scored"));
}

#[test]
fn a_dropped_question_is_not_reported_as_kept() {
    let answers = json!([{ "title": "Quartz", "correct": true }]);
    let got = import_of(
        &one_lesson(vec![block(
            "knowledgeCheck",
            "x",
            json!([question("FILL_IN", answers.clone()), { "type": "FILL_IN", "answers": answers }]),
        )]),
        &[],
    );
    assert_eq!(slides(&got).len(), 1);
    let notes = notes(&got);
    assert!(notes.contains("1 of the kind \"question FILL_IN\" were kept as text"));
    assert!(notes.contains("1 of the kind \"question FILL_IN\" had no text"));
}

#[test]
fn comments_are_limited_for_a_question_and_for_an_import() {
    let long: String = (0..60_000).map(|i| format!("w{i} ")).collect();
    let got = import_of(
        &one_lesson(vec![block(
            "knowledgeCheck",
            "x",
            json!([question(
                "FILL_IN",
                json!([{ "title": "No", "feedback": long }, { "title": "Yes", "correct": true }])
            )]),
        )]),
        &[],
    );
    assert_eq!(got.course.comments.len(), 10);
    // The right answer comes first, so a cut does not lose it.
    assert!(got.course.comments[0].text.contains("2. Yes (right)"));
    assert!(notes(&got).contains("1 questions kept as text were too long for their comments"));

    let one = question("FILL_IN", json!([{ "title": "Yes", "correct": true }]));
    let got = import_of(
        &one_lesson(vec![block("knowledgeCheck", "x", json!(vec![one; 503]))]),
        &[],
    );
    assert_eq!(slides(&got).len(), 503);
    assert_eq!(got.course.comments.len(), 500);
    assert!(notes(&got).contains("at most 500 comments, so 3 more"));
}

#[test]
fn media_of_other_kinds_is_reported_whatever_its_value() {
    let item = |media: Value| json!({ "caption": "<p>x</p>", "media": media });
    let got = import_of(
        &one_lesson(vec![block(
            "multimedia",
            "embed",
            json!([
                item(json!({ "embed": "https://example.com/m" })),
                item(json!({ "attachment": {} })),
                item(json!({ "video": "clip.mp4" })),
                item(json!({ "embed": null, "poster": "" }))
            ]),
        )]),
        &[],
    );
    let notes = notes(&got);
    assert!(notes.contains("\"embed\" (https://example.com/m) was left out"));
    assert!(notes.contains("\"attachment\" was left out"));
    assert!(notes.contains("\"video\" (clip.mp4) was left out"));
    assert_eq!(notes.matches("Media of the kind").count(), 3);
}

#[test]
fn a_very_long_solution_is_split_over_comments_and_kept_whole() {
    let answers = json!([
        { "title": "A", "feedback": "é".repeat(50_000) },
        { "title": "B", "correct": true, "feedback": "last words" }]);
    let got = import_of(
        &one_lesson(vec![block(
            "knowledgeCheck",
            "x",
            json!([question("SOMETHING", answers)]),
        )]),
        &[],
    );
    let whole = comments_on(&got, slides(&got)[0]).concat();
    assert!(got.course.comments.len() > 3);
    assert_eq!(whole.matches('é').count(), 50_000);
    assert!(whole.contains("2. B (right)\nFeedback: last words"));
}

#[test]
fn other_media_and_content_nested_too_deep_are_reported() {
    let mut deep = json!({ "paragraph": "<p>Buried</p>" });
    for _ in 0..12 {
        deep = json!({ "inner": deep });
    }
    let got = import_of(
        &one_lesson(vec![
            block(
                "multimedia",
                "embed",
                json!([{ "caption": "<p>A map</p>", "media": { "embed": { "src": "https://example.com/m" } } }]),
            ),
            block("cards", "stack", json!([deep])),
        ]),
        &[],
    );
    assert!(!slides(&got).iter().any(|s| text_in(s).contains("Buried")));
    let notes = notes(&got);
    assert!(notes.contains("Media of the kind \"embed\""));
    assert!(notes.contains("1 parts nested more than 8 levels deep"));
}
