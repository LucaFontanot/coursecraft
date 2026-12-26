//! Tests for text by list level.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn place(text: &str, paragraphs: &str) -> Object {
    serde_json::from_str(&format!(
        r##"{{"id": "body", "placeholder": "text",
            "frame": {{"x": 0, "y": 0, "w": 400, "h": 200}},
            "kind": {{"type": "text", "text": {text:?}, "paragraphs": {paragraphs},
                "style": {{"font": "Inter", "size": 20, "color": "#000000"}}}}}}"##
    ))
    .expect("placeholder")
}

fn size(size: f32) -> TextLevel {
    TextLevel {
        size: Some(size),
        ..TextLevel::default()
    }
}

#[test]
fn a_level_left_out_is_as_the_first() {
    let looks = level_looks(&place("", "[]"), &[size(30.0), size(24.0)]).expect("looks");
    let sizes: Vec<f32> = looks.iter().map(|look| look.size).collect();
    assert_eq!(sizes, [30.0, 24.0, 30.0, 30.0, 30.0]);
}

#[test]
fn text_moves_to_the_new_look_and_what_the_author_changed_stays() {
    let mut object = place("One\nTwo\nThree", r#"[{}, {"level": 1}, {"level": 1}]"#);
    if let ObjectKind::Text { runs, .. } = &mut object.kind {
        *runs = vec![
            TextRun {
                text: "One\nTwo\n".into(),
                ..TextRun::default()
            },
            TextRun {
                text: "Three".into(),
                size: Some(33.0),
                ..TextRun::default()
            },
        ];
    }
    let bullets = TextLevel {
        size: Some(16.0),
        list: Some(ListKind::Bullet),
        bullet: Some("–".into()),
        ..TextLevel::default()
    };
    let old = level_looks(&object, &[]).expect("old");
    let new = level_looks(&object, &[size(24.0), bullets]).expect("new");
    assert!(move_looks(
        &mut object.kind,
        Some((&old[0], &new[0])),
        |_, level| {
            let level = usize::from(level);
            Some((old.get(level)?, new.get(level)?))
        }
    ));
    let ObjectKind::Text {
        style,
        runs,
        paragraphs,
        ..
    } = &object.kind
    else {
        panic!("not text");
    };
    assert_eq!(style.size, 24.0);
    let sizes: Vec<(&str, Option<f32>)> = runs.iter().map(|r| (r.text.as_str(), r.size)).collect();
    assert_eq!(
        sizes,
        [
            ("One\n", None),
            ("Two\n", Some(16.0)),
            ("Three", Some(33.0))
        ]
    );
    assert_eq!(paragraphs[0].list, ListKind::None);
    assert_eq!(paragraphs[1].bullet.as_deref(), Some("–"));
    assert_eq!(paragraphs[2].list, ListKind::Bullet);
}

#[test]
fn hostile_values_are_named() {
    assert_eq!(size(f32::NAN).problem().map(|p| p.0), Some("size"));
    let level = TextLevel {
        margin_left: Some(-1.0),
        ..TextLevel::default()
    };
    assert_eq!(level.problem().map(|p| p.0), Some("margin_left"));
    assert_eq!(TextLevel::default().problem(), None);
}
