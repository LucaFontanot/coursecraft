//! Milestone 66: Button text formatting engine commands & format painter tests.

use coursecraft_course::{Align, Color, ObjectKind, TextDirection, TextInsets, TextStyle, VAlign};
use serde_json::{Value as Json, json};

use crate::Session;

fn ok(s: &mut Session, id: &str, p: Json) -> Json {
    s.execute(id, &p)
        .unwrap_or_else(|e| panic!("{id} failed: {e}"))
}

fn add_button(s: &mut Session, id: &str, label: &str, fill: &str) {
    ok(
        s,
        "object.add",
        json!({
            "slide": "slide1",
            "id": id,
            "kind": { "type": "button", "label": label, "fill": fill },
            "frame": { "x": 40.0, "y": 40.0, "w": 200.0, "h": 50.0 }
        }),
    );
}

fn button_parts<'a>(s: &'a Session, id: &str) -> (&'a str, &'a Color, &'a Option<TextStyle>) {
    let slide = s.course.slide("slide1").expect("slide1");
    let (obj, _) = slide.object(id).expect("button");
    let ObjectKind::Button {
        label, fill, style, ..
    } = &obj.kind
    else {
        panic!("object {id} is not a button");
    };
    (label, fill, style)
}

#[test]
fn m66_button_text_commands_one_step_undo_redo() {
    let mut s = Session::blank("M66 Undo");
    add_button(&mut s, "btn1", "Click me", "#1F4E79");
    add_button(&mut s, "btn2", "Target", "#D0D7DE");

    let steps: Vec<(&str, Json)> = vec![
        (
            "text.set",
            json!({ "slide": "slide1", "object": "btn1", "text": "Continue" }),
        ),
        (
            "text.change_case",
            json!({ "slide": "slide1", "object": "btn1", "start": 0, "end": 0, "case": "upper" }),
        ),
        (
            "text.style_range",
            json!({ "slide": "slide1", "object": "btn1", "start": 0, "end": 0, "bold": true, "size": 24.0 }),
        ),
        (
            "text.set_paragraph",
            json!({ "slide": "slide1", "object": "btn1", "align": "left", "valign": "top" }),
        ),
        (
            "object.apply_style",
            json!({ "slide": "slide1", "source_slide": "slide1", "source": "btn1", "objects": ["btn2"] }),
        ),
        (
            "text.clear_formatting",
            json!({ "slide": "slide1", "object": "btn1", "start": 0, "end": 0 }),
        ),
    ];

    for (cmd, params) in steps {
        let before = s.course.clone();
        ok(&mut s, cmd, params);
        let after = s.course.clone();
        assert_ne!(before, after, "{cmd} should mutate course");
        s.undo().expect("undo");
        assert_eq!(s.course, before, "{cmd} undo should restore course");
        s.redo().expect("redo");
        assert_eq!(s.course, after, "{cmd} redo should reapply course");
    }
}

#[test]
fn m66_button_materialises_inter_and_backdrop_color_on_first_format() {
    let mut s = Session::blank("M66 Materialise");
    s.course.theme.font = "Lato".to_owned();
    s.course.theme.background = Color("#FFFFFF".to_owned());
    add_button(&mut s, "btn_sr", "Go", "#00000000");
    add_button(&mut s, "btn_sp", "Go", "#00000000");

    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "btn_sr", "start": 0, "end": 0, "italic": true }),
    );
    let (_, _, st_sr) = button_parts(&s, "btn_sr");
    let st_sr = st_sr.as_ref().expect("style materialised");
    assert_eq!(st_sr.font, "Inter");
    assert_eq!(st_sr.size, 20.0);
    assert_eq!(st_sr.color.0, "#1F1F1F");
    assert!(st_sr.italic);

    ok(
        &mut s,
        "text.set_paragraph",
        json!({ "slide": "slide1", "object": "btn_sp", "wrap": false }),
    );
    let (_, _, st_sp) = button_parts(&s, "btn_sp");
    let st_sp = st_sp.as_ref().expect("style materialised");
    assert_eq!(st_sp.font, "Inter");
    assert_eq!(st_sp.size, 20.0);
    assert_eq!(st_sp.color.0, "#1F1F1F");
    assert!(!st_sp.wrap);
}

#[test]
fn m66_button_text_set_and_change_case_keep_style_none() {
    let mut s = Session::blank("M66 Label Only");
    add_button(&mut s, "btn", "Hello world", "#1F4E79");

    ok(
        &mut s,
        "text.set",
        json!({ "slide": "slide1", "object": "btn", "text": "hello world" }),
    );
    let (label, _, style) = button_parts(&s, "btn");
    assert_eq!(label, "hello world");
    assert!(style.is_none());

    ok(
        &mut s,
        "text.change_case",
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 5, "case": "upper" }),
    );
    let (label, _, style) = button_parts(&s, "btn");
    assert_eq!(label, "HELLO world");
    assert!(style.is_none());

    ok(
        &mut s,
        "text.change_case",
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "case": "lower" }),
    );
    let (label, _, style) = button_parts(&s, "btn");
    assert_eq!(label, "hello world");
    assert!(style.is_none());

    assert!(
        s.execute(
            "text.set",
            &json!({
                "slide": "slide1",
                "object": "btn",
                "text": "abc",
                "runs": [{ "text": "abc", "bold": true }]
            })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "text.set",
            &json!({
                "slide": "slide1",
                "object": "btn",
                "text": "abc",
                "paragraphs": [{ "list": "bullet" }]
            })
        )
        .is_err()
    );
}

#[test]
fn m66_button_style_range_whole_label_rules_and_refusals() {
    let mut s = Session::blank("M66 Style Range");
    add_button(&mut s, "btn", "Click", "#1F4E79");
    add_button(&mut s, "empty", "", "#1F4E79");

    // Partial range is refused.
    assert!(
        s.execute(
            "text.style_range",
            &json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 3, "bold": true })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "text.style_range",
            &json!({ "slide": "slide1", "object": "btn", "start": 1, "end": 5, "bold": true })
        )
        .is_err()
    );

    // Whole label via (0, len) works and applies weight/bold and letter_spacing clamping.
    ok(
        &mut s,
        "text.style_range",
        json!({
            "slide": "slide1",
            "object": "btn",
            "start": 0,
            "end": 5,
            "weight": 700,
            "letter_spacing": 999.0,
            "underline": true,
            "strikethrough": true,
            "color": "#FFE066",
            "font": "Lato",
            "size": 24.0
        }),
    );
    let (_, _, st) = button_parts(&s, "btn");
    let st = st.as_ref().expect("styled");
    assert_eq!(st.weight, Some(700));
    assert!(st.bold);
    assert!(st.underline);
    assert!(st.strikethrough);
    assert_eq!(st.color.0, "#FFE066");
    assert_eq!(st.font, "Lato");
    assert_eq!(st.size, 24.0);
    assert_eq!(
        st.letter_spacing,
        coursecraft_course::clamp_letter_spacing(999.0)
    );

    // weight: 300 sets bold: false; weight: null clears weight.
    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "weight": 300 }),
    );
    let (_, _, st) = button_parts(&s, "btn");
    let st = st.as_ref().expect("styled");
    assert_eq!(st.weight, Some(300));
    assert!(!st.bold);

    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "weight": null }),
    );
    let (_, _, st) = button_parts(&s, "btn");
    assert_eq!(st.as_ref().expect("styled").weight, None);

    // Empty label accepts (0, 0).
    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "empty", "start": 0, "end": 0, "italic": true }),
    );
    assert!(button_parts(&s, "empty").2.as_ref().expect("styled").italic);

    // Refuses size > 400, highlight (even null), shadow, baseline.
    for bad_params in [
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "size": 401.0 }),
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "highlight": "#FFFF00" }),
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "highlight": null }),
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "shadow": true }),
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 0, "baseline": "superscript" }),
    ] {
        assert!(
            s.execute("text.style_range", &bad_params).is_err(),
            "expected error for {bad_params}"
        );
    }
}

#[test]
fn m66_button_set_paragraph_and_clear_formatting() {
    let mut s = Session::blank("M66 Paragraph");
    add_button(&mut s, "btn", "Label", "#1F4E79");
    add_button(&mut s, "empty", "", "#1F4E79");

    // Rejects negative or non-finite insets without materialising style.
    for bad_insets in [
        json!({ "left": -1.0, "top": 0.0, "right": 0.0, "bottom": 0.0 }),
        json!({ "left": 0.0, "top": 1.0e40, "right": 0.0, "bottom": 0.0 }),
    ] {
        assert!(
            s.execute(
                "text.set_paragraph",
                &json!({
                    "slide": "slide1",
                    "object": "btn",
                    "insets": bad_insets
                })
            )
            .is_err(),
            "expected error for insets {bad_insets}"
        );
        assert!(button_parts(&s, "btn").2.is_none());
    }

    ok(
        &mut s,
        "text.set_paragraph",
        json!({
            "slide": "slide1",
            "object": "btn",
            "align": "right",
            "valign": "bottom",
            "wrap": false,
            "direction": "vertical",
            "insets": { "left": 8.0, "top": 4.0, "right": 8.0, "bottom": 4.0 }
        }),
    );
    let (_, _, st) = button_parts(&s, "btn");
    let st = st.as_ref().expect("styled");
    assert_eq!(st.align, Align::Right);
    assert_eq!(st.valign, VAlign::Bottom);
    assert!(!st.wrap);
    assert_eq!(st.direction, TextDirection::Vertical);
    assert_eq!(
        st.insets,
        Some(TextInsets {
            left: 8.0,
            top: 4.0,
            right: 8.0,
            bottom: 4.0,
        })
    );

    // Partial clear_formatting is refused.
    assert!(
        s.execute(
            "text.clear_formatting",
            &json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 2 })
        )
        .is_err()
    );

    // Whole-label clear_formatting resets style to None.
    ok(
        &mut s,
        "text.clear_formatting",
        json!({ "slide": "slide1", "object": "btn", "start": 0, "end": 5 }),
    );
    assert!(button_parts(&s, "btn").2.is_none());

    // Works on empty label too without materialising.
    ok(
        &mut s,
        "text.clear_formatting",
        json!({ "slide": "slide1", "object": "empty", "start": 0, "end": 0 }),
    );
    assert!(button_parts(&s, "empty").2.is_none());
}

#[test]
fn m66_button_refuses_unsupported_text_commands() {
    let mut s = Session::blank("M66 Refusals");
    add_button(&mut s, "btn", "Submit", "#1F4E79");

    assert!(
        s.execute(
            "text.set_paragraphs",
            &json!({ "slide": "slide1", "object": "btn", "list": "bullet" })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "text.set_link",
            &json!({ "slide": "slide1", "object": "btn", "link": { "type": "url", "url": "https://example.com" } })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "object.set_autofit",
            &json!({ "slide": "slide1", "object": "btn", "autofit": "shrink" })
        )
        .is_err()
    );
    assert!(
        s.execute(
            "text_style.apply",
            &json!({ "id": "heading1", "slide": "slide1", "objects": ["btn"] })
        )
        .is_err()
    );
}

#[test]
fn m66_format_painter_copies_and_clears_button_text_style() {
    let mut s = Session::blank("M66 Format Painter");
    add_button(&mut s, "btn_styled", "A", "#1F4E79");
    add_button(&mut s, "btn_plain", "B", "#D0D7DE");
    ok(
        &mut s,
        "object.add",
        json!({
            "slide": "slide1",
            "id": "txt",
            "kind": {
                "type": "text",
                "text": "Hello",
                "style": {
                    "font": "Georgia",
                    "size": 28.0,
                    "color": "#112233",
                    "bold": true
                }
            },
            "frame": { "x": 40.0, "y": 120.0, "w": 200.0, "h": 40.0 }
        }),
    );

    ok(
        &mut s,
        "text.style_range",
        json!({ "slide": "slide1", "object": "btn_styled", "start": 0, "end": 0, "bold": true, "font": "Lato" }),
    );
    let expected_style = button_parts(&s, "btn_styled").2.clone();

    // Styled button -> unstyled button copies style.
    ok(
        &mut s,
        "object.apply_style",
        json!({ "slide": "slide1", "source_slide": "slide1", "source": "btn_styled", "objects": ["btn_plain"] }),
    );
    assert_eq!(*button_parts(&s, "btn_plain").2, expected_style);

    // Undo restores unstyled button.
    s.undo().expect("undo");
    assert!(button_parts(&s, "btn_plain").2.is_none());

    // Unstyled button -> styled button clears style to None.
    ok(
        &mut s,
        "object.apply_style",
        json!({ "slide": "slide1", "source_slide": "slide1", "source": "btn_plain", "objects": ["btn_styled"] }),
    );
    assert!(button_parts(&s, "btn_styled").2.is_none());

    // Styled Text (with highlight + shadow) -> Button copies TextStyle and ignores highlight/shadow.
    ok(
        &mut s,
        "text.style_range",
        json!({
            "slide": "slide1",
            "object": "txt",
            "start": 0,
            "end": 0,
            "highlight": "#FFFF00",
            "shadow": true
        }),
    );
    ok(
        &mut s,
        "object.apply_style",
        json!({ "slide": "slide1", "source_slide": "slide1", "source": "txt", "objects": ["btn_styled"] }),
    );
    let copied = button_parts(&s, "btn_styled")
        .2
        .as_ref()
        .expect("style copied from text");
    assert_eq!(copied.font, "Georgia");
    assert_eq!(copied.size, 28.0);
    assert_eq!(copied.color.0, "#112233");
    assert!(copied.bold);
    s.undo().expect("undo text -> button");
    assert!(button_parts(&s, "btn_styled").2.is_none());
}

#[test]
fn m66_question_submit_button_keeps_style_none() {
    let mut s = Session::blank("M66 Question");
    ok(
        &mut s,
        "question.insert",
        json!({ "slide": "slide1", "kind": "multiple_choice" }),
    );
    ok(
        &mut s,
        "question.add_submit_button",
        json!({ "slide": "slide1" }),
    );
    let slide = s.course.slide("slide1").expect("slide1");
    let buttons: Vec<_> = slide
        .objects
        .iter()
        .filter_map(|o| match &o.kind {
            ObjectKind::Button { style, .. } => Some(style),
            _ => None,
        })
        .collect();
    assert!(!buttons.is_empty(), "expected a submit button");
    for style in buttons {
        assert!(style.is_none(), "submit button should have style: None");
    }
}
