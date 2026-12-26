//! What is around the slide: the player's colour, the author's picture, or the slide's
//! own background carried on to the window's edges.

use coursecraft_course::PlayerSize;
use coursecraft_logic::Player;
use egui::{Color32, CornerRadius, Rect, Ui};

use super::{ChromePalette, cover_uv, picture_texture};
use crate::color::parse_color;
use crate::media::{MediaCache, MediaSource};

/// Paint all of `full`; the slide and the player's parts are drawn over it.
pub(super) fn paint(
    ui: &Ui,
    player: &Player<'_>,
    media: Option<&mut (&mut MediaCache, &dyn MediaSource)>,
    full: Rect,
) {
    let course = player.course();
    let ground = ChromePalette::for_player(player).ground;
    let slide = player
        .current_slide()
        .filter(|_| course.player.size == PlayerSize::Fill);
    let (color, picture) = match slide {
        Some(slide) => {
            let color = parse_color(course.slide_background(slide)).unwrap_or(ground);
            let fill = course.slide_background_fill(slide);
            (
                Color32::from_rgb(color.r(), color.g(), color.b()),
                fill.and_then(|fill| fill.picture_src()),
            )
        }
        // In high contrast nothing competes with the slide and the player's texts.
        None => (
            ground,
            course
                .player
                .backdrop
                .as_deref()
                .filter(|_| !player.learner_look().high_contrast),
        ),
    };
    ui.painter().rect_filled(full, CornerRadius::ZERO, color);
    if let Some((texture, size)) = picture_texture(ui, picture, media, full) {
        ui.painter().image(
            texture.id(),
            full,
            cover_uv(size, full.size()),
            Color32::WHITE,
        );
    }
}
