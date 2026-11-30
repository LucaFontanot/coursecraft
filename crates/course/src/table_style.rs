//! Built-in table styles: what a [`TableStyle`] gives a cell that sets no fill
//! or border of its own.
//!
//! The looks are CourseCraft's own: tints and shades of one colour, a header
//! row and banded body rows. A cell's own fill and edges always win.

use crate::{Color, DashStyle, LineJoin, Outline, TablePreset, TableStyle};

/// Where a cell sits, for a style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CellPlace {
    /// In the header row (the first row, with `header_row` on).
    pub header: bool,
    /// In a banded body row (every other body row, with `banded_rows` on).
    pub band: bool,
}

impl CellPlace {
    /// The place of row `row` in a table with these options.
    #[must_use]
    pub fn of(row: usize, header_row: bool, banded_rows: bool) -> Self {
        let header = header_row && row == 0;
        let body = if header_row { row.wrapping_sub(1) } else { row };
        Self {
            header,
            band: banded_rows && !header && body % 2 == 1,
        }
    }
}

/// A style's look for one cell.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CellLook {
    pub fill: Option<Color>,
    /// Text colour, when the style sets one.
    pub text: Option<Color>,
    pub bold: bool,
    /// Edges in the order top, right, bottom, left.
    pub edges: [Option<Outline>; 4],
}

/// Every preset, in gallery order.
pub const TABLE_PRESETS: [TablePreset; 9] = [
    TablePreset::Grid,
    TablePreset::Light1,
    TablePreset::Light2,
    TablePreset::Light3,
    TablePreset::Medium1,
    TablePreset::Medium2,
    TablePreset::Medium3,
    TablePreset::Dark1,
    TablePreset::Dark2,
];

impl TablePreset {
    /// English label for the gallery tooltip.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Grid => "Grid",
            Self::Light1 => "Light 1",
            Self::Light2 => "Light 2",
            Self::Light3 => "Light 3",
            Self::Medium1 => "Medium 1",
            Self::Medium2 => "Medium 2",
            Self::Medium3 => "Medium 3",
            Self::Dark1 => "Dark 1",
            Self::Dark2 => "Dark 2",
        }
    }
}

const WHITE: (u8, u8, u8) = (255, 255, 255);
const BLACK: (u8, u8, u8) = (0, 0, 0);

fn rgb(color: &Color) -> Option<(u8, u8, u8)> {
    let hex = color.0.strip_prefix('#')?;
    let byte = |at: usize| {
        hex.get(at..at + 2)
            .and_then(|h| u8::from_str_radix(h, 16).ok())
    };
    Some((byte(0)?, byte(2)?, byte(4)?))
}

fn hex((r, g, b): (u8, u8, u8)) -> Color {
    Color(format!("#{r:02X}{g:02X}{b:02X}"))
}

/// `a` moved toward `b` by `t` (0 keeps `a`, 1 gives `b`).
fn mix(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let t = t.clamp(0.0, 1.0);
    let channel = |x: u8, y: u8| {
        let v = f32::from(x) + (f32::from(y) - f32::from(x)) * t;
        // Clamped to 0..=255 above, so the cast keeps the value.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let v = v.round().clamp(0.0, 255.0) as u8;
        v
    };
    (channel(a.0, b.0), channel(a.1, b.1), channel(a.2, b.2))
}

fn line(color: (u8, u8, u8), width: f32) -> Outline {
    Outline {
        color: hex(color),
        width,
        dash: DashStyle::Solid,
        dash_pattern: None,
        join: LineJoin::Miter,
        miter_limit: None,
    }
}

fn all(color: (u8, u8, u8), width: f32) -> [Option<Outline>; 4] {
    let l = line(color, width);
    [Some(l.clone()), Some(l.clone()), Some(l.clone()), Some(l)]
}

/// The look `style` gives a cell at `place`. `text` is the theme text colour,
/// used by the grid preset. An unreadable style colour gives no look.
#[must_use]
pub fn cell_look(style: &TableStyle, place: CellPlace, text: &Color) -> CellLook {
    let Some(c) = rgb(&style.color) else {
        return CellLook::default();
    };
    let ink = rgb(text).unwrap_or(BLACK);
    let tint = |t: f32| mix(c, WHITE, t);
    let shade = |t: f32| mix(c, BLACK, t);
    let solid_header = |body: Option<(u8, u8, u8)>, band: Option<(u8, u8, u8)>| {
        if place.header {
            (Some(c), Some(WHITE), true)
        } else if place.band {
            (band, None, false)
        } else {
            (body, None, false)
        }
    };
    let ((fill, text, bold), edges) = match style.preset {
        TablePreset::Grid => ((None, None, place.header), all(ink, 1.0)),
        TablePreset::Light1 => {
            let under = place.header.then(|| line(c, 2.0));
            (
                (place.band.then(|| tint(0.85)), None, place.header),
                [None, None, under, None],
            )
        }
        TablePreset::Light2 => (solid_header(None, Some(tint(0.88))), all(c, 1.0)),
        TablePreset::Light3 => {
            let header_text = place.header.then_some(c);
            let rule = Some(line(c, 1.0));
            (
                (place.band.then(|| tint(0.9)), header_text, place.header),
                [rule.clone(), None, rule, None],
            )
        }
        TablePreset::Medium1 => (solid_header(Some(WHITE), Some(tint(0.8))), all(c, 1.0)),
        TablePreset::Medium2 => (
            solid_header(Some(tint(0.8)), Some(tint(0.65))),
            all(WHITE, 2.0),
        ),
        TablePreset::Medium3 => {
            let (fill, text) = if place.header {
                (shade(0.5), Some(WHITE))
            } else if place.band {
                (tint(0.7), None)
            } else {
                (tint(0.85), None)
            };
            ((Some(fill), text, place.header), [None, None, None, None])
        }
        TablePreset::Dark1 => {
            let fill = if place.header {
                shade(0.7)
            } else if place.band {
                shade(0.4)
            } else {
                shade(0.25)
            };
            ((Some(fill), Some(WHITE), place.header), all(WHITE, 1.0))
        }
        TablePreset::Dark2 => {
            let fill = if place.header {
                shade(0.5)
            } else if place.band {
                shade(0.15)
            } else {
                c
            };
            ((Some(fill), Some(WHITE), place.header), all(WHITE, 1.0))
        }
    };
    CellLook {
        fill: fill.map(hex),
        text: text.map(hex),
        bold,
        edges,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(preset: TablePreset) -> TableStyle {
        TableStyle {
            preset,
            color: Color("#2F6FEB".into()),
        }
    }

    #[test]
    fn bands_skip_the_header_and_alternate() {
        let bands: Vec<bool> = (0..5).map(|r| CellPlace::of(r, true, true).band).collect();
        assert_eq!(bands, [false, false, true, false, true]);
        let bands: Vec<bool> = (0..4).map(|r| CellPlace::of(r, false, true).band).collect();
        assert_eq!(bands, [false, true, false, true]);
        assert!(!CellPlace::of(1, true, false).band);
    }

    #[test]
    fn a_solid_header_is_the_colour_with_white_bold_text() {
        let text = Color("#000000".into());
        let look = cell_look(
            &style(TablePreset::Medium2),
            CellPlace::of(0, true, false),
            &text,
        );
        assert_eq!(look.fill, Some(Color("#2F6FEB".into())));
        assert_eq!(look.text, Some(Color("#FFFFFF".into())));
        assert!(look.bold);
        let body = cell_look(
            &style(TablePreset::Medium2),
            CellPlace::of(1, true, true),
            &text,
        );
        assert!(!body.bold);
        assert_ne!(body.fill, look.fill);
    }

    #[test]
    fn every_preset_gives_valid_colours() {
        let text = Color("#1F1F1F".into());
        for preset in TABLE_PRESETS {
            for place in [
                CellPlace::of(0, true, true),
                CellPlace::of(1, true, true),
                CellPlace::of(2, true, true),
            ] {
                let look = cell_look(&style(preset), place, &text);
                for color in look.fill.iter().chain(&look.text) {
                    assert!(color.is_valid(), "{preset:?} {color:?}");
                }
                for edge in look.edges.iter().flatten() {
                    assert!(edge.color.is_valid() && edge.width > 0.0);
                }
            }
        }
    }

    #[test]
    fn a_bad_colour_gives_no_look() {
        let bad = TableStyle {
            preset: TablePreset::Dark1,
            color: Color("blue".into()),
        };
        let look = cell_look(&bad, CellPlace::default(), &Color("#000000".into()));
        assert_eq!(look, CellLook::default());
    }
}
