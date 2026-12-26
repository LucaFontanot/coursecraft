//! The layers a slide's background can stack.

use serde::{Deserialize, Serialize};

use super::objects::{FillStyle, default_opacity, deserialize_opacity, is_default_opacity};
use super::theme::Color;

/// Most background layers a slide or master may hold.
pub const MAX_BACKGROUND_LAYERS: usize = 6;

/// One rectangle over the whole slide, above its background and under every object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundLayer {
    /// Drawn when the layer has no `fill_style`; its alpha is used.
    pub color: Color,
    /// Gradient, picture or pattern, drawn in place of `color`. Omitted when unset.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_style: Option<FillStyle>,
    /// How much of the layer shows, `0..=1`. Omitted when 1.
    #[serde(
        default = "default_opacity",
        deserialize_with = "deserialize_opacity",
        skip_serializing_if = "is_default_opacity"
    )]
    pub opacity: f32,
}

impl BackgroundLayer {
    /// Whether the layer can draw anything.
    #[must_use]
    pub fn is_visible(&self) -> bool {
        self.opacity > 0.0
    }
}

/// The layers of a file: at most [`MAX_BACKGROUND_LAYERS`], the ones above dropped on load.
pub(super) fn deserialize_background_layers<'de, D>(
    deserializer: D,
) -> Result<Vec<BackgroundLayer>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut layers = Vec::<BackgroundLayer>::deserialize(deserializer)?;
    layers.truncate(MAX_BACKGROUND_LAYERS);
    Ok(layers)
}
