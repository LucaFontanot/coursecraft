//! The settings of the phone layout. What they do is in `docs/spec/triggers.md`, "Phone layout";
//! the layout itself is `crate::phone_layout`.

use serde::{Deserialize, Serialize};

/// How a slide shows on a phone held upright.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PhoneLayout {
    /// The whole slide, scaled to the window.
    #[default]
    Scale,
    /// One column that scrolls, with text of a readable size.
    Column,
}

impl PhoneLayout {
    pub(super) fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Highest place an author can give a block of the column.
pub const MAX_PHONE_ORDER: u16 = 999;

/// How one object behaves in the phone layout. It changes nothing on the whole slide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PhoneObject {
    /// Leave the object out of the column.
    #[serde(skip_serializing_if = "is_false")]
    pub hide: bool,
    /// Keep the object in one block with the block that follows it.
    #[serde(skip_serializing_if = "is_false")]
    pub keep_with_next: bool,
    /// The place of the object's block in the column, from 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<u16>,
}

impl PhoneObject {
    /// Whether nothing is set. An object without settings carries none at all.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// `phone` for a file: nothing where nothing is set.
    pub(super) fn is_unset(phone: &Option<Self>) -> bool {
        phone.is_none_or(|phone| phone.is_empty())
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}
