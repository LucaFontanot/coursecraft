//! Tests for the Common Cartridge export.

use super::*;
use serde_json::{Value as Json, json};

fn object(id: &str, kind: Json) -> Json {
    json!({ "id": id, "name": id, "kind": kind, "frame": { "x": 0, "y": 0, "w": 100, "h": 40 } })
}

fn text(id: &str, text: &str) -> Json {
    object(id, json!({ "type": "text", "text": text }))
}

fn slide(id: &str, title: &str, objects: Json) -> Json {
    json!({ "id": id, "title": title, "objects": objects })
}

fn asked(id: &str, question: Json) -> Json {
    let mut base = json!({ "prompt": format!("{id} prompt"), "choices": [], "points": 10 });
    merge(&mut base, question);
    let mut slide = slide(id, id, json!([]));
    slide["question"] = base;
    slide
}

fn merge(into: &mut Json, from: Json) {
    if let (Json::Object(into), Json::Object(from)) = (into, from) {
        into.extend(from);
    }
}

fn choice(id: &str, text: &str, correct: bool) -> Json {
    json!({ "id": id, "text": text, "correct": correct })
}

/// A course with a rich page, a layer, a media clip and a question of every kind.
fn busy() -> Json {
    let mut intro = slide(
        "intro",
        "Intro <b> & \"co\"",
        json!([
            text("same", "Intro <b> & \"co\""),
            object(
                "rich",
                json!({ "type": "text", "text": "Read this\nOne\nTwo\nHi %Name%, 100%% of %Nobody%",
                "runs": [
                    { "text": "Read " },
                    { "text": "this", "bold": true, "link": { "type": "url", "url": "https://example.com/a?b=1&c=2" } },
                    { "text": "\nOne\nTwo\nHi %Name%, 100%% of %Nobody%" }
                ],
                "paragraphs": [{}, { "list": "bullet" }, { "list": "bullet" }, {}] })
            ),
            text("script", "<script>alert(1)</script>"),
            object(
                "pic",
                json!({ "type": "image", "src": "a b.png", "alt": "A \"cat\"" })
            ),
            object(
                "clip",
                json!({ "type": "video", "src": "clip.mp4", "captions": "clip.vtt" })
            ),
            object(
                "site",
                json!({ "type": "button", "label": "Open the site" })
            ),
            object("bad", json!({ "type": "button", "label": "Nothing" })),
        ]),
    );
    intro["notes"] = json!("Said aloud <here>");
    intro["triggers"] = json!([
        { "when": { "event": "click", "object": "site" }, "action": { "action": "open_url", "url": "https://example.com/" } },
        { "when": { "event": "click", "object": "bad" }, "action": { "action": "open_url", "url": "javascript:alert(1)" } }
    ]);
    intro["layers"] =
        json!([{ "id": "more", "name": "More", "objects": [text("hidden", "Tucked away")] }]);

    let mut one = asked(
        "single",
        json!({ "kind": "multiple_choice", "correct_layer": "well", "incorrect_layer": "almost",
            "choices": [choice("a", "Yes ]]> <i>", true), choice("b", "No", false), choice("c", "Maybe", false)] }),
    );
    one["question"]["choices"][1]["feedback_layer"] = json!("look");
    one["objects"] = json!([object(
        "map",
        json!({ "type": "image", "src": "a b.png", "alt": "Map" })
    )]);
    one["layers"] = json!([
        { "id": "well", "name": "Well", "objects": [text("w", "Well done")] },
        { "id": "almost", "name": "Almost", "objects": [text("l", "Almost")] },
        { "id": "look", "name": "Look", "objects": [text("k", "Look again")] }
    ]);

    let mut dragged = asked(
        "drag",
        json!({ "kind": "drag_drop",
            "drag_items": [{ "item": "bread", "target": "dry" }, { "item": "stone" }],
            "drop_targets": ["cold", "dry"] }),
    );
    dragged["objects"] = json!([
        text("bread", "Bread"),
        text("stone", "Stone"),
        text("cold", "Cold"),
        text("dry", "Dry")
    ]);

    let bank_question = |id: &str, right: bool| {
        asked(
            id,
            json!({ "kind": "true_false",
                "choices": [choice("f", "False", !right), choice("t", "True", right)] }),
        )
    };
    let mut draw = slide("draw", "Draw", json!([]));
    draw["draw"] = json!({ "bank": "bank", "count": 1 });
    let mut again = slide("again", "Draw again", json!([]));
    again["draw"] = json!({ "bank": "bank", "count": 1 });

    json!({
        "schema_version": 1, "id": "busy course", "title": "Course & more", "language": "es",
        "slide_size": { "w": 1280, "h": 720 },
        "variables": [{ "name": "Name", "value": "Ada" }],
        "banks": [{ "id": "bank", "title": "Bank", "slides": [bank_question("b1", true), bank_question("b2", false)] }],
        "scenes": [
            { "id": "s1", "title": "Part 1", "slides": [
                intro, one,
                asked("several", json!({ "kind": "multiple_response",
                    "choices": [choice("a", "A", true), choice("b", "B", false), choice("c", "C", true)] })),
                asked("typed", json!({ "kind": "fill_in", "accepted": ["Paris", "Paris & co", " "] })),
                asked("exact", json!({ "kind": "fill_in", "accepted": ["ABC"], "case_sensitive": true })),
                asked("number", json!({ "kind": "numeric", "numeric_answers": [{ "condition": "equal_to", "value": 1.5 }] })),
                asked("pairs", json!({ "kind": "matching", "pairs": [
                    { "id": "p1", "left": "Cat", "right": "Meow" }, { "id": "p2", "left": "Dog", "right": "Bark" }] })),
                dragged,
                asked("steps", json!({ "kind": "sequence", "choices": [choice("z", "Zed", false), choice("a", "Alpha", false)] })),
                asked("blanks", json!({ "kind": "word_bank", "word_bank_text": "The {sun} is {hot}", "word_bank_distractors": ["moon"] })),
                asked("essay", json!({ "kind": "essay" }))
            ] },
            { "id": "s2", "title": "Part 2", "slides": [
                draw, again, slide("end", "End", json!([text("bye", "Goodbye")]))
            ] }
        ]
    })
}

fn course(json: Json) -> Course {
    Course::from_json(&json.to_string()).expect("course")
}

fn media(src: &str) -> Option<Arc<[u8]>> {
    match src {
        "a b.png" => Some(Arc::from(b"\x89PNG".as_slice())),
        "clip.mp4" => Some(Arc::from(b"not a real clip".as_slice())),
        "clip.vtt" => Some(Arc::from(
            b"WEBVTT\n\n00:00.000 --> 00:01.000\nHello & welcome\n".as_slice(),
        )),
        _ => None,
    }
}

fn try_build(course: &Course) -> Result<Vec<PackageFile>, PublishError> {
    let json = course.to_json_compact().expect("json");
    crate::build_package_standard(
        &PackageInput {
            course,
            course_json: &json,
            // The cartridge needs no player.
            player_files: &[],
            media: &media,
            transcoder: None,
            progress: None,
            cancel: None,
        },
        PackageStandard::Cartridge,
    )
}

fn made(course: &Course) -> HashMap<String, String> {
    try_build(course)
        .expect("cartridge")
        .into_iter()
        .map(|f| (f.path, String::from_utf8_lossy(&f.bytes).into_owned()))
        .collect()
}

fn named<'a>(
    node: roxmltree::Node<'a, 'a>,
    tag: &'static str,
) -> impl Iterator<Item = roxmltree::Node<'a, 'a>> {
    node.descendants()
        .filter(move |n| n.tag_name().name() == tag)
}

#[test]
fn a_slide_becomes_a_page_with_what_it_says() {
    let files = made(&course(busy()));
    let page = &files["pages/001.html"];
    assert!(
        page.contains("<title>Intro &lt;b&gt; &amp; &quot;co&quot;</title>"),
        "{page}"
    );
    assert!(page.contains("<html lang=\"es\" dir=\"ltr\">"));
    assert_eq!(
        page.matches("Intro &lt;b&gt;").count(),
        2,
        "said once in the body"
    );
    assert!(page.contains(
        "<p>Read <a href=\"https://example.com/a?b=1&amp;c=2\" target=\"_blank\" rel=\"noopener noreferrer\"><strong>this</strong></a></p>"
    ), "{page}");
    assert!(
        page.contains("<ul>\n<li>One</li>\n<li>Two</li>\n</ul>"),
        "{page}"
    );
    assert!(page.contains("Hi Ada, 100% of %Nobody%"), "{page}");
    assert!(page.contains("&lt;script&gt;") && !page.contains("<script"));
    assert!(!page.contains("javascript:"));
    assert!(page.contains("<img src=\"../media/a%20b.png\" alt=\"A &quot;cat&quot;\""));
    assert!(page.contains("<video controls src=\"../media/clip.mp4\""));
    assert!(page.contains("<track kind=\"captions\" src=\"../media/clip.vtt\""));
    assert!(page.contains("Hello &amp; welcome"), "what the clip says");
    assert!(page.contains(">Open the site</a>"));
    assert!(page.contains("<h2>More</h2>") && page.contains("Tucked away"));
    assert!(page.contains("Said aloud &lt;here&gt;"), "the transcript");
    assert!(!files.contains_key("index.html") && !files.contains_key("course.json"));
}

#[test]
fn a_page_says_which_language_its_parts_are_in() {
    let mut json = busy();
    merge(&mut json, json!({ "language": "it" }));
    let mut course = course(json);
    let one = made(&course);
    let marked = |files: &HashMap<String, String>| {
        files
            .iter()
            .filter(|(path, _)| path.starts_with("pages/"))
            .any(|(_, page)| page.contains("<div lang="))
    };
    assert!(!marked(&one));
    course.shown = Some(coursecraft_course::ShownLanguage {
        tag: "de".to_owned(),
        slides: "ar".to_owned(),
        captions: "de".to_owned(),
    });
    let two = made(&course);
    let page = two
        .values()
        .find(|page| page.contains("srclang"))
        .expect("a page with captions");
    assert!(page.contains("<html lang=\"it\" dir=\"ltr\">"), "{page}");
    assert!(page.contains("<div lang=\"ar\" dir=\"rtl\">"), "{page}");
    assert!(page.contains("srclang=\"de\""), "{page}");
}

#[test]
fn the_manifest_names_every_file_once_and_only_what_is_there() {
    let list = try_build(&course(busy())).expect("cartridge");
    assert_eq!(list[0].path, "imsmanifest.xml", "first in the zip");
    let files: HashSet<String> = list
        .iter()
        .skip(1)
        .map(|f| f.path.replace(' ', "%20"))
        .collect();
    let xml = String::from_utf8(list[0].bytes.to_vec()).expect("text");
    let doc = roxmltree::Document::parse(&xml).expect("well formed");
    let root = doc.root();
    let of = |tag, attr: &str| -> Vec<String> {
        named(root, tag)
            .filter_map(|n| n.attribute(attr).map(str::to_owned))
            .collect()
    };
    let hrefs = of("file", "href");
    assert_eq!(hrefs.len(), files.len(), "{hrefs:?} {files:?}");
    assert!(
        hrefs.iter().all(|f| files.contains(f)),
        "{hrefs:?} {files:?}"
    );
    let ids: HashSet<String> = of("resource", "identifier").into_iter().collect();
    for used in of("item", "identifierref")
        .into_iter()
        .chain(of("dependency", "identifierref"))
    {
        assert!(ids.contains(&used), "{used}");
    }
    let titles: Vec<&str> = named(root, "title")
        .filter(|n| n.parent().is_some_and(|p| p.tag_name().name() == "item"))
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(
        titles,
        [
            "Part 1",
            "Intro <b> & \"co\"",
            "Part 1 – Quiz",
            "essay",
            "Part 2",
            "Part 2 – Quiz",
            "End"
        ]
    );
    assert_eq!(
        named(root, "manifest")
            .next()
            .and_then(|m| m.attribute("identifier")),
        Some("cartridge_busy_course")
    );
}

#[test]
fn a_quiz_asks_every_question_with_its_answers() {
    let files = made(&course(busy()));
    let quiz = &files["quiz1/assessment.xml"];
    let doc = roxmltree::Document::parse(quiz).expect("well formed");
    let items: Vec<_> = named(doc.root(), "item").collect();
    let titles: Vec<&str> = items.iter().filter_map(|i| i.attribute("title")).collect();
    assert_eq!(
        titles,
        [
            "single",
            "several",
            "typed",
            "exact",
            "number",
            "pairs (1/2)",
            "pairs (2/2)",
            "drag",
            "steps (1/2)",
            "steps (2/2)",
            "blanks (1/2)",
            "blanks (2/2)"
        ]
    );
    assert!(quiz.contains("$IMS-CC-FILEBASE$../media/a%20b.png"));

    // Its own feedback, the question's, and what is right.
    let rules: Vec<Vec<&str>> = named(items[0], "respcondition")
        .map(|r| {
            named(r, "displayfeedback")
                .filter_map(|n| n.attribute("linkrefid"))
                .collect()
        })
        .collect();
    assert_eq!(
        rules,
        [
            vec!["correct_fb"],
            vec!["answer_2_fb"],
            vec!["general_incorrect_fb"],
            vec!["general_incorrect_fb"]
        ]
    );
    for (what, id) in [
        ("Well done", "correct_fb"),
        ("Almost", "general_incorrect_fb"),
        ("Look again", "answer_2_fb"),
    ] {
        let feedback = named(items[0], "itemfeedback")
            .find(|n| n.attribute("ident") == Some(id))
            .expect(id);
        assert!(
            feedback
                .descendants()
                .filter_map(|n| n.text())
                .any(|t| t.contains(what))
        );
        assert_eq!(
            feedback.first_element_child().map(|n| n.tag_name().name()),
            Some("flow_mat")
        );
    }

    let right = |item: roxmltree::Node<'_, '_>| -> Vec<String> {
        named(item, "varequal")
            .filter(|v| {
                v.parent().is_none_or(|p| p.tag_name().name() != "not")
                    && v.ancestors()
                        .find(|a| a.tag_name().name() == "respcondition")
                        .is_some_and(|r| named(r, "setvar").next().is_some())
            })
            .filter_map(|v| v.text().map(str::to_owned))
            .collect()
    };
    assert_eq!(right(items[0]), ["answer_1"]);
    assert_eq!(right(items[1]), ["answer_1", "answer_3"]);
    assert_eq!(right(items[2]), ["Paris", "Paris & co"]);
    assert_eq!(right(items[3]), ["ABC"]);
    assert_eq!(
        right(items[4]),
        ["1,5", "1.5"],
        "as the course language writes it too"
    );
    let label = |item: roxmltree::Node<'_, '_>, id: &str| -> String {
        named(item, "response_label")
            .find(|n| n.attribute("ident") == Some(id))
            .map(|n| {
                n.descendants()
                    .filter(|d| d.is_text())
                    .filter_map(|d| d.text())
                    .collect()
            })
            .unwrap_or_default()
    };
    let picked: Vec<String> = items[5..]
        .iter()
        .flat_map(|item| right(*item).into_iter().map(|id| label(*item, &id)))
        .collect();
    assert_eq!(
        picked,
        ["Meow", "Bark", "Dry", "Zed", "Alpha", "sun", "hot"]
    );
    assert_eq!(label(items[0], "answer_1"), "Yes ]]> <i>");
}

#[test]
fn true_and_false_use_the_names_a_reader_expects() {
    let files = made(&course(busy()));
    let doc = roxmltree::Document::parse(&files["quiz2/assessment.xml"]).expect("well formed");
    let items: Vec<_> = named(doc.root(), "item").collect();
    assert_eq!(items.len(), 2, "a bank drawn from twice is asked once");
    for (item, right) in items.iter().zip(["true", "false"]) {
        let names: Vec<_> = named(*item, "response_label")
            .filter_map(|n| n.attribute("ident"))
            .collect();
        assert_eq!(names, ["true", "false"]);
        let first = named(*item, "varequal").next().and_then(|n| n.text());
        assert_eq!(first, Some(right));
    }
}

#[test]
fn the_question_itself_does_not_give_its_answer_away() {
    let files = made(&course(busy()));
    let doc = roxmltree::Document::parse(&files["quiz1/assessment.xml"]).expect("well formed");
    let drag = named(doc.root(), "item")
        .find(|i| i.attribute("title") == Some("drag"))
        .expect("drag");
    let prompt: String = named(drag, "mattext")
        .next()
        .into_iter()
        .flat_map(|n| n.descendants())
        .filter(roxmltree::Node::is_text)
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(prompt.matches("Bread").count(), 1, "{prompt}");
    assert!(!prompt.contains("Dry"), "{prompt}");
}

#[test]
fn the_notes_name_what_is_lost_and_where() {
    let mut json = busy();
    json["background_audio"] = json!({ "src": "song.mp3" });
    let notes = cartridge_notes(&course(json));
    let at = |loss| {
        notes
            .iter()
            .find(|n| n.loss == loss)
            .map(|n| n.slides.clone())
    };
    assert_eq!(at(CartridgeLoss::Question), Some(vec!["essay".to_owned()]));
    assert_eq!(
        at(CartridgeLoss::SplitQuestion),
        Some(
            ["pairs", "drag", "steps", "blanks"]
                .map(str::to_owned)
                .to_vec()
        )
    );
    assert_eq!(
        at(CartridgeLoss::RandomDraw),
        Some(vec!["Draw".to_owned(), "Draw again".to_owned()])
    );
    assert_eq!(at(CartridgeLoss::Music), Some(Vec::new()));
    assert_eq!(at(CartridgeLoss::Variable).map(|s| s.len()), Some(1));
    assert_eq!(at(CartridgeLoss::Input), None);
    assert_eq!(
        at(CartridgeLoss::ButtonLabel).map(|s| s.len()),
        Some(1),
        "a button that opens nothing"
    );
    assert_eq!(at(CartridgeLoss::Master), None);

    let plain = json!({ "schema_version": 1, "id": "p", "title": "P",
        "slide_size": { "w": 1280, "h": 720 }, "variables": [],
        "scenes": [{ "id": "s", "title": "S", "slides": [slide("a", "A", json!([text("t", "Hi")]))] }] });
    assert!(cartridge_notes(&course(plain)).is_empty());
}

/// A question with a hint, a solution, a try again layer, a limit and shuffled answers, under
/// a master with a logo.
fn hinted() -> Json {
    let mut one = asked(
        "hinted",
        json!({ "kind": "multiple_choice", "attempts": 2, "shuffle": true,
            "correct_layer": "well", "try_again_layer": "again",
            "choices": [choice("a", "Yes", true), choice("b", "No", false)] }),
    );
    one["master"] = json!("m");
    one["layers"] = json!([
        { "id": "well", "name": "Well", "objects": [text("w", "Well done")] },
        { "id": "again", "name": "Again", "objects": [text("g", "Once more")] },
        { "id": "hint", "name": "Hint", "objects": [text("h", "It is the first one")] }
    ]);
    json!({ "schema_version": 1, "id": "p", "title": "P",
        "slide_size": { "w": 1280, "h": 720 }, "variables": [],
        "masters": [slide("m", "Master", json!([text("brand", "Brand name")]))],
        "scenes": [{ "id": "s", "title": "S", "slides": [one] }] })
}

#[test]
fn a_hint_never_stands_in_the_question() {
    let files = made(&course(hinted()));
    let quiz = &files["quiz1/assessment.xml"];
    assert!(quiz.contains("Well done"));
    assert!(!quiz.contains("It is the first one"));
}

#[test]
fn everything_a_question_loses_is_named() {
    let losses = |json: Json| -> Vec<CartridgeLoss> {
        cartridge_notes(&course(json))
            .into_iter()
            .map(|n| n.loss)
            .collect()
    };
    assert_eq!(
        losses(hinted()),
        [
            CartridgeLoss::Master,
            CartridgeLoss::Shuffle,
            CartridgeLoss::Attempts,
            CartridgeLoss::TryAgain,
            CartridgeLoss::QuestionLayer,
        ]
    );
    let mut json = hinted();
    let slide = &mut json["scenes"][0]["slides"][0];
    slide["hide_master_graphics"] = json!(true);
    slide["layers"] =
        json!([{ "id": "well", "name": "Well", "objects": [text("w", "Well done")] }]);
    merge(
        &mut slide["question"],
        json!({ "attempts": 0, "shuffle": false, "try_again_layer": null }),
    );
    assert!(losses(json).is_empty());
}

#[test]
fn a_course_with_nothing_to_show_is_refused() {
    let empty = json!({ "schema_version": 1, "id": "p", "title": "P",
        "slide_size": { "w": 1280, "h": 720 }, "variables": [],
        "scenes": [{ "id": "s", "title": "S", "slides": [slide("a", "A", json!([]))] }] });
    assert!(matches!(
        try_build(&course(empty)),
        Err(PublishError::Cartridge(_))
    ));
}

#[test]
fn questions_that_multiply_without_end_are_refused() {
    let long = "x".repeat(4_000);
    let pairs: Vec<Json> = (0..100)
        .map(|i| json!({ "id": format!("p{i}"), "left": "?", "right": format!("{i} {long}") }))
        .collect();
    let mut json = busy();
    json["scenes"][0]["slides"] =
        json!([asked("many", json!({ "kind": "matching", "pairs": pairs }))]);
    assert!(matches!(
        try_build(&course(json)),
        Err(PublishError::Cartridge(_))
    ));
}

#[test]
fn weights_keep_the_proportions() {
    assert_eq!(weights(&[10.0, 20.0]), [10, 20]);
    assert_eq!(weights(&[2.5, 10.0]), [5, 20]);
    assert_eq!(weights(&[100.0, 300.0]), [33, 99]);
    assert_eq!(weights(&[0.0, 0.001, 500.0]), [0, 1, 99]);
    assert_eq!(weights(&[0.0, 0.0]), [0, 0]);
    assert!(weights(&[]).is_empty());
}

#[test]
fn control_characters_never_reach_the_xml() {
    assert_eq!(escape("a\u{0}\u{b}b<\u{ffff}'"), "ab&lt;&#39;");
}

#[test]
fn a_button_that_opens_a_file_is_a_link_to_it() {
    let mut raw = busy();
    raw["resources"] = json!([
        { "id": "guide", "title": "Guide", "target": { "kind": "file", "src": "a b.png" } }
    ]);
    raw["scenes"][0]["slides"][0]["triggers"][1]["action"] =
        json!({ "action": "open_file", "resource": "guide" });
    let files = made(&course(raw));
    let page = &files["pages/001.html"];
    assert!(
        page.contains(
            "media/a%20b.png\" target=\"_blank\" rel=\"noopener noreferrer\">Nothing</a>"
        ),
        "{page}"
    );
}
