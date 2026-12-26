//! Mixing a voice whose level or speed is not the file's own: fades, the author's
//! playback rate, and a level that moves while it plays.
//!
//! The plain path in [`crate::audio_mix`] copies samples as they are; this one works
//! out each output sample from its position in the file.

use coursecraft_course::{ClipMap, MediaCut, ObjectKind, Trim, sane_media_rate};

use crate::audio_mix::{SAMPLES_PER_MS, sat_add};

/// How a clip plays, from its object: what is kept, how fast, and its fades.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ClipPlay {
    pub(crate) trim: Option<Trim>,
    pub(crate) cuts: Vec<MediaCut>,
    pub(crate) rate: f32,
    pub(crate) fade_in_ms: u64,
    pub(crate) fade_out_ms: u64,
}

impl Default for ClipPlay {
    fn default() -> Self {
        Self {
            trim: None,
            cuts: Vec::new(),
            rate: 1.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
        }
    }
}

impl ClipPlay {
    /// The way a sound or video plays; the whole file as recorded for anything else.
    pub(crate) fn of(kind: &ObjectKind) -> Self {
        match kind {
            ObjectKind::Audio {
                trim,
                cuts,
                rate,
                fade_in_ms,
                fade_out_ms,
                ..
            }
            | ObjectKind::Video {
                trim,
                cuts,
                rate,
                fade_in_ms,
                fade_out_ms,
                ..
            } => Self {
                trim: *trim,
                cuts: cuts.clone(),
                rate: *rate,
                fade_in_ms: *fade_in_ms,
                fade_out_ms: *fade_out_ms,
            },
            _ => Self::default(),
        }
    }

    /// The clip's time map over a decoded file of `file_ms`.
    pub(crate) fn map(&self, file_ms: u64) -> ClipMap {
        ClipMap::new(self.trim, &self.cuts, (file_ms > 0).then_some(file_ms)).at_rate(self.rate)
    }
}

/// One voice as [`mix_shaped`] needs it.
pub(crate) struct ShapedVoice<'a> {
    /// The decoded file, interleaved stereo.
    pub(crate) samples: &'a [i16],
    pub(crate) map: &'a ClipMap,
    pub(crate) rate: f32,
    pub(crate) fade_in_ms: u64,
    pub(crate) fade_out_ms: u64,
    pub(crate) volume: f32,
    /// The share of `volume` at the first and the last sample mixed.
    pub(crate) level: (f32, f32),
}

impl ShapedVoice<'_> {
    /// The file's sample at the fractional frame `at`, on one channel.
    fn sample(&self, at: f64, channel: usize) -> f32 {
        let whole = at.floor();
        let part = (at - whole) as f32;
        let frame = whole as usize;
        let get = |frame: usize| {
            frame
                .checked_mul(2)
                .and_then(|i| self.samples.get(i.saturating_add(channel)))
                .copied()
                .map(f32::from)
        };
        let here = get(frame).unwrap_or(0.0);
        if part <= 0.0 {
            return here;
        }
        let next = get(frame.saturating_add(1)).unwrap_or(here);
        here + (next - here) * part
    }
}

/// Mix `frames` stereo samples of `voice` from the file time `file_ms` into `master`.
/// Returns the file time reached and whether the clip ran out on the way.
pub(crate) fn mix_shaped(
    voice: &ShapedVoice<'_>,
    file_ms: u64,
    frames: usize,
    master: &mut [i16],
) -> (u64, bool) {
    let total = voice.samples.len() / 2;
    let step = f64::from(sane_media_rate(voice.rate));
    let mut at = file_ms.max(voice.map.effective_start_ms()) as f64 * SAMPLES_PER_MS as f64;
    let mut known_ms = u64::MAX;
    let mut gain = 0.0;
    for i in 0..frames {
        let ms = (at / SAMPLES_PER_MS as f64) as u64;
        if ms != known_ms {
            if let Some(cut) = voice.map.removed_at(ms) {
                at = cut.end_ms as f64 * SAMPLES_PER_MS as f64;
            }
            known_ms = (at / SAMPLES_PER_MS as f64) as u64;
            let ended = voice
                .map
                .effective_end_ms()
                .is_some_and(|end| known_ms >= end);
            if ended {
                return (known_ms, true);
            }
            gain = voice.volume
                * coursecraft_logic::media_fade_gain_with_map(
                    voice.map,
                    known_ms,
                    voice.fade_in_ms,
                    voice.fade_out_ms,
                );
        }
        if at as usize >= total {
            return (known_ms, true);
        }
        let along = i as f32 / frames.max(1) as f32;
        let level = voice.level.0 + (voice.level.1 - voice.level.0) * along;
        for channel in 0..2 {
            let value = (voice.sample(at, channel) * gain * level).round() as i32;
            if let Some(out) = master.get_mut(i * 2 + channel) {
                *out = sat_add(*out, value);
            }
        }
        at += step;
    }
    let reached = (at / SAMPLES_PER_MS as f64).ceil() as u64;
    (reached, at as usize >= total)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn flat(ms: usize) -> Vec<i16> {
        vec![1000; ms * SAMPLES_PER_MS as usize * 2]
    }

    fn voice<'a>(samples: &'a [i16], map: &'a ClipMap, rate: f32) -> ShapedVoice<'a> {
        ShapedVoice {
            samples,
            map,
            rate,
            fade_in_ms: 0,
            fade_out_ms: 0,
            volume: 1.0,
            level: (1.0, 1.0),
        }
    }

    #[test]
    fn a_fast_clip_runs_out_in_half_the_time() {
        let samples = flat(100);
        let map = ClipMap::new(None, &[], Some(100)).at_rate(2.0);
        let mut master = vec![0i16; 100 * 96];
        let (_, ended) = mix_shaped(&voice(&samples, &map, 2.0), 0, 40 * 48, &mut master);
        assert!(!ended);
        let mut master = vec![0i16; 100 * 96];
        let (_, ended) = mix_shaped(&voice(&samples, &map, 2.0), 0, 100 * 48, &mut master);
        assert!(ended);
        assert_eq!(master[49 * 96], 1000);
        assert_eq!(master[51 * 96], 0);
    }

    #[test]
    fn a_fade_in_starts_silent_and_reaches_the_volume() {
        let samples = flat(100);
        let map = ClipMap::new(None, &[], Some(100));
        let mut voice = voice(&samples, &map, 1.0);
        voice.fade_in_ms = 50;
        voice.volume = 0.5;
        let mut master = vec![0i16; 100 * 96];
        mix_shaped(&voice, 0, 100 * 48, &mut master);
        assert_eq!(master[0], 0);
        assert_eq!(master[25 * 96], 250);
        assert_eq!(master[60 * 96], 500);
    }

    #[test]
    fn a_level_moves_across_the_frame() {
        let samples = flat(100);
        let map = ClipMap::new(None, &[], Some(100));
        let mut voice = voice(&samples, &map, 1.0);
        voice.level = (1.0, 0.5);
        let mut master = vec![0i16; 100 * 96];
        mix_shaped(&voice, 0, 100 * 48, &mut master);
        assert_eq!(master[0], 1000);
        assert_eq!(master[50 * 96], 750);
    }

    #[test]
    fn hostile_positions_end_the_clip() {
        let samples = flat(10);
        let map = ClipMap::new(None, &[], None);
        let mut master = vec![0i16; 96];
        let (_, ended) = mix_shaped(&voice(&samples, &map, 1.0), u64::MAX, 48, &mut master);
        assert!(ended);
        assert!(master.iter().all(|sample| *sample == 0));
    }
}
