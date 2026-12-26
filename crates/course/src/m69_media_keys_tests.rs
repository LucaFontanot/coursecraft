//! M69 S2: `referenced_media_keys` names every media file a save must keep.

use crate::{Course, referenced_media_keys};
use serde_json::{Value, json};

fn frame() -> Value {
    json!({ "x": 0, "y": 0, "w": 10, "h": 10 })
}

fn object(id: &str, kind: Value) -> Value {
    json!({ "id": id, "name": id, "frame": frame(), "kind": kind })
}

fn image(id: &str, src: &str) -> Value {
    object(id, json!({ "type": "image", "src": src }))
}

fn slide(id: &str, objects: Vec<Value>) -> Value {
    json!({ "id": id, "title": id, "objects": objects })
}

fn web(id: &str, entry: &str) -> Value {
    object(
        id,
        json!({ "type": "web", "source": { "type": "folder", "path": "web/site", "entry": entry } }),
    )
}

fn course_with_everywhere() -> Course {
    let mut with_states = image("img", " pad.png");
    with_states["states"] = json!([
        { "name": "a", "src": "  st.png " },
        { "name": "blank", "src": "   " },
        { "name": "fill", "fill_style": { "type": "picture", "src": "stfill.png" },
          "extras": [{ "id": "x1", "kind": { "type": "image", "src": "extra.png" }, "frame": frame() }] }
    ]);
    let objects = vec![
        with_states,
        object(
            "vid",
            json!({ "type": "video", "src": "v.mp4", "poster": "poster.png", "captions": "v.vtt" }),
        ),
        object(
            "shape",
            json!({ "type": "shape", "shape": "rectangle", "fill": "#112233",
                "fill_style": { "type": "picture", "src": "fill.png" } }),
        ),
        web("w1", "index.html"),
        web("w2", "other.html"),
    ];
    serde_json::from_value(json!({
        "schema_version": 1,
        "id": "c-keys",
        "title": "Keys",
        "slide_size": { "w": 1280, "h": 720 },
        "fonts": [{ "family": "Lato", "style": "regular", "src": "fonts/lato.ttf" }],
        "background_audio": { "src": "bg.mp3" },
        "player": { "logo": "logo.png", "cover": "https://example.com/cover.png",
                    "backdrop": "around.png" },
        "resources": [
            { "id": "r1", "title": "Doc", "target": { "kind": "file", "src": "doc.pdf" } },
            { "id": "r2", "title": "Link", "target": { "kind": "url", "url": "https://example.com" } }
        ],
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [slide("s1", objects)] }],
        "masters": [slide("m1", vec![image("mi", "master.png")])],
        "templates": [slide("t1", vec![image("ti", "template.png")])],
        "banks": [{ "id": "b1", "title": "Bank", "slides": [slide("q1", vec![image("qi", "bank.png")])] }]
    }))
    .expect("valid course")
}

#[test]
fn every_place_that_holds_media_is_kept() {
    let (files, prefixes) = referenced_media_keys(&course_with_everywhere());
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    assert_eq!(
        files,
        [
            " pad.png",
            "around.png",
            "bank.png",
            "bg.mp3",
            "doc.pdf",
            "extra.png",
            "fill.png",
            "fonts/lato.ttf",
            "logo.png",
            "master.png",
            "poster.png",
            "st.png",
            "stfill.png",
            "template.png",
            "v.mp4",
            "v.vtt",
        ]
    );
    assert_eq!(prefixes, ["web/site/"]);
}

#[test]
fn a_src_with_spaces_at_its_ends_keeps_its_exact_key() {
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1,
        "id": "c-pad",
        "title": "Pad",
        "slide_size": { "w": 1280, "h": 720 },
        "scenes": [{ "id": "sc", "title": "Scene",
            "slides": [slide("s1", vec![image("img", " a.png")])] }]
    }))
    .expect("valid course");
    let (files, _) = referenced_media_keys(&course);
    assert!(files.contains(" a.png"));
    assert!(!files.contains("a.png"));
}
