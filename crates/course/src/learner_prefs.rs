//! What a learner chose in the player's own settings: text size, contrast and motion. Kept
//! on the learner's device by the player, never in the course and never sent to an LMS. See
//! `docs/spec/triggers.md`, "Learner settings".

use serde::{Deserialize, Serialize};

use crate::{MAX_CAPTION_FONT_PX, ResolvedCaption};

/// How large the player's own texts and the captions are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    #[default]
    Normal,
    Large,
    Largest,
}

impl TextSize {
    #[must_use]
    pub const fn percent(self) -> u16 {
        match self {
            Self::Normal => 100,
            Self::Large => 125,
            Self::Largest => 150,
        }
    }

    /// The size of `percent`; any other number is the normal size.
    #[must_use]
    pub const fn from_percent(percent: u16) -> Self {
        match percent {
            125 => Self::Large,
            150 => Self::Largest,
            _ => Self::Normal,
        }
    }

    /// What a font size is multiplied by.
    #[must_use]
    pub fn factor(self) -> f32 {
        f32::from(self.percent()) / 100.0
    }

    /// The next size, wrapping to the normal one.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Normal => Self::Large,
            Self::Large => Self::Largest,
            Self::Largest => Self::Normal,
        }
    }
}

/// The learner's choices. The default changes nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LearnerPrefs {
    pub text: TextSize,
    pub high_contrast: bool,
    /// Less motion on or off; `None` follows the device's own setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub less_motion: Option<bool>,
}

impl LearnerPrefs {
    /// A caption as this learner reads it: larger, and white on black in high contrast.
    #[must_use]
    pub fn caption(self, mut look: ResolvedCaption) -> ResolvedCaption {
        look.font_px = (look.font_px * self.text.factor()).min(MAX_CAPTION_FONT_PX);
        if self.high_contrast {
            look.text = [255, 255, 255];
            look.background = [0, 0, 0];
            look.background_alpha = 1.0;
        }
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{CaptionPrefs, CaptionStyle, resolve_caption_style};

    #[test]
    fn sizes_go_round_and_unknown_ones_are_normal() {
        let mut size = TextSize::Normal;
        for percent in [125, 150, 100] {
            size = size.next();
            assert_eq!(size.percent(), percent);
            assert_eq!(TextSize::from_percent(percent), size);
        }
        for hostile in [0, 99, 101, u16::MAX] {
            assert_eq!(TextSize::from_percent(hostile), TextSize::Normal);
        }
    }

    #[test]
    fn the_default_changes_no_caption_and_the_rest_is_bounded() {
        let look = resolve_caption_style(&CaptionStyle::default(), CaptionPrefs::default(), 800.0);
        assert_eq!(LearnerPrefs::default().caption(look.clone()), look);
        let prefs = LearnerPrefs {
            text: TextSize::Largest,
            high_contrast: true,
            less_motion: None,
        };
        let seen = prefs.caption(look.clone());
        assert!((seen.font_px - look.font_px * 1.5).abs() < 0.01);
        assert_eq!((seen.text, seen.background), ([255; 3], [0; 3]));
        assert!((seen.background_alpha - 1.0).abs() < f32::EPSILON);
        let huge = ResolvedCaption {
            font_px: MAX_CAPTION_FONT_PX,
            ..look
        };
        assert!(prefs.caption(huge).font_px <= MAX_CAPTION_FONT_PX);
    }
}
