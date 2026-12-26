//! Which text boxes scroll (see "Scrolling text" in `docs/spec/triggers.md`).

use crate::{Autofit, Object, ObjectKind, TextDirection};

/// The tallest text a scrolling box reaches, in slide pixels.
pub const MAX_TEXT_SCROLL_HEIGHT: f32 = 20_000.0;

impl Object {
    /// Whether this is a text box that scrolls when its text is taller than it is.
    ///
    /// Text in columns, turned text, text that does not wrap, and a box that is rotated, mirrored
    /// or dragged by the learner cannot scroll: their text runs over the box as without autofit.
    #[must_use]
    pub fn scrolls_text(&self) -> bool {
        let ObjectKind::Text {
            style,
            autofit: Autofit::Scroll,
            point_text: false,
            ..
        } = &self.kind
        else {
            return false;
        };
        style.wrap
            && style.columns <= 1
            && style.direction == TextDirection::Horizontal
            && self.rotation.abs() < 0.01
            && !self.flip_h
            && !self.flip_v
            && self.drag.is_none()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    fn text(style: &str, rest: &str) -> Object {
        serde_json::from_str(&format!(
            r##"{{"id": "t", "frame": {{"x": 0, "y": 0, "w": 200, "h": 80}}{rest},
                "kind": {{"type": "text", "text": "Words", "autofit": "scroll",
                    "style": {{"font": "Inter", "size": 20, "color": "#000000"{style}}}}}}}"##
        ))
        .expect("text object")
    }

    #[test]
    fn only_plain_wrapped_text_scrolls() {
        let plain = text("", "");
        assert!(plain.scrolls_text());
        let saved = serde_json::to_string(&plain).expect("saved");
        assert!(saved.contains(r#""autofit":"scroll""#), "{saved}");
        for object in [
            text(r#", "wrap": false"#, ""),
            text(r#", "columns": 2"#, ""),
            text(r#", "direction": "vertical""#, ""),
            text("", r#", "rotation": 30"#),
            text("", r#", "flip_h": true"#),
        ] {
            assert!(!object.scrolls_text(), "{object:?}");
        }
    }
}
