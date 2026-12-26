//! What a trigger sentence calls an object.
//!
//! The same rule as the editor's `object_names` (in English, as the documents
//! are), and it must stay the same until the two share one function:
//!
//! 1. the name the author gave it (the name a layout's place came with is not
//!    one);
//! 2. else the text it shows: its first line, shortened;
//! 3. else its kind and a number, such as "Button 1".
//!
//! Two objects of the same layer that would read the same get " (2)", " (3)".

use std::cmp::Ordering;

use crate::{Object, ObjectKind, PlaceholderKind, Slide};

/// The most characters of an object's own text used as its name.
const MAX_TEXT_CHARS: usize = 32;

fn kind_name(kind: &ObjectKind) -> &'static str {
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
fn explicit_name(object: &Object) -> Option<(&str, bool)> {
    let name = object.name.trim();
    let place = placeholder_name(name);
    if name.is_empty() || place.is_some() {
        own_text(&object.kind)
            .map(|line| (line, true))
            .or_else(|| place.map(|kind| (kind.label(), false)))
    } else {
        Some((name, false))
    }
}

/// `button2` before `button10`.
fn id_order(a: &str, b: &str) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn kind_and_number(slide: &Slide, object: &Object) -> String {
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
    format!("{} {}", kind_name(&object.kind), before.saturating_add(1))
}

fn name_among(slide: &Slide, siblings: &[Object], object: &Object) -> String {
    let reads_as = |other: &Object, base: &str| {
        explicit_name(other).is_some_and(|(name, is_text)| {
            name == base || (is_text && base.ends_with('…') && shorten(name) == base)
        })
    };
    let (base, before) = match explicit_name(object) {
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
            let base = kind_and_number(slide, object);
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

fn group_name(slide: &Slide, id: &str) -> Option<String> {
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
    Some(format!("Group {}", before.saturating_add(1)))
}

/// What to call the object or interactive group `id` of `slide`. An id that
/// names neither is returned as it is.
pub(crate) fn object_name(slide: &Slide, id: &str) -> String {
    std::iter::once(slide.objects.as_slice())
        .chain(slide.layers.iter().map(|layer| layer.objects.as_slice()))
        .find_map(|objects| {
            objects
                .iter()
                .find(|object| object.id == id)
                .map(|object| name_among(slide, objects, object))
        })
        .or_else(|| group_name(slide, id))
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
