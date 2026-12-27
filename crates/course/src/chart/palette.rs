//! Automatic chart colours: the theme's accents, moved lighter or darker until
//! they stay apart for readers with any kind of colour blindness and stand out
//! from the background.

use std::cell::LazyCell;

use crate::{
    ALL_THEME_COLOR_SLOTS, CHART_MAX_CATEGORIES, CHART_MAX_SERIES, ChartKind, ChartSeries, Color,
    Theme, ThemeColorSlot, chart_default_series_color,
};

/// The colours a chart is drawn with: one per category for a pie or doughnut chart,
/// else one per series. A stored colour is taken as it is; one left out is picked from
/// the theme so that it stands out from `ground`, the plain colour behind the chart
/// (`None` is the theme's background), and stays apart from all the others.
#[must_use]
pub fn chart_fill_colors(
    kind: ChartKind,
    series: &[ChartSeries],
    categories: usize,
    theme: &Theme,
    ground: Option<&Color>,
) -> Vec<Color> {
    chart_colors_on(
        theme,
        &chart_own_colors(kind, series, categories, theme),
        ground,
    )
}

/// The colours of [`chart_fill_colors`] the course stores, `None` where the chart picks
/// one.
///
/// A pie whose series has a colour of its own but no colour for some slices is one
/// without automatic colours: its first slice has the colour of the series and the
/// others go round the theme's accents.
#[must_use]
pub fn chart_own_colors(
    kind: ChartKind,
    series: &[ChartSeries],
    categories: usize,
    theme: &Theme,
) -> Vec<Option<Color>> {
    if !kind.is_pie_like() {
        return series
            .iter()
            .take(CHART_MAX_SERIES)
            .map(|one| one.color.clone())
            .collect();
    }
    let Some(first) = series.first() else {
        return vec![None; categories.min(CHART_MAX_CATEGORIES)];
    };
    (0..categories.min(CHART_MAX_CATEGORIES))
        .map(
            |index| match (first.point_colors.get(index), &first.color) {
                (Some(own), _) => own.clone(),
                (None, None) => None,
                (None, Some(color)) if index == 0 => Some(color.clone()),
                (None, Some(_)) => Some(chart_default_series_color(theme, index)),
            },
        )
        .collect()
}

/// The distance the palette aims for between any two colours, in OKLab, in normal
/// sight and in simulated red, green and blue blindness. Where no colour reaches it, the
/// furthest one is taken.
pub const CHART_MIN_COLOR_DISTANCE: f64 = 0.10;
/// The distance that tells two colours apart at a glance. The accents that reach it go
/// first, whatever their place in the theme.
const WELL_APART: f64 = 0.18;
/// How many of the shades nearest to an accent, of those that stand out from the
/// background, may stand for it.
const LIKE_THE_ACCENT: usize = 3;
/// Theme colours nearer than this give way to [`SAFE_HUES`].
const TOO_NEAR: f64 = 0.07;
/// Contrast of a bar, line or slice with the background (WCAG 1.4.11).
const MIN_CONTRAST: f64 = 3.0;

/// Hues that stay apart for every kind of sight, for themes whose own accents
/// are too alike (a grey theme).
const SAFE_HUES: [&str; 5] = ["#0072B2", "#D55E00", "#009E73", "#CC79A7", "#E69F00"];

/// Red, green and blue blindness as matrices over linear RGB (Machado, Oliveira
/// and Fernandes, 2009, full severity).
const SIGHTS: [[[f64; 3]; 3]; 3] = [
    [
        [0.152_286, 1.052_583, -0.204_868],
        [0.114_503, 0.786_281, 0.099_216],
        [-0.003_882, -0.048_116, 1.051_998],
    ],
    [
        [0.367_322, 0.860_646, -0.227_968],
        [0.280_085, 0.672_501, 0.047_413],
        [-0.011_820, 0.042_940, 0.968_881],
    ],
    [
        [1.255_528, -0.076_749, -0.178_779],
        [-0.078_411, 0.930_809, 0.147_602],
        [0.004_733, 0.691_367, 0.303_900],
    ],
];

type Triple = [f64; 3];

fn to_linear(channel: u8) -> f64 {
    let c = f64::from(channel) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(value: f64) -> u8 {
    let value = value.clamp(0.0, 1.0);
    let c = if value <= 0.003_130_8 {
        value * 12.92
    } else {
        1.055 * value.powf(1.0 / 2.4) - 0.055
    };
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    {
        (c * 255.0).round().clamp(0.0, 255.0) as u8
    }
}

fn to_oklab([r, g, b]: Triple) -> Triple {
    let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
    let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
    let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
    [
        0.210_454_255_3 * l + 0.793_617_785_0 * m - 0.004_072_046_8 * s,
        1.977_998_495_1 * l - 2.428_592_205_0 * m + 0.450_593_709_9 * s,
        0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766_0 * s,
    ]
}

fn from_oklab([lightness, a, b]: Triple) -> Triple {
    let l = (lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
    let m = (lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
    let s = (lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b).powi(3);
    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
}

/// One colour and how each kind of sight sees it.
#[derive(Clone)]
struct Seen {
    hex: String,
    luminance: f64,
    views: [Triple; 4],
}

impl Seen {
    fn new(rgb: [u8; 3]) -> Self {
        let linear = rgb.map(to_linear);
        let [r, g, b] = linear;
        let sight = |matrix: &[[f64; 3]; 3]| {
            to_oklab(matrix.map(|[x, y, z]| (x * r + y * g + z * b).clamp(0.0, 1.0)))
        };
        let [red, green, blue] = &SIGHTS;
        Self {
            hex: format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]),
            luminance: 0.2126 * r + 0.7152 * g + 0.0722 * b,
            views: [to_oklab(linear), sight(red), sight(green), sight(blue)],
        }
    }

    fn parse(color: &Color) -> Option<Self> {
        let rgba = crate::parse_color(color)?;
        Some(Self::new([rgba.r, rgba.g, rgba.b]))
    }

    /// The smallest distance over every kind of sight.
    fn distance(&self, other: &Self) -> f64 {
        self.views
            .iter()
            .zip(&other.views)
            .map(|([l1, a1, b1], [l2, a2, b2])| {
                ((l1 - l2).powi(2) + (a1 - a2).powi(2) + (b1 - b2).powi(2)).sqrt()
            })
            .fold(f64::INFINITY, f64::min)
    }

    fn contrast(&self, other: &Self) -> f64 {
        let (high, low) = if self.luminance >= other.luminance {
            (self.luminance, other.luminance)
        } else {
            (other.luminance, self.luminance)
        };
        (high + 0.05) / (low + 0.05)
    }

    /// The same hue at other lightnesses, nearest first, itself leading.
    fn family(&self) -> Vec<Self> {
        let [own, a, b] = self.views[0];
        let mut shades: Vec<(f64, Self)> = (0..18)
            .map(|step| {
                let lightness = 0.24 + 0.04 * f64::from(step);
                // Less colourful where the screen cannot show it at this lightness.
                let mut rgb = [0.0; 3];
                for keep in (0..=20).rev() {
                    let keep = f64::from(keep) / 20.0;
                    rgb = from_oklab([lightness, a * keep, b * keep]);
                    if rgb.iter().all(|c| (-0.000_1..=1.000_1).contains(c)) {
                        break;
                    }
                }
                ((lightness - own).abs(), Self::new(rgb.map(from_linear)))
            })
            .collect();
        shades.sort_by(|x, y| x.0.total_cmp(&y.0));
        std::iter::once(self.clone())
            .chain(shades.into_iter().map(|(_, shade)| shade))
            .collect()
    }
}

/// How far apart two colours stay for the reader who tells them apart least, or
/// `None` when either is not a colour.
#[must_use]
pub fn chart_color_distance(a: &Color, b: &Color) -> Option<f64> {
    Some(Seen::parse(a)?.distance(&Seen::parse(b)?))
}

fn nearest(candidate: &Seen, taken: &[Seen]) -> f64 {
    taken
        .iter()
        .map(|other| candidate.distance(other))
        .fold(f64::INFINITY, f64::min)
}

fn furthest<'a>(pool: impl Iterator<Item = &'a Seen>, taken: &[Seen]) -> Option<(f64, &'a Seen)> {
    pool.map(|candidate| (nearest(candidate, taken), candidate))
        .reduce(|best, next| if next.0 > best.0 { next } else { best })
}

/// One colour per entry of `own`: the author's colour where there is one, else a
/// colour from the theme that stays apart from all the others. Adding an entry at
/// the end keeps the automatic colours before it, unless the new one is the
/// author's own; only the last of more than twelve may change, which never matches the
/// first, its neighbour in a pie.
#[must_use]
pub fn chart_colors(theme: &Theme, own: &[Option<Color>]) -> Vec<Color> {
    chart_colors_on(theme, own, None)
}

/// [`chart_colors`] on a slide whose background is the plain colour `ground`; `None`
/// is the theme's background.
#[must_use]
pub fn chart_colors_on(theme: &Theme, own: &[Option<Color>], ground: Option<&Color>) -> Vec<Color> {
    let background = ground
        .and_then(Seen::parse)
        .or_else(|| Seen::parse(&theme.effective_slot(ThemeColorSlot::Background)))
        .unwrap_or_else(|| Seen::new([255, 255, 255]));
    let accents: Vec<Vec<Seen>> = ALL_THEME_COLOR_SLOTS
        .into_iter()
        .filter(|slot| {
            matches!(
                slot,
                ThemeColorSlot::Accent
                    | ThemeColorSlot::Accent2
                    | ThemeColorSlot::Accent3
                    | ThemeColorSlot::Accent4
                    | ThemeColorSlot::Accent5
                    | ThemeColorSlot::Accent6
            )
        })
        .filter_map(|slot| Seen::parse(&theme.effective_slot(slot)))
        .map(|accent| accent.family())
        .collect();
    let safe: LazyCell<Vec<Seen>> = LazyCell::new(|| {
        SAFE_HUES
            .iter()
            .filter_map(|hex| Seen::parse(&Color((*hex).to_owned())))
            .flat_map(|hue| hue.family())
            .collect()
    });
    let stands_out = |seen: &&Seen| seen.contrast(&background) >= MIN_CONTRAST;

    let mut taken: Vec<Seen> = own.iter().flatten().filter_map(Seen::parse).collect();
    let mut automatic: Vec<Color> = Vec::new();
    let mut repeated = 0usize;
    let mut used = vec![false; accents.len()];
    let mut colors: Vec<Color> = own
        .iter()
        .map(|color| {
            if let Some(color) = color.as_ref().filter(|c| c.is_valid()) {
                return color.clone();
            }
            // No palette keeps more colours apart than this, so a pie with many
            // slices starts over.
            if automatic.len() >= CHART_MAX_SERIES {
                let again = automatic
                    .get(repeated.checked_rem(automatic.len()).unwrap_or(0))
                    .cloned();
                repeated = repeated.saturating_add(1);
                return again.unwrap_or_else(crate::default_accent_color);
            }
            let clear = accents
                .iter()
                .zip(&mut used)
                .filter(|(_, used)| !**used)
                .find_map(|(family, used)| {
                    let shade = family
                        .iter()
                        .filter(stands_out)
                        .take(LIKE_THE_ACCENT)
                        .find(|shade| nearest(shade, &taken) >= WELL_APART)?;
                    *used = true;
                    Some(shade)
                });
            // Without one, the accents not used yet take their turn.
            let turn = used
                .iter()
                .position(|used| !used)
                .or_else(|| automatic.len().checked_rem(accents.len()))
                .unwrap_or(0);
            let family = accents.get(turn).map_or(&[][..], Vec::as_slice);
            if clear.is_none()
                && let Some(used) = used.get_mut(turn)
            {
                *used = true;
            }
            let picked = clear
                .or_else(|| {
                    family
                        .iter()
                        .filter(stands_out)
                        .find(|shade| nearest(shade, &taken) >= CHART_MIN_COLOR_DISTANCE)
                })
                .or_else(|| {
                    let themed = furthest(accents.iter().flatten().filter(stands_out), &taken);
                    match themed {
                        Some((distance, shade)) if distance >= TOO_NEAR => Some(shade),
                        _ => furthest(
                            accents
                                .iter()
                                .flatten()
                                .chain(safe.iter())
                                .filter(stands_out),
                            &taken,
                        )
                        .map(|(_, shade)| shade),
                    }
                })
                .or_else(|| family.first())
                .cloned();
            match picked {
                Some(seen) => {
                    let color = Color(seen.hex.clone());
                    taken.push(seen);
                    automatic.push(color.clone());
                    color
                }
                None => crate::default_accent_color(),
            }
        })
        .collect();
    let picked_last = own
        .last()
        .is_some_and(|color| !color.as_ref().is_some_and(Color::is_valid));
    if repeated > 0
        && picked_last
        && let [first, .., before, last] = colors.as_mut_slice()
        && last == first
        && let Some(other) = automatic
            .iter()
            .find(|color| *color != first && *color != before)
    {
        last.clone_from(other);
    }
    colors
}
