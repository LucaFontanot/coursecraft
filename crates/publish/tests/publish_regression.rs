//! Regression tests for published packages: escaping across all standards,
//! language packages, and font coverage for answer-review lines.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeSet;
use std::sync::Arc;

use coursecraft_course::{Course, CourseLanguage, FontStyle, LanguagePart, Translation};
use coursecraft_publish::{
    PackageFile, PackageInput, PackageStandard, PublishCoveringFont, PublishCoveringLookup,
    PublishFontLookup, PublishFontProvider, ReviewOptions, auto_embed_fonts,
    build_package_standard, build_review_files, course_needs_fallback_fonts, language_packages,
};
use serde_json::json;
use skrifa::{FontRef, MetadataProvider};

fn fake_player_files() -> Vec<PackageFile> {
    let index = include_bytes!("../../../apps/coursecraft-player/index.html");
    let guard = include_bytes!("../../../apps/coursecraft-player/loading_guard.js");
    vec![
        PackageFile {
            path: "index.html".to_owned(),
            bytes: Arc::from(index.as_slice()),
        },
        PackageFile {
            path: "loading_guard.js".to_owned(),
            bytes: Arc::from(guard.as_slice()),
        },
        PackageFile {
            path: "coursecraft-player.js".to_owned(),
            bytes: Arc::from(b"export function run() {}\n".as_slice()),
        },
        PackageFile {
            path: "coursecraft-player_bg.wasm".to_owned(),
            bytes: Arc::from(b"\0asm\x01\0\0\0".as_slice()),
        },
    ]
}

fn find_file<'a>(files: &'a [PackageFile], path: &str) -> Option<&'a [u8]> {
    files
        .iter()
        .find(|f| f.path == path)
        .map(|f| f.bytes.as_ref())
}

fn hostile_course() -> Course {
    serde_json::from_value(json!({
        "schema_version": 1,
        "id": "c-hostile",
        "title": "Title </title></script><img src=x onerror=alert(1)> & \" ' ]]> \u{0000}\u{000b}\u{ffff}",
        "language": "en\" onload=\"alert(1)",
        "strings": {
            "loading": "Load </script><svg onload=alert(1)> & \" '",
            "reloadPage": "Reload </button><img src=x>",
            "playerError": "Err \"</script><img src=x>\\n'&"
        },
        "glossary": [
            { "id": "g1", "term": "Term <b>&]]></b>", "definition": "Def </script><img src=x>" }
        ],
        "resources": [
            { "id": "r1", "title": "Bad JS link", "target": { "kind": "url", "url": "javascript:alert(1)" } },
            { "id": "r2", "title": "Good <link> & \"x\"", "target": { "kind": "url", "url": "https://example.com/?a=1&b=2" } }
        ],
        "comments": [{
            "id": "cm1",
            "slide_id": "s1",
            "time_ms": 0,
            "x": 10.0,
            "y": 10.0,
            "reviewer": "Reviewer </script><img src=x>",
            "date": "2026-12-28T00:00:00Z",
            "text": "Comment </script><img src=x> & ]]>",
            "status": "open"
        }],
        "scenes": [{
            "id": "sc1",
            "title": "Scene <1> & ]]> \"q\"",
            "slides": [{
                "id": "s1",
                "title": "Slide </title><script>x</script> & ]]> \u{0000}",
                "notes": "Notes <img src=x> ]]> \u{000b}",
                "duration_ms": 5000,
                "objects": [
                    {
                        "id": "t1",
                        "kind": {
                            "type": "text",
                            "text": "Body </script><img src=x> & \" ' ]]>",
                            "runs": [
                                { "text": "Bad link", "link": { "type": "url", "url": "javascript:alert(2)" } },
                                { "text": " Ok & <tag>", "link": { "type": "url", "url": "https://example.com/p?x=1&y=2" } }
                            ],
                            "style": { "font": "Inter", "size": 20, "color": "#111111" }
                        },
                        "frame": { "x": 10, "y": 10, "w": 300, "h": 60 }
                    }
                ],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Q? </script> ]]> & \" '",
                    "points": 10,
                    "choices": [
                        { "id": "c1", "text": "Ans <b>1</b> ]]>", "correct": true },
                        { "id": "c2", "text": "Ans \"2\" & '3'", "correct": false }
                    ]
                },
                "triggers": [
                    { "when": { "event": "submit" }, "action": { "action": "submit_question" } }
                ]
            }]
        }]
    }))
    .expect("hostile course")
}

#[test]
fn published_packages_escape_hostile_text_and_strip_comments() {
    let course = hostile_course();
    let json_text = course.to_json_compact().expect("json");
    let player = fake_player_files();
    let no_media = |_: &str| -> Option<Arc<[u8]>> { None };

    let input = PackageInput {
        course: &course,
        course_json: &json_text,
        player_files: &player,
        media: &no_media,
        transcoder: None,
        progress: None,
        cancel: None,
    };

    let standards = [
        ("web", PackageStandard::Web),
        (
            "scorm12",
            PackageStandard::Scorm(coursecraft_scorm::Standard::Scorm12),
        ),
        (
            "scorm2004",
            PackageStandard::Scorm(coursecraft_scorm::Standard::Scorm2004),
        ),
        (
            "xapi",
            PackageStandard::Xapi(coursecraft_xapi::Flavor::Xapi),
        ),
        (
            "cmi5",
            PackageStandard::Xapi(coursecraft_xapi::Flavor::Cmi5),
        ),
        ("cartridge", PackageStandard::Cartridge),
    ];

    for (name, std) in standards {
        let files = build_package_standard(&input, std)
            .unwrap_or_else(|e| panic!("{name} publish failed: {e}"));
        assert!(!files.is_empty(), "{name}: empty package");

        for file in &files {
            let lower = file.path.to_ascii_lowercase();
            if lower.ends_with(".xml") {
                let xml = std::str::from_utf8(&file.bytes)
                    .unwrap_or_else(|e| panic!("{name}/{}: invalid UTF-8: {e}", file.path));
                roxmltree::Document::parse(xml)
                    .unwrap_or_else(|e| panic!("{name}/{}: invalid XML: {e}\n{xml}", file.path));
                assert!(!xml.contains("<img src=x"), "{name}/{}", file.path);
                assert!(!xml.contains("javascript:alert"), "{name}/{}", file.path);
            } else if lower.ends_with(".json") {
                let text = std::str::from_utf8(&file.bytes)
                    .unwrap_or_else(|e| panic!("{name}/{}: invalid UTF-8: {e}", file.path));
                serde_json::from_str::<serde_json::Value>(text)
                    .unwrap_or_else(|e| panic!("{name}/{}: invalid JSON: {e}", file.path));
            } else if lower.ends_with(".html") {
                let html = std::str::from_utf8(&file.bytes)
                    .unwrap_or_else(|e| panic!("{name}/{}: invalid UTF-8: {e}", file.path));
                assert!(!html.contains("<img src=x"), "{name}/{}", file.path);
                assert!(!html.contains("<svg onload"), "{name}/{}", file.path);
                assert!(!html.contains("onload=\"alert"), "{name}/{}", file.path);
                assert!(!html.contains("javascript:alert"), "{name}/{}", file.path);
            } else if file.path == "loading_guard.js" {
                let js = std::str::from_utf8(&file.bytes).expect("utf8");
                assert!(!js.contains("</script>"), "{name}/loading_guard.js");
            }
        }

        if let Some(cj) = find_file(&files, "course.json") {
            let parsed: Course = serde_json::from_slice(cj).expect("course.json");
            assert!(parsed.comments.is_empty(), "{name}: comments leaked");
        }
    }

    let review = build_review_files(&input, &|_| None, &ReviewOptions::default())
        .expect("review publish failed");
    let review_html =
        std::str::from_utf8(find_file(&review.files, "review.html").expect("review.html"))
            .expect("utf8");
    assert!(!review_html.contains("<img src=x"));
    assert!(!review_html.contains("<svg onload"));
    assert!(!review_html.contains("onload=\"alert"));
    assert!(!review_html.contains("</title></script>"));
}

/// Build a test font whose cmap covers `chars` using Lato's outlines.
fn font_covering(chars: &BTreeSet<char>) -> Vec<u8> {
    let lato = std::fs::read(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../open-fonts/fonts/lato/regular.ttf"),
    )
    .expect("read lato");
    let count = u32::try_from(chars.len()).expect("count");
    let mut cmap: Vec<u8> = Vec::new();
    for value in [0u16, 1, 3, 10] {
        cmap.extend(value.to_be_bytes());
    }
    cmap.extend(12u32.to_be_bytes());
    for value in [12u16, 0] {
        cmap.extend(value.to_be_bytes());
    }
    for value in [16 + count * 12, 0, count] {
        cmap.extend(value.to_be_bytes());
    }
    for &ch in chars {
        for value in [u32::from(ch), u32::from(ch), 5] {
            cmap.extend(value.to_be_bytes());
        }
    }
    let word = |at: usize| u32::from_be_bytes(lato[at..at + 4].try_into().unwrap()) as usize;
    let tables = usize::from(u16::from_be_bytes([lato[4], lato[5]]));
    let mut header = lato[..12].to_vec();
    let mut body: Vec<u8> = Vec::new();
    let body_at = 12 + tables * 16;
    for record in 0..tables {
        let at = 12 + record * 16;
        let tag = &lato[at..at + 4];
        let table = if tag == b"cmap" {
            cmap.as_slice()
        } else {
            &lato[word(at + 8)..word(at + 8) + word(at + 12)]
        };
        header.extend(tag);
        header.extend([0; 4]);
        header.extend(u32::try_from(body_at + body.len()).unwrap().to_be_bytes());
        header.extend(u32::try_from(table.len()).unwrap().to_be_bytes());
        body.extend(table);
        while !body.len().is_multiple_of(4) {
            body.push(0);
        }
    }
    header.extend(body);
    header
}

struct CoveringProvider(Arc<[u8]>);

impl PublishFontProvider for CoveringProvider {
    fn lookup_font(&self, _family: &str, _style: FontStyle) -> PublishFontLookup {
        PublishFontLookup::Missing
    }

    fn lookup_covering(&self, ch: char, _prefer: Option<&str>) -> PublishCoveringLookup {
        if coursecraft_media::font_covers_chars(&self.0, 0, &[ch]) == [true] {
            PublishCoveringLookup::Found(PublishCoveringFont {
                family: "CoveringSans".into(),
                style: FontStyle::Regular,
                weight: None,
                bytes: Arc::clone(&self.0),
                extension: "ttf",
                face_index: 0,
            })
        } else {
            PublishCoveringLookup::Missing
        }
    }
}

#[test]
fn fallback_font_covers_drag_drop_object_names_in_review_lines() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "dd-ja-fallback",
        "title": "Test",
        "language": "ja",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "DD",
                "objects": [
                    {
                        "id": "d1",
                        "name": "林檎",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#cccccc" },
                        "frame": { "x": 40, "y": 140, "w": 100, "h": 50 }
                    },
                    {
                        "id": "t1",
                        "name": "籠",
                        "kind": { "type": "shape", "shape": "rectangle", "fill": "#eeeeee" },
                        "frame": { "x": 300, "y": 140, "w": 100, "h": 50 }
                    }
                ],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "drag_drop",
                    "prompt": "Drag",
                    "choices": [],
                    "points": 10,
                    "drag_items": [{ "item": "d1", "target": "t1" }],
                    "drop_targets": ["t1"]
                }
            }]
        }]
    }))
    .expect("course");

    assert!(course_needs_fallback_fonts(&course, &[]));

    let mut all_chars: BTreeSet<char> = coursecraft_course::CHROME_STRINGS
        .iter()
        .filter_map(|(k, _)| coursecraft_course::player_label(Some("ja"), k))
        .flat_map(str::chars)
        .filter(|&ch| !coursecraft_media::text_metrics::bundled_fonts_can_draw(ch))
        .collect();
    all_chars.extend("林檎籠".chars());

    let provider = CoveringProvider(Arc::from(font_covering(&all_chars)));
    let result = auto_embed_fonts(&course, Some(&provider));
    assert!(!result.fallback_files.is_empty(), "expected fallback font");

    for ch in ['林', '檎', '籠'] {
        let covered = result
            .fallback_files
            .iter()
            .any(|(_, bytes)| coursecraft_media::font_covers_chars(bytes, 0, &[ch]) == [true]);
        assert!(covered, "fallback font must cover review-line glyph {ch}");
    }
}

#[test]
fn author_font_subset_covers_review_labels_in_all_languages() {
    let ttf_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../open-fonts/fonts/lato/regular.ttf");
    let font_bytes: Arc<[u8]> = Arc::from(std::fs::read(&ttf_path).expect("read lato"));

    let mut course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "ml-sub",
        "title": "Course",
        "language": "en",
        "theme": {
            "accent": "#2F6FEB",
            "background": "#FFFFFF",
            "text": "#1F1F1F",
            "font": "Lato"
        },
        "fonts": [{
            "family": "Lato",
            "style": "regular",
            "src": "fonts/lato.ttf"
        }],
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s_num",
                "title": "Num",
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "numeric",
                    "prompt": "Q",
                    "choices": [],
                    "points": 10,
                    "answer_style": { "font": "Inter", "size": 20, "color": "#1F1F1F" },
                    "numeric_answers": [{ "condition": "equal_to", "value": 42.5 }]
                }
            }]
        }]
    }))
    .expect("course");

    for tag in ["de", "fr", "pl", "tr", "vi"] {
        let mut lang = CourseLanguage::new(tag);
        lang.texts.insert(
            "course/title".into(),
            Translation {
                source: "Course".into(),
                text: format!("Kurs-{tag}"),
            },
        );
        course.languages.push(lang);
    }

    let json_text = course.to_json_compact().expect("json");
    let player = fake_player_files();
    let media = |src: &str| -> Option<Arc<[u8]>> {
        (src == "fonts/lato.ttf").then(|| Arc::clone(&font_bytes))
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

    let out_font = find_file(&files, "media/fonts/lato.ttf").expect("subset font");
    let orig_ref = FontRef::new(&font_bytes).expect("orig");
    let sub_ref = FontRef::new(out_font).expect("sub");

    for tag in ["en", "de", "fr", "pl", "tr", "vi"] {
        let label = coursecraft_course::player_label(Some(tag), "correctAnswer")
            .unwrap_or("Correct answer: {answer}");
        let missing: Vec<char> = label
            .chars()
            .filter(|ch| !ch.is_whitespace() && *ch != '{' && *ch != '}')
            .filter(|&ch| {
                orig_ref.charmap().map(ch).is_some() && sub_ref.charmap().map(ch).is_none()
            })
            .collect();
        assert!(missing.is_empty(), "lang {tag}: missing {missing:?}");
    }
}

#[test]
fn language_packages_exclude_captions_only_and_set_lang() {
    let mut course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "multi-14",
        "title": "Main Course",
        "language": "en",
        "scenes": [{
            "id": "sc1",
            "title": "Scene 1",
            "slides": [{
                "id": "s1",
                "title": "Slide 1",
                "duration_ms": 3000,
                "objects": [{
                    "id": "t1",
                    "kind": { "type": "text", "text": "Hello", "style": { "font": "Inter", "size": 20, "color": "#111111" } },
                    "frame": { "x": 10, "y": 10, "w": 200, "h": 50 }
                }]
            }]
        }]
    }))
    .expect("course");

    let langs = [
        "de", "es", "fr", "id", "it", "ja", "ko", "nl", "pl", "pt-BR", "th", "tr", "vi", "zh-Hans",
    ];
    for tag in langs {
        let mut l = CourseLanguage::new(tag);
        l.texts.insert(
            "course/title".into(),
            Translation {
                source: "Main Course".into(),
                text: format!("Course {tag}"),
            },
        );
        course.languages.push(l);
    }
    let mut cap_only = CourseLanguage::new("ar");
    cap_only.off = [
        LanguagePart::Slides,
        LanguagePart::Media,
        LanguagePart::Player,
    ]
    .into();
    course.languages.push(cap_only);

    let pkgs = language_packages(&course);
    assert_eq!(pkgs.len(), 1 + langs.len());
    let player = fake_player_files();
    let no_media = |_: &str| -> Option<Arc<[u8]>> { None };

    let mut ids = BTreeSet::new();
    for pkg in &pkgs {
        assert!(
            ids.insert(pkg.course.id.clone()),
            "duplicate id {}",
            pkg.course.id
        );
        let json = pkg.course.to_json_compact().expect("json");
        let files = build_package_standard(
            &PackageInput {
                course: &pkg.course,
                course_json: &json,
                player_files: &player,
                media: &no_media,
                transcoder: None,
                progress: None,
                cancel: None,
            },
            PackageStandard::Scorm(coursecraft_scorm::Standard::Scorm12),
        )
        .unwrap_or_else(|e| panic!("publish {} failed: {e}", pkg.tag));
        let manifest = std::str::from_utf8(find_file(&files, "imsmanifest.xml").unwrap()).unwrap();
        roxmltree::Document::parse(manifest).unwrap();
        let index = std::str::from_utf8(find_file(&files, "index.html").unwrap()).unwrap();
        assert!(
            index
                .to_ascii_lowercase()
                .contains(&format!("lang=\"{}\"", pkg.tag.to_ascii_lowercase())),
            "{}: missing lang attribute",
            pkg.tag
        );
    }
}

#[test]
fn cartridge_uses_placed_choice_object_text() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "choice-obj",
        "title": "Choices",
        "scenes": [{
            "id": "sc1",
            "title": "S1",
            "slides": [{
                "id": "s1",
                "title": "S",
                "objects": [
                    {
                        "id": "o1",
                        "kind": { "type": "text", "text": "Quartz", "style": { "font": "Inter", "size": 18, "color": "#111111" } },
                        "frame": { "x": 10, "y": 100, "w": 200, "h": 40 }
                    },
                    {
                        "id": "o2",
                        "kind": { "type": "text", "text": "Zephyr", "style": { "font": "Inter", "size": 18, "color": "#111111" } },
                        "frame": { "x": 10, "y": 160, "w": 200, "h": 40 }
                    }
                ],
                "triggers": [{ "when": { "event": "submit" }, "action": { "action": "submit_question" } }],
                "question": {
                    "kind": "multiple_choice",
                    "prompt": "Pick",
                    "points": 10,
                    "choices": [
                        { "id": "c1", "text": "", "object": "o1", "correct": true },
                        { "id": "c2", "text": "", "object": "o2", "correct": false }
                    ]
                }
            }]
        }]
    }))
    .expect("course");
    assert!(
        course
            .validate()
            .iter()
            .all(|i| i.severity != coursecraft_course::Severity::Error)
    );
    let json_text = course.to_json_compact().expect("json");
    let player = fake_player_files();
    let no_media = |_: &str| -> Option<Arc<[u8]>> { None };
    let files = build_package_standard(
        &PackageInput {
            course: &course,
            course_json: &json_text,
            player_files: &player,
            media: &no_media,
            transcoder: None,
            progress: None,
            cancel: None,
        },
        PackageStandard::Cartridge,
    )
    .expect("cartridge");
    let quiz = std::str::from_utf8(find_file(&files, "quiz1/assessment.xml").unwrap()).unwrap();
    assert!(quiz.contains("Quartz"), "{quiz}");
    assert!(quiz.contains("Zephyr"), "{quiz}");
}
