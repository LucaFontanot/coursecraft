//! Spotlight entrance and exit effect samples (L2).
//!
//! Pure functions of eased time: how opaque the veil is, how big the hole is
//! relative to its resting size, and how far it has grown toward uncovering
//! the whole slide. Semantics: `docs/spec/triggers.md`.

use coursecraft_course::Size;

/// What an effect does to the veil and hole at one instant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpotlightEffectSample {
    /// Veil opacity multiplier, `0..=1`.
    pub veil_alpha: f32,
    /// Multiplier on the resting hole, `0..=1`.
    pub hole_scale: f32,
    /// `0` = resting size, `1` = big enough to uncover the whole slide.
    pub toward_cover: f32,
}

/// The spotlight at rest: full veil, resting hole.
pub const AT_REST: SpotlightEffectSample = SpotlightEffectSample {
    veil_alpha: 1.0,
    hole_scale: 1.0,
    toward_cover: 0.0,
};

/// Which animation is playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpotlightPhase {
    Entrance,
    Exit,
}

/// Ids with their own sample; must match `SPOTLIGHT_EFFECTS` (tested).
const KNOWN: &[&str] = &["appear", "fade", "grow", "shrink"];

fn sample_of(alpha: f32, scale: f32, cover: f32) -> SpotlightEffectSample {
    SpotlightEffectSample {
        veil_alpha: alpha.clamp(0.0, 1.0),
        hole_scale: scale.clamp(0.0, 1.0),
        toward_cover: cover.clamp(0.0, 1.0),
    }
}

/// Sample effect `id` at `t` in `0..=1` (after easing). Unknown ids play as
/// fade; with `reduced` motion `grow` and `shrink` play as fade.
#[must_use]
pub fn sample_spotlight_effect(
    id: &str,
    phase: SpotlightPhase,
    t: f32,
    reduced: bool,
) -> SpotlightEffectSample {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let id = match id {
        "grow" | "shrink" if reduced => "fade",
        known if KNOWN.contains(&known) => known,
        _ => "fade",
    };
    match (phase, id) {
        (SpotlightPhase::Entrance, "appear") => {
            if t > 0.0 {
                AT_REST
            } else {
                sample_of(0.0, 1.0, 0.0)
            }
        }
        (SpotlightPhase::Entrance, "grow") => sample_of(1.0, t, 0.0),
        (SpotlightPhase::Entrance, "shrink") => sample_of(1.0, 1.0, 1.0 - t),
        (SpotlightPhase::Entrance, _) => sample_of(t, 1.0, 0.0),
        (SpotlightPhase::Exit, "appear") => {
            if t > 0.0 {
                sample_of(0.0, 1.0, 0.0)
            } else {
                AT_REST
            }
        }
        (SpotlightPhase::Exit, "grow") => sample_of(1.0, 1.0, t),
        (SpotlightPhase::Exit, "shrink") => {
            let alpha = if t < 0.8 { 1.0 } else { (1.0 - t) / 0.2 };
            sample_of(alpha, 1.0 - (t / 0.8).min(1.0), 0.0)
        }
        (SpotlightPhase::Exit, _) => sample_of(1.0 - t, 1.0, 0.0),
    }
}

/// Scale at which a hole centred at `centre` with half-extent `half` covers
/// the slide, for rectangular and elliptical holes alike (the farthest slide
/// corner must fall inside the scaled ellipse). Never below 1; non-finite
/// input gives 1.
#[must_use]
pub fn hole_scale_to_cover(centre: (f32, f32), half: (f32, f32), slide: Size) -> f32 {
    let (cx, cy) = centre;
    let hx = half.0.abs().max(1.0);
    let hy = half.1.abs().max(1.0);
    let (w, h) = (slide.w as f32, slide.h as f32);
    let mut scale = 1.0_f32;
    for (x, y) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
        let s = ((x - cx) / hx).hypot((y - cy) / hy);
        if s.is_finite() {
            scale = scale.max(s);
        }
    }
    scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use coursecraft_course::{SPOTLIGHT_EFFECTS, Size};

    #[test]
    fn registry_and_samples_match() {
        for def in SPOTLIGHT_EFFECTS {
            assert!(KNOWN.contains(&def.id), "no sample for `{}`", def.id);
        }
        for id in KNOWN {
            assert!(
                coursecraft_course::spotlight_effect_def(id).is_some(),
                "sample `{id}` is not in the registry"
            );
        }
    }

    #[test]
    fn entrance_ends_at_rest() {
        for def in SPOTLIGHT_EFFECTS {
            let s = sample_spotlight_effect(def.id, SpotlightPhase::Entrance, 1.0, false);
            assert_eq!(s, AT_REST, "{}", def.id);
        }
    }

    #[test]
    fn exit_starts_at_rest() {
        for def in SPOTLIGHT_EFFECTS {
            let s = sample_spotlight_effect(def.id, SpotlightPhase::Exit, 0.0, false);
            assert_eq!(s, AT_REST, "{}", def.id);
        }
    }

    #[test]
    fn reduced_motion_grow_is_fade() {
        let s = sample_spotlight_effect("grow", SpotlightPhase::Entrance, 0.5, true);
        assert_eq!(s.veil_alpha, 0.5);
        assert_eq!(s.hole_scale, 1.0);
        assert_eq!(s.toward_cover, 0.0);
    }

    #[test]
    fn unknown_id_plays_fade() {
        let s = sample_spotlight_effect("nope", SpotlightPhase::Entrance, 0.25, false);
        assert_eq!(s.veil_alpha, 0.25);
    }

    #[test]
    fn shrink_exit_fades_last_fifth() {
        let s = sample_spotlight_effect("shrink", SpotlightPhase::Exit, 0.9, false);
        assert!((s.veil_alpha - 0.5).abs() < 1e-5);
        assert_eq!(s.hole_scale, 0.0);
    }

    #[test]
    fn hole_scale_to_cover_corner() {
        let s = hole_scale_to_cover((0.0, 0.0), (10.0, 10.0), Size { w: 100, h: 100 });
        assert!(s >= 10.0 * std::f32::consts::SQRT_2 - 1e-3, "{s}");
    }
}
