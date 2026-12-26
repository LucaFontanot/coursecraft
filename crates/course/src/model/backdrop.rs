//! How an object mixes with what is drawn beneath it.

use serde::{Deserialize, Serialize};

use super::objects::{Object, ObjectKind};

/// Widest backdrop blur a file may hold, in slide pixels.
pub const MAX_BACKDROP_BLUR: f32 = 50.0;

/// Most objects of one slide that mix with what is beneath them; further ones draw plain.
pub const MAX_BACKDROPS_PER_SLIDE: usize = 4;

/// How an object's colours mix with the ones beneath it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
    /// The object covers what is beneath it.
    #[default]
    Normal,
    /// Darkens: white changes nothing, black stays black.
    Multiply,
    /// Lightens: black changes nothing, white stays white.
    Screen,
    /// Multiplies the dark parts beneath and screens the light ones.
    Overlay,
    /// The darker of the two, channel by channel.
    Darken,
    /// The lighter of the two, channel by channel.
    Lighten,
    /// A gentle Overlay.
    SoftLight,
    /// The distance between the two, channel by channel.
    Difference,
}

impl BlendMode {
    /// Every mode, in menu order.
    pub const ALL: [Self; 8] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::SoftLight,
        Self::Difference,
    ];

    fn is_normal(&self) -> bool {
        *self == Self::Normal
    }

    /// One channel of the object (`over`) mixed with the one beneath it (`under`), both `0..=1`.
    #[must_use]
    pub fn mix(self, under: f32, over: f32) -> f32 {
        let screen = |a: f32, b: f32| a + b - a * b;
        match self {
            Self::Normal => over,
            Self::Multiply => under * over,
            Self::Screen => screen(under, over),
            Self::Overlay if under <= 0.5 => 2.0 * under * over,
            Self::Overlay => screen(2.0 * under - 1.0, over),
            Self::Darken => under.min(over),
            Self::Lighten => under.max(over),
            Self::SoftLight if over <= 0.5 => under - (1.0 - 2.0 * over) * under * (1.0 - under),
            Self::SoftLight => {
                let lifted = if under <= 0.25 {
                    ((16.0 * under - 12.0) * under + 4.0) * under
                } else {
                    under.max(0.0).sqrt()
                };
                under + (2.0 * over - 1.0) * (lifted - under)
            }
            Self::Difference => (under - over).abs(),
        }
    }
}

/// How an object treats what is drawn beneath it on the slide.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Backdrop {
    /// Omitted when normal.
    #[serde(default, skip_serializing_if = "BlendMode::is_normal")]
    pub blend: BlendMode,
    /// Blur of what shows through the object, in slide pixels, clamped to
    /// `0..=`[`MAX_BACKDROP_BLUR`]. Omitted when 0.
    #[serde(
        default,
        skip_serializing_if = "is_zero",
        deserialize_with = "deserialize_blur"
    )]
    pub blur: f32,
}

impl Backdrop {
    /// Whether it changes nothing.
    #[must_use]
    pub fn is_none(&self) -> bool {
        self.blend.is_normal() && is_zero(&self.blur)
    }

    /// Whether `object` has a blend mode or a blur that its kind draws.
    #[must_use]
    pub fn mixes(object: &Object) -> bool {
        object.backdrop.is_some_and(|look| {
            (!look.blend.is_normal() && Self::blends(&object.kind))
                || (!is_zero(&look.blur) && Self::blurs(&object.kind))
        })
    }

    /// Whether objects of this kind draw a blend mode.
    #[must_use]
    pub fn blends(kind: &ObjectKind) -> bool {
        Self::blurs(kind) || matches!(kind, ObjectKind::Image { .. } | ObjectKind::Icon { .. })
    }

    /// Whether objects of this kind blur what shows through them. A picture and an icon have
    /// no body for it to show through.
    #[must_use]
    pub fn blurs(kind: &ObjectKind) -> bool {
        match kind {
            ObjectKind::Shape { .. } | ObjectKind::Button { .. } | ObjectKind::Text { .. } => true,
            ObjectKind::Path { path } => path.closed,
            _ => false,
        }
    }
}

fn is_zero(value: &f32) -> bool {
    !(value.is_finite() && *value > 0.0)
}

fn deserialize_blur<'de, D>(deserializer: D) -> Result<f32, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = f32::deserialize(deserializer)?;
    Ok(if value.is_finite() {
        value.clamp(0.0, MAX_BACKDROP_BLUR)
    } else {
        0.0
    })
}
