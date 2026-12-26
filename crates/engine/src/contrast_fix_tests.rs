//! `course.fix_contrast`: readable text colours in one undo step.

use coursecraft_course::ObjectKind;
use serde_json::{Value as Json, json};

use crate::Session;

fn session() -> Session {
    let mut s = Session::blank("Readable");
    for (id, y) in [("one", 20.0), ("two", 90.0)] {
        run(
            &mut s,
            "object.add",
            json!({
                "slide": "slide1",
                "id": id,
                "kind": {
                    "type": "text",
                    "text": "Pale words",
                    "style": { "color": "#DDDDDD" },
                    "fill": "#FFFFFF",
                },
                "frame": { "x": 40.0, "y": y, "w": 300.0, "h": 40.0 },
            }),
        );
    }
    s
}

fn run(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn color(s: &Session, id: &str) -> String {
    let slide = s.course.slide("slide1").expect("slide1");
    match &slide.object(id).expect("object").0.kind {
        ObjectKind::Text { style, .. } => style.color.0.clone(),
        _ => panic!("not text"),
    }
}

#[test]
fn every_pair_gets_its_nearest_shade_in_one_undo_step() {
    let mut s = session();
    let steps = s.undo_len();
    let out = run(&mut s, "course.fix_contrast", json!({}));
    assert_eq!(out["changed"], 2);
    assert_eq!(out["left"], json!([]));
    assert_eq!(s.undo_len(), steps + 1);
    assert_ne!(color(&s, "one"), "#DDDDDD");
    s.undo().expect("undo");
    assert_eq!(color(&s, "one"), "#DDDDDD");
    assert_eq!(color(&s, "two"), "#DDDDDD");
}

#[test]
fn a_chosen_colour_is_written_as_given() {
    let mut s = session();
    let fix = json!({ "text": "#DDDDDD", "background": "#FFFFFF", "color": "#005500" });
    run(&mut s, "course.fix_contrast", json!({ "fixes": [fix] }));
    assert_eq!(color(&s, "one"), "#005500");
}

#[test]
fn a_bad_colour_is_refused_and_nothing_to_do_makes_no_step() {
    let mut s = session();
    let fix = json!({ "text": "#DDDDDD", "background": "#FFFFFF", "color": "green" });
    assert!(
        s.execute("course.fix_contrast", &json!({ "fixes": [fix] }))
            .is_err()
    );
    let steps = s.undo_len();
    let out = run(&mut s, "course.fix_contrast", json!({ "fixes": [] }));
    assert_eq!(out["changed"], 0);
    assert_eq!(s.undo_len(), steps);
}
