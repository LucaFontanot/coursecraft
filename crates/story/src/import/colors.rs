//! Colours: the DrawingML colour model used in fills and lines, resolved
//! against a master's named colour list, and the short text-colour strings of
//! rich text (`#RRGGBB`, `#RRGGBB,AA`, `dk1,00`).

use std::collections::HashMap;

use craft_drawingml::color::{ColorTransform, Rgba, apply};

use super::values::{elements, first_child};
use crate::model::{ClrLst, Item};

/// A master's named colours (`clrLst`): the Office twelve plus the tool's own slots.
#[derive(Debug, Clone, Default)]
pub(crate) struct Palette {
    named: HashMap<String, Rgba>,
}

impl Palette {
    /// Read `master/clrLst`. Unknown or malformed entries are skipped.
    pub(crate) fn from_master(master: &Item) -> Self {
        let mut named = HashMap::new();
        if let Some(list) = master.first::<ClrLst>() {
            for slot in elements(&list.children) {
                if let Some(rgba) = first_child(slot).and_then(|c| base_color(c, &Self::default()))
                {
                    named.insert(slot.local().to_string(), rgba);
                }
            }
        }
        Self { named }
    }

    fn get(&self, name: &str) -> Option<Rgba> {
        let key = match name {
            // DrawingML aliases for the first four slots.
            "tx1" => "dk1",
            "bg1" => "lt1",
            "tx2" => "dk2",
            "bg2" => "lt2",
            other => other,
        };
        self.named.get(key).copied().or_else(|| default_slot(key))
    }

    /// The `accent1` colour, the usual default fill of new shapes and buttons.
    pub(crate) fn accent(&self) -> Rgba {
        self.get("accent1").unwrap_or(Rgba::rgb(0x4F, 0x81, 0xBD))
    }

    /// The `dk1` colour, the usual default text colour.
    pub(crate) fn text(&self) -> Rgba {
        self.get("dk1").unwrap_or(Rgba::BLACK)
    }
}

/// The Office default theme, used when a master lacks a slot.
fn default_slot(name: &str) -> Option<Rgba> {
    let hex = match name {
        "dk1" => "000000",
        "lt1" => "FFFFFF",
        "dk2" => "1F497D",
        "lt2" => "EEECE1",
        "accent1" => "4F81BD",
        "accent2" => "C0504D",
        "accent3" => "9BBB59",
        "accent4" => "8064A2",
        "accent5" => "4BACC6",
        "accent6" => "F79646",
        "hlink" => "0000FF",
        "folHlink" => "800080",
        _ => return None,
    };
    Rgba::from_hex(hex)
}

/// A colour element (`srgbClr`, `schemeClr`, `sysClr`, `prstClr`) with its transforms.
fn base_color(el: &Item, palette: &Palette) -> Option<Rgba> {
    let base = match el.local() {
        "srgbClr" => Rgba::from_hex(el.attr("val")?)?,
        "schemeClr" => palette.get(el.attr("val")?)?,
        "sysClr" => Rgba::from_hex(el.attr("lastClr").unwrap_or("000000"))?,
        "prstClr" => match el.attr("val")? {
            "white" => Rgba::WHITE,
            "black" => Rgba::BLACK,
            _ => return None,
        },
        _ => return None,
    };
    let transforms: Vec<ColorTransform> = el.elements().filter_map(transform).collect();
    Some(apply(base, &transforms))
}

fn transform(t: &Item) -> Option<ColorTransform> {
    ColorTransform::from_xml(t.local(), t.attr("val").and_then(craft_xml::value::to_i32))
}

/// The colour inside a holder such as `clr`, `solidFill` or `foreClr`, given the
/// holder's children: its first colour child, or a `clr` child's first colour child.
pub(crate) fn resolve(holder: &[Item], palette: &Palette) -> Option<Rgba> {
    for child in elements(holder) {
        if child.local() == "clr" {
            if let Some(c) = first_child(child).and_then(|c| base_color(c, palette)) {
                // Transforms may also sit beside the colour, inside `clr`
                // (`<clr><srgbClr/><alpha val="15000"/></clr>`).
                let beside: Vec<ColorTransform> =
                    child.elements().skip(1).filter_map(transform).collect();
                return Some(if beside.is_empty() {
                    c
                } else {
                    apply(c, &beside)
                });
            }
        } else if let Some(c) = base_color(child, palette) {
            return Some(c);
        }
    }
    None
}

/// A `#RRGGBB` or `#RRGGBBAA` string for the course model.
pub(crate) fn to_hex(c: Rgba) -> String {
    if c.a == 255 {
        format!("#{}", c.hex())
    } else {
        format!("#{}{:02X}", c.hex(), c.a)
    }
}

/// A rich-text colour string. `#RRGGBB` is opaque; `#RRGGBB,AA` carries an alpha byte
/// in hex, and `#000000,00` is the format's "no colour" default, so a zero alpha reads as
/// `None`. A scheme name may carry a two-digit suffix (`dk1,07`) that selects a gallery
/// variant; the variant is not decoded yet and the base slot colour is used.
pub(crate) fn text_color(spec: &str, palette: &Palette) -> Option<Rgba> {
    let (base, suffix) = match spec.split_once(',') {
        Some((b, s)) => (b.trim(), Some(s.trim())),
        None => (spec.trim(), None),
    };
    if base.starts_with('#') {
        let rgba = Rgba::from_hex(base)?;
        let alpha = match suffix {
            Some(s) => u8::from_str_radix(s, 16).ok()?,
            None => 255,
        };
        return (alpha > 0).then_some(rgba.with_alpha(alpha));
    }
    palette.get(base)
}

#[cfg(test)]
mod tests {
    use super::{Palette, text_color, to_hex};

    #[test]
    fn text_colours_read_hex_and_scheme_names() {
        let p = Palette::default();
        assert_eq!(
            text_color("#0176B8", &p).map(to_hex).as_deref(),
            Some("#0176B8")
        );
        assert_eq!(
            text_color("lt1,00", &p).map(to_hex).as_deref(),
            Some("#FFFFFF")
        );
        assert_eq!(
            text_color("dk1,07", &p).map(to_hex).as_deref(),
            Some("#000000")
        );
        assert_eq!(text_color("#000000,00", &p), None);
        assert_eq!(
            text_color("#FF0000,80", &p).map(to_hex).as_deref(),
            Some("#FF000080")
        );
        assert_eq!(text_color("nonsense", &p), None);
    }
}
