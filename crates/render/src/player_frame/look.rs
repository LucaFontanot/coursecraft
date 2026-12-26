//! The author's look for the player: menu colours, font and corners.
//!
//! The font and corners are kept in the egui context while a frame is drawn, so every
//! control asks [`font`] and [`corner`] and none has to be handed the course.

use coursecraft_course::{Course, DEFAULT_PLAYER_RADIUS, LearnerPrefs, MAX_PLAYER_RADIUS, Theme};
use coursecraft_logic::Player;
use egui::{Color32, Context, CornerRadius, FontFamily, FontId, Id};

use super::{ChromePalette, contrasting_fg};
use crate::color::parse_color;
use crate::design::contrast_ratio;

#[derive(Debug, Clone, Default, PartialEq)]
struct Look {
    /// The author's corners for the bar.
    radius: Option<u8>,
    /// The author's font, regular and bold.
    font: Option<(FontFamily, FontFamily)>,
    /// The learner's text size and contrast.
    learner: LearnerPrefs,
}

/// The accent of high contrast: yellow, 15:1 on black.
const HIGH_CONTRAST_ACCENT: Color32 = Color32::from_rgb(0xFF, 0xD8, 0x00);
/// How much a text grows where its place cannot.
const COMPACT_FACTOR: f32 = 1.15;

fn look_id() -> Id {
    Id::unique("coursecraft-player-look")
}

/// Take the font and corners of `course`, and what the learner chose, for the controls drawn
/// from here on.
pub(super) fn begin(ctx: &Context, course: &Course, learner: LearnerPrefs) {
    let family =
        |name: &str, weight| crate::font::slide_font_weighted(ctx, Some(name), weight, false, 14.0);
    let look = Look {
        radius: course.theme.player.radius,
        font: course
            .theme
            .player_font()
            .filter(|name| !name.eq_ignore_ascii_case("Inter"))
            .map(|name| (family(name, 400).family, family(name, 700).family)),
        learner,
    };
    ctx.data_mut(|data| data.insert_temp(look_id(), look));
}

fn current(ctx: &Context) -> Look {
    ctx.data(|data| data.get_temp(look_id()))
        .unwrap_or_default()
}

/// What the learner multiplies the player's texts by.
pub(super) fn scale(ctx: &Context) -> f32 {
    current(ctx).learner.text.factor()
}

/// The font of the player's texts, at the learner's size.
pub(crate) fn font(ctx: &Context, size: f32, bold: bool) -> FontId {
    sized(ctx, size * scale(ctx), bold)
}

/// [`font`] for a text whose place on the bar does not grow.
pub(super) fn compact_font(ctx: &Context, size: f32, bold: bool) -> FontId {
    sized(ctx, size * scale(ctx).min(COMPACT_FACTOR), bold)
}

/// The font of the clock on the bar, at the learner's size.
pub(super) fn mono(ctx: &Context, size: f32) -> FontId {
    FontId::new(size * scale(ctx), FontFamily::Monospace)
}

fn sized(ctx: &Context, size: f32, bold: bool) -> FontId {
    let family = match current(ctx).font {
        Some((_, heavy)) if bold => heavy,
        Some((regular, _)) => regular,
        None => FontFamily::Name(if bold { "inter-bold" } else { "inter" }.into()),
    };
    FontId::new(size, family)
}

/// Corners of `usual` points, in proportion to the author's corners of the bar.
pub(crate) fn corner(ctx: &Context, usual: u8) -> CornerRadius {
    CornerRadius::same(match current(ctx).radius {
        Some(radius) => scaled(usual, radius),
        None => usual,
    })
}

fn scaled(usual: u8, radius: u8) -> u8 {
    let points = f32::from(usual) * f32::from(radius.min(MAX_PLAYER_RADIUS))
        / f32::from(DEFAULT_PLAYER_RADIUS);
    points.round() as u8
}

/// The accent of the player's controls.
pub(crate) fn accent(course: &Course) -> Color32 {
    parse_color(course.theme.player_colors().accent).unwrap_or(Color32::from_rgb(0x2F, 0x6F, 0xEB))
}

/// [`accent`], or the one of high contrast when the learner asked for it.
pub(crate) fn accent_for(player: &Player<'_>) -> Color32 {
    if player.learner_look().high_contrast {
        HIGH_CONTRAST_ACCENT
    } else {
        accent(player.course())
    }
}

/// [`accent_for`] where only the course is at hand.
pub(super) fn accent_in(ctx: &Context, course: &Course) -> Color32 {
    if current(ctx).learner.high_contrast {
        HIGH_CONTRAST_ACCENT
    } else {
        accent(course)
    }
}

/// The colours around the slide, where only the course is at hand.
pub(super) fn palette_in(ctx: &Context, course: &Course) -> ChromePalette {
    if current(ctx).learner.high_contrast {
        ChromePalette::HIGH_CONTRAST
    } else {
        ChromePalette::for_course(course)
    }
}

/// `from`, moved by `share` towards `to`.
fn mix(from: Color32, to: Color32, share: f32) -> Color32 {
    let part = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * share).round() as u8;
    Color32::from_rgb(
        part(from.r(), to.r()),
        part(from.g(), to.g()),
        part(from.b(), to.b()),
    )
}

fn opaque(color: Color32) -> Color32 {
    let [r, g, b, _] = color.to_srgba_unmultiplied();
    Color32::from_rgb(r, g, b)
}

/// `text`, or black or white where it cannot be read on `ground`.
pub(super) fn readable(text: Option<Color32>, ground: Color32) -> Color32 {
    text.filter(|text| contrast_ratio(*text, ground) >= 3.0)
        .unwrap_or_else(|| contrasting_fg(ground))
}

/// The colours around the slide: those of the light or dark mode, with the author's or
/// the theme's over them.
pub(super) fn palette(theme: &Theme) -> ChromePalette {
    let mode = ChromePalette::for_mode(theme.player.mode);
    let colors = theme.player_colors();
    let parse = |color: Option<&coursecraft_course::Color>| color.and_then(parse_color).map(opaque);
    let (panel, text) = (parse(colors.panel), parse(colors.panel_text));
    let mut pal = mode;
    if panel.is_some() || text.is_some() {
        let ground = panel.unwrap_or(mode.drawer_bg);
        let text = readable(text, ground);
        let softer = |share: f32| {
            let soft = mix(text, ground, share);
            if contrast_ratio(soft, ground) >= 4.0 {
                soft
            } else {
                text
            }
        };
        pal.drawer_bg = ground;
        pal.ended_card = panel.unwrap_or(mode.ended_card);
        pal.drawer_text = text;
        pal.drawer_secondary = softer(0.25);
        pal.drawer_tertiary = softer(0.35);
        pal.light = contrasting_fg(ground) != Color32::WHITE;
    }
    pal.ground = parse(colors.ground).unwrap_or(if theme.player.colors.is_own() {
        mode.ground
    } else {
        mix(pal.drawer_bg, pal.drawer_text, 0.08)
    });
    pal
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_course::{Color, PlayerColorSource};

    fn hex(text: &str) -> Color {
        Color(text.to_owned())
    }

    #[test]
    fn without_choices_the_modes_are_as_they_were() {
        let mut theme = Theme::default();
        assert_eq!(palette(&theme), ChromePalette::DARK);
        theme.player.mode = coursecraft_course::ChromeMode::Light;
        assert_eq!(palette(&theme), ChromePalette::LIGHT);
        let ctx = Context::default();
        assert_eq!(corner(&ctx, 8), CornerRadius::same(8));
        assert_eq!(
            font(&ctx, 14.0, true),
            FontId::new(14.0, FontFamily::Name("inter-bold".into()))
        );
    }

    #[test]
    fn the_learner_sets_the_size_and_the_contrast() {
        let ctx = Context::default();
        let course = Course::from_json(include_str!(
            "../../../../examples/hello-course/course.json"
        ))
        .expect("course");
        let learner = LearnerPrefs {
            text: coursecraft_course::TextSize::Largest,
            high_contrast: true,
            less_motion: None,
        };
        begin(&ctx, &course, learner);
        assert_eq!(font(&ctx, 14.0, false).size, 21.0);
        assert_eq!(mono(&ctx, 10.0).size, 15.0);
        assert!(compact_font(&ctx, 10.0, true).size < 12.0);
        let pal = palette_in(&ctx, &course);
        assert_eq!(pal, ChromePalette::HIGH_CONTRAST);
        for text in [
            pal.drawer_text,
            pal.drawer_secondary,
            pal.drawer_tertiary,
            accent_in(&ctx, &course),
        ] {
            assert!(contrast_ratio(text, pal.drawer_bg) >= 7.0);
        }
        begin(&ctx, &course, LearnerPrefs::default());
        assert_eq!(
            palette_in(&ctx, &course),
            ChromePalette::for_course(&course)
        );
        assert_eq!(accent_in(&ctx, &course), accent(&course));
    }

    #[test]
    fn text_that_cannot_be_read_gives_way() {
        let mut theme = Theme::default();
        theme.player.panel = Some(hex("#FFFFFF"));
        theme.player.panel_text = Some(hex("#FAFAFA"));
        let pal = palette(&theme);
        assert_eq!(pal.drawer_bg, Color32::WHITE);
        assert!(contrast_ratio(pal.drawer_text, pal.drawer_bg) >= 4.5);
        assert!(contrast_ratio(pal.drawer_tertiary, pal.drawer_bg) >= 4.0);
        assert!(pal.is_light());
        assert_eq!(
            pal.ground,
            ChromePalette::DARK.ground,
            "only the panel is set"
        );
    }

    #[test]
    fn the_theme_colours_the_player() {
        let mut theme = Theme {
            background: hex("#102030"),
            text: hex("#F0F0F0"),
            ..Theme::default()
        };
        theme.player.colors = PlayerColorSource::Theme;
        theme.player.panel = Some(hex("#FF0000"));
        let pal = palette(&theme);
        assert_eq!(pal.drawer_bg, Color32::from_rgb(0x10, 0x20, 0x30));
        assert_eq!(pal.drawer_text, Color32::from_rgb(0xF0, 0xF0, 0xF0));
        assert!(!pal.is_light());
        assert_ne!(pal.ground, pal.drawer_bg);
    }

    #[test]
    fn corners_scale_and_hostile_ones_stop_at_the_most() {
        assert_eq!(scaled(12, 12), 12);
        assert_eq!(scaled(12, 0), 0);
        assert_eq!(scaled(6, 24), 12);
        assert_eq!(scaled(12, 255), 24);
    }
}
