//! Reading attributes by name, for code that handles a family of elements alike (every
//! kind of slide object, every effect, every layer). Code that knows the element reads
//! its typed fields instead. Both read values the same way, through the model's value
//! types ([`Flag`], [`Num`], [`Guid`]).

use crate::model::{self, Flag, Guid, Item, Num};

/// A GUID attribute that names something: absent, empty and the nil GUID are `None`.
pub(crate) fn guid<'a>(el: &'a Item, name: &str) -> Option<&'a str> {
    el.attr(name).and_then(Guid::read)
}

/// A typed GUID slot that names something.
pub(crate) fn g(slot: &Option<Guid>) -> Option<&str> {
    slot.as_ref().and_then(Guid::get)
}

/// A number attribute, the format's "not set" sentinels read as absent.
pub(crate) fn num(el: &Item, name: &str) -> Option<f64> {
    el.attr(name).and_then(Num::read)
}

/// A typed number slot, set and not a sentinel.
pub(crate) fn n(slot: &Option<Num>) -> Option<f64> {
    slot.as_ref().and_then(Num::get)
}

/// [`num`] as `f32`, clamped to a sane drawing range.
pub(crate) fn num_f32(el: &Item, name: &str) -> Option<f32> {
    num(el, name).map(drawing)
}

/// [`n`] as `f32`, clamped to a sane drawing range.
pub(crate) fn n_f32(slot: &Option<Num>) -> Option<f32> {
    n(slot).map(drawing)
}

fn drawing(v: f64) -> f32 {
    v.clamp(-1.0e6, 1.0e6) as f32
}

/// A boolean attribute.
pub(crate) fn flag(el: &Item, name: &str) -> Option<bool> {
    el.attr(name).and_then(Flag::read)
}

/// A typed boolean slot.
pub(crate) fn f(slot: &Option<Flag>) -> Option<bool> {
    slot.as_ref().and_then(Flag::get)
}

/// Milliseconds from a plain millisecond attribute (`start`, `dur`).
pub(crate) fn ms(el: &Item, name: &str) -> Option<u32> {
    el.attr(name).and_then(Num::read_ms)
}

/// The first child element.
pub(crate) fn first_child(el: &Item) -> Option<&Item> {
    el.elements().next()
}

/// The elements among a typed element's children.
pub(crate) fn elements(children: &[Item]) -> impl Iterator<Item = &Item> {
    children.iter().filter(|i| !matches!(i, Item::Node(_)))
}

/// A text field that holds an escaped XML document (rich text, notes), parsed. `None`
/// when the field is empty or not a document.
pub(crate) fn inner_document(text: &str) -> Option<Item> {
    let trimmed = text.trim();
    if !trimmed.starts_with('<') {
        return None;
    }
    model::parse_document(trimmed.as_bytes()).ok()
}
