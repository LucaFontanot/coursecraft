//! A word bank flows by the real width of its words.

use crate::compose::{DrawItem, Visual, adjust_question_prompt_layout, compose_authoring};
use crate::font::{install_fonts, question_label_font};
use coursecraft_course::Course;
use serde_json::{Value, json};

fn laid_out(edit: impl FnOnce(&mut Value)) -> (egui::Context, Course, Vec<DrawItem>) {
    let mut q = json!({
        "kind": "word_bank", "prompt": "Fill the gaps", "choices": [],
        "word_bank_text": "The cat {sat} on the mat. Wait, mum was in a hmm mood {now}!",
        "word_bank_distractors": ["MWWMWWMWWM", "it"]
    });
    edit(&mut q);
    let course: Course = serde_json::from_value(json!({
        "schema_version": 1, "id": "wb", "title": "WB",
        "scenes": [{ "id": "sc", "title": "Scene", "slides": [
            { "id": "s", "title": "S", "objects": [], "question": q }
        ] }]
    }))
    .expect("course");
    let ctx = egui::Context::default();
    install_fonts(&ctx);
    let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
    out.textures_delta.clear();
    let slide = course.slide("s").expect("slide");
    let mut items = compose_authoring(&course, slide, None);
    adjust_question_prompt_layout(
        &ctx,
        &mut items,
        slide,
        Some(&course.theme),
        course.slide_size,
    );
    items.retain(|it| {
        matches!(
            it.visual,
            Visual::WordBankText { .. }
                | Visual::WordBankBlank { .. }
                | Visual::WordBankWord { .. }
        )
    });
    (ctx, course, items)
}

fn rows_in(ctx: &egui::Context, course: &Course, item: &DrawItem, scale: f32) -> usize {
    let (text, inset, style) = match &item.visual {
        Visual::WordBankText {
            text, answer_style, ..
        } => (text, 0.0, answer_style),
        Visual::WordBankWord {
            word, answer_style, ..
        } => (word, 14.0, answer_style),
        _ => return 1,
    };
    let font = question_label_font(ctx, Some(&course.theme), style.as_ref(), false, scale);
    let job = egui::text::LayoutJob::simple(
        text.clone(),
        font,
        egui::Color32::WHITE,
        (item.rect.width() - inset) * scale,
    );
    ctx.fonts_mut(|f| f.layout_job(job)).rows.len()
}

#[test]
fn no_word_breaks_in_two_at_any_size() {
    for size in [12.0, 22.0, 40.0, 64.0] {
        let (ctx, course, items) = laid_out(|q| {
            q["answer_style"] =
                json!({ "font": "Inter", "size": size, "color": "#111111", "bold": true });
        });
        assert_eq!(items.len(), 13 + 2 + 4, "{size}");
        for item in &items {
            for scale in [0.31, 0.5, 1.0, 1.7] {
                assert_eq!(
                    rows_in(&ctx, &course, item, scale),
                    1,
                    "{size} {:?}",
                    item.visual
                );
            }
        }
        for (i, a) in items.iter().enumerate() {
            assert!(
                a.rect.min.x >= 79.9 && a.rect.max.x <= 980.1,
                "{size} {a:?}"
            );
            for b in &items[i + 1..] {
                assert!(
                    !a.rect.shrink(0.1).intersects(b.rect.shrink(0.1)),
                    "{size}: {:?} over {:?}",
                    a.visual,
                    b.visual
                );
            }
        }
    }
}

#[test]
fn a_right_to_left_sentence_starts_at_the_right_edge() {
    let (_, _, items) = laid_out(|q| {
        q["word_bank_text"] = json!("القطة {جلست} على السجادة");
        q["word_bank_distractors"] = json!([]);
    });
    assert!(
        (items[0].rect.max.x - 980.0).abs() < 0.1,
        "{:?}",
        items[0].rect
    );
    assert!(items[0].rect.min.x > items[1].rect.max.x);
    assert!(items[1].rect.min.x > items[2].rect.max.x);
}

#[test]
fn a_placed_block_and_hostile_text_stay_inside_the_width() {
    let long = "w".repeat(400);
    let (_, _, items) = laid_out(|q| {
        q["rows_frame"] = json!({ "x": 300, "y": 250, "w": 260, "h": 200 });
        q["word_bank_text"] = json!(format!("{long}\n\n  a {{b}} c {{ {long} }}"));
    });
    assert!((items[0].rect.min.y - 250.0).abs() < 0.1);
    for item in &items {
        assert!(item.rect.is_finite());
        assert!(
            item.rect.min.x >= 299.9 && item.rect.max.x <= 560.1,
            "{:?}",
            item.rect
        );
    }
}
