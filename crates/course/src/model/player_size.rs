//! How large the player draws the slide. See `docs/spec/triggers.md`, "Size and backdrop".

use serde::{Deserialize, Serialize};

/// How large the player draws the slide in its window. The whole slide shows in each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerSize {
    /// As large as the window lets it.
    #[default]
    Fit,
    /// Never larger than the slide's own size; smaller where the window is.
    Actual,
    /// As [`Self::Fit`], with the slide's background carried on to the window's edges.
    Fill,
}

impl PlayerSize {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}
