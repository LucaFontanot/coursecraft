//! What the player is drawn with: its colours, font and corners. See
//! `docs/spec/course-model.md`, "Player layout and look".

use serde::{Deserialize, Serialize};

use super::theme::{ChromeMode, Color, Theme, default_bar_color, default_bar_text_color};
use super::types::is_false;

/// Roundest corners the player takes, in points.
pub const MAX_PLAYER_RADIUS: u8 = 24;
/// The corners of the player bar unless the author sets others, in points.
pub const DEFAULT_PLAYER_RADIUS: u8 = 12;

/// Player chrome theme: colours, font and corners.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerTheme {
    #[serde(default = "default_bar_color")]
    pub bar: Color,
    #[serde(default = "default_bar_text_color")]
    pub bar_text: Color,
    /// Light or dark player chrome: the ground around the slide, the menu
    /// drawer and column, and the end card. Omitted when dark.
    #[serde(default, skip_serializing_if = "ChromeMode::is_dark")]
    pub mode: ChromeMode,
    /// Whether the player has colours of its own or takes the course theme's.
    #[serde(default, skip_serializing_if = "PlayerColorSource::is_own")]
    pub colors: PlayerColorSource,
    /// The ground around the slide; unset, `mode` picks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ground: Option<Color>,
    /// The ground of the menu and the end card; unset, `mode` picks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel: Option<Color>,
    /// The text on `panel`; unset, one that can be read on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub panel_text: Option<Color>,
    /// The colour of what is chosen or in focus; unset, the theme's accent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accent: Option<Color>,
    /// Corners of the bar in points, `0..=24`; other corners follow in proportion.
    /// Unset, 12.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<u8>,
    /// The font of the player's texts; unset, the player's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// Use the theme's body font, in place of `font`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub theme_font: bool,
}

impl Default for PlayerTheme {
    fn default() -> Self {
        Self {
            bar: default_bar_color(),
            bar_text: default_bar_text_color(),
            mode: ChromeMode::Dark,
            colors: PlayerColorSource::Own,
            ground: None,
            panel: None,
            panel_text: None,
            accent: None,
            radius: None,
            font: None,
            theme_font: false,
        }
    }
}

/// Where the player's colours come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerColorSource {
    /// `mode`, `bar` and the player's own colours.
    #[default]
    Own,
    /// The course theme's background, text and accent.
    Theme,
}

impl PlayerColorSource {
    #[must_use]
    pub fn is_own(&self) -> bool {
        *self == Self::Own
    }
}

/// The colours in effect. `None` leaves the choice to the player's light or dark mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerColors<'t> {
    pub bar: &'t Color,
    pub bar_text: &'t Color,
    pub ground: Option<&'t Color>,
    pub panel: Option<&'t Color>,
    pub panel_text: Option<&'t Color>,
    pub accent: &'t Color,
}

impl PlayerTheme {
    /// The own colours that may be unset, with their field names.
    #[must_use]
    pub fn optional_colors(&self) -> [(&'static str, Option<&Color>); 4] {
        [
            ("ground", self.ground.as_ref()),
            ("panel", self.panel.as_ref()),
            ("panel_text", self.panel_text.as_ref()),
            ("accent", self.accent.as_ref()),
        ]
    }

    /// The place of the own colour `name` of [`Self::optional_colors`].
    pub fn optional_color_mut(&mut self, name: &str) -> Option<&mut Option<Color>> {
        match name {
            "ground" => Some(&mut self.ground),
            "panel" => Some(&mut self.panel),
            "panel_text" => Some(&mut self.panel_text),
            "accent" => Some(&mut self.accent),
            _ => None,
        }
    }
}

impl Theme {
    /// The colours the player is drawn with. From the theme, the bar and the menu are
    /// the slide's background with the theme's text on them.
    #[must_use]
    pub fn player_colors(&self) -> PlayerColors<'_> {
        let player = &self.player;
        match player.colors {
            PlayerColorSource::Own => PlayerColors {
                bar: &player.bar,
                bar_text: &player.bar_text,
                ground: player.ground.as_ref(),
                panel: player.panel.as_ref(),
                panel_text: player.panel_text.as_ref(),
                accent: player.accent.as_ref().unwrap_or(&self.accent),
            },
            PlayerColorSource::Theme => PlayerColors {
                bar: &self.background,
                bar_text: &self.text,
                ground: self.background_2.as_ref(),
                panel: Some(&self.background),
                panel_text: Some(&self.text),
                accent: &self.accent,
            },
        }
    }

    /// The font of the player's texts; `None` for the player's own.
    #[must_use]
    pub fn player_font(&self) -> Option<&str> {
        let font = if self.player.theme_font {
            Some(self.font.as_str())
        } else {
            self.player.font.as_deref()
        };
        font.map(str::trim).filter(|font| !font.is_empty())
    }
}
