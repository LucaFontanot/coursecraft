//! What is around the slide: the player's colour, the author's picture, or the slide's
//! own background carried on to the window's edges.

use coursecraft_course::{FillStyle, PictureFillMode, PlayerSize};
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
    let (color, picture) = around(player);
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

/// The colour and the picture around the slide on screen. Under an open lightbox that is
/// the slide it was opened from: the one in the box has nothing to do with the window.
fn around<'a>(player: &'a Player<'_>) -> (Color32, Option<&'a str>) {
    let course = player.course();
    let ground = ChromePalette::for_player(player).ground;
    let slide = player
        .lightbox_base_slide()
        .or_else(|| player.current_slide())
        .filter(|_| course.player.size == PlayerSize::Fill);
    let Some(slide) = slide else {
        // In high contrast nothing competes with the slide and the player's texts.
        let backdrop = course.player.backdrop.as_deref();
        return (
            ground,
            backdrop.filter(|_| !player.learner_look().high_contrast),
        );
    };
    let color = parse_color(course.slide_background(slide)).unwrap_or(ground);
    // One tile over the whole window would be another picture than the slide's.
    let picture = course
        .slide_background_fill(slide)
        .filter(|fill| {
            !matches!(
                fill,
                FillStyle::Picture {
                    mode: PictureFillMode::Tile,
                    ..
                }
            )
        })
        .and_then(FillStyle::picture_src);
    (Color32::from_rgb(color.r(), color.g(), color.b()), picture)
}

#[cfg(test)]
mod tests {
    use coursecraft_course::Course;
    use coursecraft_logic::Input;
    use serde_json::json;

    use super::*;

    fn course() -> Course {
        let picture = |mode: &str| json!({ "type": "picture", "src": "media/p.png", "mode": mode });
        let raw = json!({
            "schema_version": 1,
            "id": "c",
            "title": "Around",
            "player": { "size": "fill", "backdrop": "media/around.png", "buttons": [
                { "id": "b", "label": "Help", "steps": [
                    { "action": { "action": "lightbox_slide", "slide": "s2" } }
                ] }
            ] },
            "scenes": [{ "id": "sc", "title": "Scene", "slides": [
                { "id": "s1", "title": "One", "duration_ms": 5000,
                  "background": "#102030", "background_fill": picture("fill") },
                { "id": "s2", "title": "Two", "duration_ms": 5000,
                  "background": "#405060", "background_fill": picture("tile") }
            ] }]
        });
        Course::from_json(&raw.to_string()).expect("course")
    }

    #[test]
    fn the_window_keeps_the_ground_of_the_slide_under_a_lightbox() {
        let course = course();
        let mut player = Player::new(&course).expect("player");
        player.handle(&Input::Start);
        let before = (Color32::from_rgb(0x10, 0x20, 0x30), Some("media/p.png"));
        assert_eq!(around(&player), before);
        player.handle(&Input::CustomButton {
            button: "b".to_owned(),
        });
        assert!(player.lightbox_open());
        assert_eq!(around(&player), before);
    }

    #[test]
    fn a_tiled_picture_leaves_the_colour_only() {
        let course = course();
        let mut player = Player::new(&course).expect("player");
        player.handle(&Input::Start);
        player.handle(&Input::Next);
        let color = Color32::from_rgb(0x40, 0x50, 0x60);
        assert_eq!(around(&player), (color, None));
    }
}
