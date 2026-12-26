//! What the editor calls an object.
//!
//! One rule for every place that names an object on screen (timeline rows, the States header,
//! trigger sentences, trigger pickers, Focus Order, the hint of an empty Name field):
//!
//! 1. the name the author gave it (the name a layout's place came with, such as "Title
//!    placeholder", is not one);
//! 2. else the text it shows: its first line, shortened;
//! 3. else its kind and a number, such as "Button 1" or "Picture 2".
//!
//! Two objects of the same layer that would read the same get " (2)", " (3)" and so on, so they
//! can be told apart in a list. The course model is not changed, and nothing here is written to
//! a file.
//!
//! The rule itself is `coursecraft_course`'s, shared with the review documents; here are its
//! words in the language of the interface.

use coursecraft_course::{NameWords, Object, ObjectKind, Slide};

/// The words of names, in the language of the interface.
const WORDS: NameWords = NameWords {
    kind: kind_name,
    place: |kind| tl!(kind.label()),
    group: || tl!("Group"),
    numbered,
};

/// The word for an object's kind, as the Insert tab calls it.
#[must_use]
pub fn kind_name(kind: &ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Text { .. } => tl!("Text box"),
        ObjectKind::Shape { .. } => tl!("Shape"),
        ObjectKind::Image { .. } => tl!("Picture"),
        ObjectKind::Audio { .. } => tl!("Audio"),
        ObjectKind::Video { .. } => tl!("Video"),
        ObjectKind::Web { .. } => tl!("Web object"),
        ObjectKind::TextEntry { .. } => tl!("Text entry"),
        ObjectKind::Slider { .. } => tl!("Slider"),
        ObjectKind::Dial { .. } => tl!("Dial"),
        ObjectKind::Checkbox { .. } => tl!("Checkbox"),
        ObjectKind::RadioGroup { .. } => tl!("Radio buttons"),
        ObjectKind::Marker { .. } => tl!("Marker"),
        ObjectKind::ScrollPanel { .. } => tl!("Scrolling panel"),
        ObjectKind::Timer { .. } => tl!("Timer"),
        ObjectKind::ProgressMeter { .. } => tl!("Progress meter"),
        ObjectKind::Lottie { .. } => tl!("Lottie animation"),
        ObjectKind::Button { .. } => tl!("Button"),
        ObjectKind::Path { .. } => tl!("Drawing"),
        ObjectKind::Icon { .. } => tl!("Icon"),
        ObjectKind::Table { .. } => tl!("Table"),
        ObjectKind::Chart { .. } => tl!("Chart"),
        ObjectKind::Spotlight { .. } => tl!("Spotlight"),
        ObjectKind::Hotspot { .. } => tl!("Hotspot"),
    }
}

fn numbered(word: &str, number: usize) -> String {
    craft_i18n::fmt(
        tl!("{kind} {n}"),
        &[("kind", word), ("n", &number.to_string())],
    )
}

/// What to call the object `object_id` of `slide`, or `None` when the slide has no such object.
#[must_use]
pub fn display_name(slide: &Slide, object_id: &str) -> Option<String> {
    coursecraft_course::object_name_in(slide, object_id, &WORDS)
}

/// What the object would be called with an empty Name field.
#[must_use]
pub fn name_without_author(slide: &Slide, object: &Object) -> String {
    coursecraft_course::name_without_author_in(slide, object, &WORDS)
}

/// What to call the interactive group `group_id` of `slide`: its name, else "Group 1".
#[must_use]
pub fn group_display_name(slide: &Slide, group_id: &str) -> Option<String> {
    coursecraft_course::group_name_in(slide, group_id, &WORDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The kind words are written twice, since the string check needs them in `tl!`.
    #[test]
    fn the_editor_and_the_documents_have_the_same_english_kind_words() {
        for kind in [
            serde_json::json!({ "type": "text", "text": "" }),
            serde_json::json!({ "type": "button", "label": "" }),
            serde_json::json!({ "type": "shape", "shape": "rectangle", "fill": "#ffffff" }),
            serde_json::json!({ "type": "image", "src": "a.png" }),
            serde_json::json!({ "type": "audio", "src": "a.mp3" }),
            serde_json::json!({ "type": "video", "src": "a.mp4" }),
        ] {
            let kind: ObjectKind = serde_json::from_value(kind).expect("kind parses");
            assert_eq!(kind_name(&kind), coursecraft_course::kind_name(&kind));
        }
    }
}
