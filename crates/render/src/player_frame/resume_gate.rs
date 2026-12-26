//! The start gate of a course that asks a returning learner whether to resume
//! (`player.resume: ask`): the author's question, a Resume button and a Start
//! over button, in place of the round Play button.

use egui::{Color32, CornerRadius, FontFamily, FontId, Id, Pos2, Rect, Sense, TextureHandle, Ui};
use egui::{Vec2, vec2};

use super::{ChromePalette, contrasting_fg, cover_uv, popover_shadow, valid_rect};
use crate::design::{RADIUS_XL, SIZE_BODY, SIZE_TITLE, ThemeMode};

const PAD: f32 = 24.0;
const GAP: f32 = 12.0;
const CARD_MAX_W: f32 = 460.0;
const BUTTON_H: f32 = 40.0;
const BUTTON_MIN_W: f32 = 120.0;

/// Where the gate's two buttons are, and which one was clicked this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct ResumeGate {
    pub resume: Rect,
    pub start_over: Rect,
    pub resume_clicked: bool,
    pub start_over_clicked: bool,
}

/// Dim `rect` (or fill `full` with the course image) and draw the question card.
/// `None` when there is no room to draw in.
pub(super) fn draw_resume_gate(
    ui: &Ui,
    rect: Rect,
    full: Rect,
    cover: Option<&(TextureHandle, Vec2)>,
    accent: Color32,
    course: &coursecraft_course::Course,
) -> Option<ResumeGate> {
    let rect = if cover.is_some() && valid_rect(full) {
        full
    } else {
        rect
    };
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
    let card_w = CARD_MAX_W.min((rect.width() - 16.0).max(80.0));
    let inner_w = (card_w - PAD * 2.0).max(40.0);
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
    let question = layout("resumePrompt", SIZE_TITLE, pal.drawer_text, inner_w);
    let label_w = (inner_w - 28.0).max(20.0);
    let resume = layout("resumeCourse", SIZE_BODY, contrasting_fg(accent), label_w);
    let start_over = layout("startOver", SIZE_BODY, pal.drawer_text, label_w);

    let button_size = |text: Vec2| {
        vec2(
            (text.x + 28.0).max(BUTTON_MIN_W).min(inner_w),
            (text.y + 16.0).max(BUTTON_H),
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
    let card = Rect::from_center_size(
        rect.center(),
        vec2(
            card_w,
            PAD * 2.0 + question.size().y + GAP * 1.5 + buttons_h,
        ),
    );
    let radius = CornerRadius::same(RADIUS_XL as u8);
    painter.add(popover_shadow(ThemeMode::Dark).as_shape(card, radius));
    painter.rect_filled(card, radius, pal.ended_card);
    painter.galley(
        Pos2::new(card.center().x - question.size().x * 0.5, card.top() + PAD),
        question.clone(),
        pal.drawer_text,
    );

    let top = card.top() + PAD + question.size().y + GAP * 1.5;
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
    let resume_clicked = button("coursecraft_resume_gate", resume_rect, Some(accent));
    let start_over_clicked = button("coursecraft_resume_gate_start_over", over_rect, None);
    for (galley, area, color) in [
        (resume, resume_rect, contrasting_fg(accent)),
        (start_over, over_rect, pal.drawer_text),
    ] {
        let pos = area.center() - galley.size() * 0.5;
        painter.galley(pos, galley, color);
    }
    Some(ResumeGate {
        resume: resume_rect.intersect(rect),
        start_over: over_rect.intersect(rect),
        resume_clicked,
        start_over_clicked,
    })
}
