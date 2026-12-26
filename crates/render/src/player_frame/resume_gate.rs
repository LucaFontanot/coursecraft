//! A question over the whole player with two buttons: the start gate of a course that asks a
//! returning learner whether to resume (`player.resume: ask`), and the confirmation of a
//! restart.

use egui::{Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Sense, TextureHandle, Ui};
use egui::{ScrollArea, UiBuilder, Vec2, vec2};

use super::{ChromePalette, contrasting_fg, cover_uv, popover_shadow, valid_rect};
use crate::design::{RADIUS_XL, SIZE_BODY, SIZE_TITLE, ThemeMode};

const PAD: f32 = 24.0;
/// The padding in a window lower than `LOW_WINDOW`.
const PAD_LOW: f32 = 12.0;
const LOW_WINDOW: f32 = 360.0;
/// Room kept between the card and the window's edges.
const MARGIN: f32 = 8.0;
const GAP: f32 = 12.0;
const CARD_MAX_W: f32 = 460.0;
const BUTTON_H: f32 = 40.0;
/// A button never gets lower than this, however little room there is.
const BUTTON_MIN_H: f32 = 24.0;
const BUTTON_MIN_W: f32 = 120.0;

/// The player labels of a question and its buttons; the first button stands out.
pub(super) struct QuestionWords {
    pub question: &'static str,
    pub first: &'static str,
    pub second: &'static str,
    /// Where the widgets' ids start.
    pub id: &'static str,
}

pub(super) const RESUME: QuestionWords = QuestionWords {
    question: "resumePrompt",
    first: "resumeCourse",
    second: "startOver",
    id: "coursecraft_resume_gate",
};

/// The safe answer comes first and stands out.
pub(super) const RESTART: QuestionWords = QuestionWords {
    question: "restartPrompt",
    first: "restartKeepGoing",
    second: "startOver",
    id: "coursecraft_restart_question",
};

/// Where the two buttons are, and which one was clicked this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct QuestionCard {
    pub first: Rect,
    pub second: Rect,
    pub first_clicked: bool,
    pub second_clicked: bool,
}

/// Dim the window (or fill it with the course image) and draw the question card.
/// The card has the whole window `full`, not only the slide's `rect`: a small
/// slide on a phone has no room for it. A long question scrolls inside the card, so
/// both buttons always show. `None` when there is no room to draw in.
pub(super) fn draw_question(
    ui: &mut Ui,
    rect: Rect,
    full: Rect,
    cover: Option<&(TextureHandle, Vec2)>,
    accent: Color32,
    course: &coursecraft_course::Course,
    words: &QuestionWords,
) -> Option<QuestionCard> {
    let rect = if valid_rect(full) { full } else { rect };
    if !valid_rect(rect) {
        return None;
    }
    let painter = ui.painter().with_clip_rect(rect);
    if let Some((texture, size)) = cover {
        painter.image(
            texture.id(),
            rect,
            cover_uv(*size, rect.size()),
            Color32::WHITE,
        );
    }
    painter.rect_filled(
        rect,
        CornerRadius::ZERO,
        Color32::from_rgba_unmultiplied(0, 0, 0, 150),
    );

    let pal = ChromePalette::for_course(course);
    let rtl = crate::chrome::course_is_rtl(course);
    let pad = if rect.height() < LOW_WINDOW {
        PAD_LOW
    } else {
        PAD
    };
    let card_w = CARD_MAX_W.min((rect.width() - MARGIN * 2.0).max(80.0));
    let inner_w = (card_w - pad * 2.0).max(40.0);
    let layout = |key: &str, size: f32, color: Color32, width: f32| {
        crate::text_layout::layout_with_text_language_rtl(
            &painter,
            course.chrome_string(key).to_owned(),
            FontId::new(size, FontFamily::Name("inter-bold".into())),
            color,
            width,
            rtl,
        )
    };
    let question = layout(words.question, SIZE_TITLE, pal.drawer_text, inner_w);
    let label_w = (inner_w - 28.0).max(20.0);
    let resume = layout(words.first, SIZE_BODY, contrasting_fg(accent), label_w);
    let start_over = layout(words.second, SIZE_BODY, pal.drawer_text, label_w);

    // What the question and the buttons share. Two stacked buttons take most of it
    // at the very most; a label too long for its button is cut.
    let room = (rect.height() - MARGIN * 2.0 - pad * 2.0 - GAP * 1.5).max(0.0);
    let button_max_h = ((room * 0.7 - GAP) * 0.5).max(BUTTON_MIN_H);
    let button_size = |text: Vec2| {
        vec2(
            (text.x + 28.0).max(BUTTON_MIN_W).min(inner_w),
            (text.y + 16.0).max(BUTTON_H).min(button_max_h),
        )
    };
    let resume_size = button_size(resume.size());
    let over_size = button_size(start_over.size());
    let side_by_side = resume_size.x + GAP + over_size.x <= inner_w;
    let buttons_h = if side_by_side {
        resume_size.y.max(over_size.y)
    } else {
        resume_size.y + GAP + over_size.y
    };
    let question_h = question.size().y.ceil().min((room - buttons_h).max(0.0));
    let card = Rect::from_center_size(
        rect.center(),
        vec2(card_w, pad * 2.0 + question_h + GAP * 1.5 + buttons_h),
    );
    let radius = CornerRadius::same(RADIUS_XL as u8);
    painter.add(popover_shadow(ThemeMode::Dark).as_shape(card, radius));
    painter.rect_filled(card, radius, pal.ended_card);
    let question_rect = Rect::from_min_size(
        Pos2::new(card.center().x - inner_w * 0.5, card.top() + pad),
        vec2(inner_w, question_h),
    );
    if valid_rect(question_rect) {
        let mut child = ui.new_child(
            UiBuilder::new()
                .max_rect(question_rect)
                .id_salt((words.id, "question")),
        );
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height(question_h)
            .show(&mut child, |ui| {
                let (area, _) =
                    ui.allocate_exact_size(vec2(inner_w, question.size().y), Sense::hover());
                ui.painter().galley(
                    Pos2::new(area.center().x - question.size().x * 0.5, area.top()),
                    question.clone(),
                    pal.drawer_text,
                );
            });
    }

    let top = card.top() + pad + question_h + GAP * 1.5;
    let (resume_rect, over_rect) = if side_by_side {
        let left = card.center().x - (resume_size.x + GAP + over_size.x) * 0.5;
        // The first button is at the reading start.
        let (resume_x, over_x) = if rtl {
            (left + over_size.x + GAP, left)
        } else {
            (left, left + resume_size.x + GAP)
        };
        (
            Rect::from_min_size(Pos2::new(resume_x, top), resume_size),
            Rect::from_min_size(Pos2::new(over_x, top), over_size),
        )
    } else {
        let centred = |y: f32, size: Vec2| {
            Rect::from_min_size(Pos2::new(card.center().x - size.x * 0.5, y), size)
        };
        (
            centred(top, resume_size),
            centred(top + resume_size.y + GAP, over_size),
        )
    };

    let button = |id: &str, area: Rect, fill: Option<Color32>| {
        let response = ui
            .interact(area.intersect(rect), Id::unique(id), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let corner = CornerRadius::same(8);
        match fill {
            Some(fill) => {
                painter.rect_filled(area, corner, fill);
            }
            None => {
                painter.rect_stroke(
                    area,
                    corner,
                    egui::Stroke::new(1.0, pal.drawer_text),
                    egui::StrokeKind::Inside,
                );
            }
        }
        if response.hovered() {
            painter.rect_filled(area, corner, Color32::from_white_alpha(0x18));
        }
        response.clicked()
    };
    let resume_clicked = button(words.id, resume_rect, Some(accent));
    let start_over_clicked = button(&format!("{}_start_over", words.id), over_rect, None);
    for (galley, area, color) in [
        (resume, resume_rect, contrasting_fg(accent)),
        (start_over, over_rect, pal.drawer_text),
    ] {
        let mut pos = area.center() - galley.size() * 0.5;
        // A label cut for want of room shows its start.
        pos.y = pos.y.max(area.top() + 4.0);
        painter
            .with_clip_rect(area.intersect(rect))
            .galley(pos, galley, color);
    }
    Some(QuestionCard {
        first: resume_rect.intersect(rect),
        second: over_rect.intersect(rect),
        first_clicked: resume_clicked,
        second_clicked: start_over_clicked,
    })
}
