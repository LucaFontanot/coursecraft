//! What an object is called: one rule for the editor and for the documents.
//!
//! 1. the name the author gave it (the name a layout's place came with is not
//!    one);
//! 2. else the text it shows: its first line, shortened;
//! 3. else its kind and a number, such as "Button 1".
//!
//! Two objects of the same layer that would read the same get " (2)", " (3)".
//! The rule is here; its words are [`NameWords`], which the editor fills in the
//! language of its interface and the documents ([`ENGLISH`]) in English.

use std::cmp::Ordering;

use crate::{Object, ObjectKind, PlaceholderKind, Slide};

/// The most characters of an object's own text used as its name.
const MAX_TEXT_CHARS: usize = 32;

/// The words an object's name is made of when neither its author nor its text gives one.
#[derive(Debug, Clone, Copy)]
pub struct NameWords {
    /// The word for a kind, such as "Button".
    pub kind: fn(&ObjectKind) -> &'static str,
    /// What an empty place of a layout is for, such as "Title".
    pub place: fn(PlaceholderKind) -> &'static str,
    /// The word for an interactive group.
    pub group: fn() -> &'static str,
    /// A word and its number, such as "Button 1".
    pub numbered: fn(&str, usize) -> String,
}

/// The words of the review documents.
pub const ENGLISH: NameWords = NameWords {
    kind: kind_name,
    place: |kind| kind.label(),
    group: || "Group",
    numbered: |word, number| format!("{word} {number}"),
};

/// The English word for an object's kind, as the Insert tab calls it.
#[must_use]
pub fn kind_name(kind: &ObjectKind) -> &'static str {
    match kind {
        ObjectKind::Text { .. } => "Text box",
        ObjectKind::Shape { .. } => "Shape",
        ObjectKind::Image { .. } => "Picture",
        ObjectKind::Audio { .. } => "Audio",
        ObjectKind::Video { .. } => "Video",
        ObjectKind::Web { .. } => "Web object",
        ObjectKind::TextEntry { .. } => "Text entry",
        ObjectKind::Slider { .. } => "Slider",
        ObjectKind::Dial { .. } => "Dial",
        ObjectKind::Checkbox { .. } => "Checkbox",
        ObjectKind::RadioGroup { .. } => "Radio buttons",
        ObjectKind::Marker { .. } => "Marker",
        ObjectKind::ScrollPanel { .. } => "Scrolling panel",
        ObjectKind::Timer { .. } => "Timer",
        ObjectKind::ProgressMeter { .. } => "Progress meter",
        ObjectKind::Lottie { .. } => "Lottie animation",
        ObjectKind::Button { .. } => "Button",
        ObjectKind::Path { .. } => "Drawing",
        ObjectKind::Icon { .. } => "Icon",
        ObjectKind::Table { .. } => "Table",
        ObjectKind::Chart { .. } => "Chart",
        ObjectKind::Spotlight { .. } => "Spotlight",
        ObjectKind::Hotspot { .. } => "Hotspot",
    }
}

/// The first line with something on it of the text the object shows, if any.
fn own_text(kind: &ObjectKind) -> Option<&str> {
    let text = match kind {
        ObjectKind::Text { text, .. } => text,
        ObjectKind::Button { label, .. }
        | ObjectKind::Checkbox { label, .. }
        | ObjectKind::Hotspot { label, .. } => label,
        ObjectKind::Shape {
            text: Some(shape_text),
            ..
        } => &shape_text.text,
        ObjectKind::Marker { title, .. } => title,
        ObjectKind::Chart {
            title: Some(title), ..
        } => title,
        _ => return None,
    };
    text.lines().map(str::trim).find(|line| !line.is_empty())
}

fn shorten(line: &str) -> String {
    match line.char_indices().nth(MAX_TEXT_CHARS) {
        Some((cut, _)) => format!("{}…", line.get(..cut).unwrap_or(line).trim_end()),
        None => line.to_owned(),
    }
}

fn placeholder_name(name: &str) -> Option<PlaceholderKind> {
    let label = name.strip_suffix(" placeholder")?;
    [
        PlaceholderKind::Title,
        PlaceholderKind::Text,
        PlaceholderKind::Content,
        PlaceholderKind::Picture,
        PlaceholderKind::Media,
    ]
    .into_iter()
    .find(|kind| kind.label() == label)
}

/// The author's name or the object's own text, before shortening, and whether
/// it is the text.
fn explicit_name<'a>(object: &'a Object, words: &NameWords) -> Option<(&'a str, bool)> {
    let name = object.name.trim();
    let place = placeholder_name(name);
    if name.is_empty() || place.is_some() {
        own_text(&object.kind)
            .map(|line| (line, true))
            .or_else(|| place.map(|kind| ((words.place)(kind), false)))
    } else {
        Some((name, false))
    }
}

/// `button2` before `button10`. The order of ids does not change when objects are moved to the
/// front or to the back, so neither do the numbers.
fn id_order(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn kind_and_number(slide: &Slide, object: &Object, words: &NameWords) -> String {
    let same_kind = std::mem::discriminant(&object.kind);
    let before = slide
        .objects
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.objects.iter()))
        .filter(|other| {
            std::mem::discriminant(&other.kind) == same_kind
                && id_order(&other.id, &object.id).is_lt()
        })
        .count();
    (words.numbered)((words.kind)(&object.kind), before.saturating_add(1))
}

fn name_among(slide: &Slide, siblings: &[Object], object: &Object, words: &NameWords) -> String {
    let reads_as = |other: &Object, base: &str| {
        explicit_name(other, words).is_some_and(|(name, is_text)| {
            name == base || (is_text && base.ends_with('…') && shorten(name) == base)
        })
    };
    let (base, before) = match explicit_name(object, words) {
        Some((name, is_text)) => {
            let base = if is_text {
                shorten(name)
            } else {
                name.to_owned()
            };
            let before = siblings
                .iter()
                .filter(|other| id_order(&other.id, &object.id).is_lt() && reads_as(other, &base))
                .count();
            (base, before)
        }
        None => {
            // Numbers differ within a kind; only a typed name can read the same.
            let base = kind_and_number(slide, object, words);
            let before = siblings
                .iter()
                .filter(|other| reads_as(other, &base))
                .count();
            (base, before)
        }
    };
    if before == 0 {
        base
    } else {
        format!("{base} ({})", before.saturating_add(1))
    }
}

/// What to call the interactive group `id` of `slide`: its name, else "Group 1".
#[must_use]
pub fn group_name_in(slide: &Slide, id: &str, words: &NameWords) -> Option<String> {
    let (group, _) = slide.interactive_group(id)?;
    let name = group.name.trim();
    if !name.is_empty() {
        return Some(name.to_owned());
    }
    let before = slide
        .groups
        .iter()
        .chain(slide.layers.iter().flat_map(|layer| layer.groups.iter()))
        .filter(|other| other.interactive && id_order(&other.id, &group.id).is_lt())
        .count();
    Some((words.numbered)((words.group)(), before.saturating_add(1)))
}

/// What to call the object `id` of `slide`, or `None` when the slide has no such object.
#[must_use]
pub fn object_name_in(slide: &Slide, id: &str, words: &NameWords) -> Option<String> {
    std::iter::once(slide.objects.as_slice())
        .chain(slide.layers.iter().map(|layer| layer.objects.as_slice()))
        .find_map(|objects| {
            objects
                .iter()
                .find(|object| object.id == id)
                .map(|object| name_among(slide, objects, object, words))
        })
}

/// What the object would be called with an empty name.
#[must_use]
pub fn name_without_author_in(slide: &Slide, object: &Object, words: &NameWords) -> String {
    match own_text(&object.kind) {
        Some(line) => shorten(line),
        None => kind_and_number(slide, object, words),
    }
}

/// What the documents call the object or interactive group `id` of `slide`. An id that
/// names neither is returned as it is.
pub(crate) fn object_name(slide: &Slide, id: &str) -> String {
    object_name_in(slide, id, &ENGLISH)
        .or_else(|| group_name_in(slide, id, &ENGLISH))
        .unwrap_or_else(|| id.to_owned())
}

/// [`object_name`], with "(button group)" and the layer for an interactive
/// group, so it is not read as a plain object.
pub(crate) fn target_name(slide: &Slide, id: &str) -> String {
    let name = object_name(slide, id);
    match slide.interactive_group(id) {
        Some((_, Some(layer))) => {
            let layer = slide
                .layer(layer)
                .filter(|l| !l.name.trim().is_empty())
                .map_or(layer, |l| l.name.as_str());
            format!("{name} (button group, {layer})")
        }
        Some((_, None)) => format!("{name} (button group)"),
        None => name,
    }
}

/// The label of a state: the built-in ones as the editor names them, an
/// author's own as written.
pub(crate) fn state_words(name: &str) -> &str {
    match name {
        "normal" => "Normal",
        "hidden" => "Hidden",
        "hover" => "Hover",
        "down" => "Down",
        "selected" => "Selected",
        "visited" => "Visited",
        "disabled" => "Disabled",
        "drag_over" => "Drag over",
        "drop_correct" => "Drop correct",
        "drop_incorrect" => "Drop incorrect",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn slide() -> Slide {
        serde_json::from_value(serde_json::json!({
            "id": "s", "title": "S", "duration_ms": 1000,
            "objects": [
                { "id": "b1", "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
                  "kind": { "type": "button", "label": "" } },
                { "id": "b2", "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
                  "kind": { "type": "button", "label": "Go" } },
                { "id": "b3", "name": "Go", "frame": { "x": 0, "y": 0, "w": 10, "h": 10 },
                  "kind": { "type": "button", "label": "" } }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn the_same_rule_gives_the_names_in_other_words() {
        let other = NameWords {
            kind: |_| "Knopf",
            numbered: |word, number| format!("{number}. {word}"),
            ..ENGLISH
        };
        let slide = slide();
        assert_eq!(object_name(&slide, "b1"), "Button 1");
        assert_eq!(object_name_in(&slide, "b1", &other).unwrap(), "1. Knopf");
        for words in [&ENGLISH, &other] {
            assert_eq!(object_name_in(&slide, "b2", words).unwrap(), "Go");
            assert_eq!(object_name_in(&slide, "b3", words).unwrap(), "Go (2)");
        }
        assert_eq!(object_name(&slide, "gone"), "gone");
    }
}
