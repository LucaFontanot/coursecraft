//! `text.style_range {weight}` and `course.add_font {weight}`.

use coursecraft_course::ObjectKind;
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn runs_of(s: &Session) -> Vec<(String, Option<bool>, Option<u16>)> {
    let slide = s.course.slide("slide1").expect("slide");
    let (obj, _) = slide.object("t").expect("object");
    let ObjectKind::Text { runs, .. } = &obj.kind else {
        panic!("not text");
    };
    runs.iter()
        .map(|r| (r.text.clone(), r.bold, r.weight))
        .collect()
}

fn with_text() -> Session {
    let mut s = Session::blank("Weights");
    ok(
        &mut s,
        "object.add",
        json!({ "slide": "slide1", "id": "t", "kind": { "type": "text", "text": "Hello" },
                "frame": { "x": 0.0, "y": 0.0, "w": 200.0, "h": 40.0 } }),
    );
    s
}

#[test]
fn a_weight_sets_bold_from_600_and_null_clears_it() {
    let mut s = with_text();
    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "t", "start": 0, "end": 2, "weight": 820 }),
    );
    assert_eq!(
        runs_of(&s),
        [
            ("He".to_owned(), Some(true), Some(800)),
            ("llo".to_owned(), None, None)
        ]
    );
    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "t", "start": 0, "end": 2, "weight": 300 }),
    );
    assert_eq!(runs_of(&s)[0], ("He".to_owned(), None, Some(300)));
    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "t", "start": 0, "end": 2, "weight": null }),
    );
    assert!(runs_of(&s).is_empty(), "plain again");
    let bad = s.execute(
        "text.style_range",
        &json!({ "slide": "slide1", "object": "t", "start": 0, "end": 2, "weight": "heavy" }),
    );
    assert!(bad.is_err());
}

#[test]
fn faces_of_one_style_can_differ_by_weight() {
    let mut s = Session::blank("Fonts");
    let add = |s: &mut Session, src: &str, weight: Option<u16>| {
        let mut p = json!({ "src": src, "family": "Brand", "style": "regular" });
        if let Some(w) = weight {
            p["weight"] = json!(w);
        }
        s.execute("course.add_font", &p)
    };
    assert!(add(&mut s, "fonts/brand-light.ttf", Some(300)).is_ok());
    let second = add(&mut s, "fonts/brand-regular.ttf", Some(400));
    assert!(second.is_ok(), "{second:?}");
    assert!(
        add(&mut s, "fonts/brand-again.ttf", None).is_err(),
        "a second 400 face"
    );
    let weights: Vec<Option<u16>> = s.course.fonts.iter().map(|f| f.weight).collect();
    assert_eq!(
        weights,
        [Some(300), None],
        "the style's own weight is not stored"
    );
}
