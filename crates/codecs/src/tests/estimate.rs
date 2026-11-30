use crate::estimate::{EstimateItem, MediaKind, estimate};
use crate::settings::{OutputQuality, Preset};

fn item(
    kind: MediaKind,
    bytes: u64,
    secs: Option<f64>,
    pixels: Option<(u32, u32)>,
) -> EstimateItem {
    EstimateItem {
        kind,
        bytes,
        duration_secs: secs,
        pixels,
    }
}

fn course() -> Vec<EstimateItem> {
    vec![
        // A minute of 44.1 kHz stereo WAV narration.
        item(MediaKind::Audio, 10_584_000, Some(60.0), None),
        // A 4000×3000 camera photo.
        item(MediaKind::Picture, 6_000_000, None, Some((4000, 3000))),
        // Two minutes of 1080p video at 12 Mbit/s.
        item(
            MediaKind::Video,
            180_000_000,
            Some(120.0),
            Some((1920, 1080)),
        ),
        item(MediaKind::Other, 50_000, None, None),
    ]
}

#[test]
fn estimate_audio_is_bitrate_times_duration() {
    let items = [item(MediaKind::Audio, 10_584_000, Some(60.0), None)];
    let (orig, est) = estimate(&items, &OutputQuality::preset(Preset::High), 1280);
    assert_eq!(orig, 10_584_000);
    assert_eq!(est, 160_000 / 8 * 60);
    let (_, light) = estimate(&items, &OutputQuality::preset(Preset::Light), 1280);
    assert_eq!(light, 64_000 / 8 * 60);
}

#[test]
fn estimate_never_exceeds_original() {
    // Already-small media: a low-bit-rate sound, a tiny picture, a small video, and hostile
    // numbers (NaN, infinite and negative durations, zero-sized pictures).
    let items = [
        item(MediaKind::Audio, 1_000, Some(60.0), None),
        item(MediaKind::Picture, 500, None, Some((640, 480))),
        item(MediaKind::Video, 10_000, Some(30.0), Some((320, 240))),
        item(MediaKind::Audio, 5_000, Some(f64::NAN), None),
        item(MediaKind::Video, 5_000, Some(f64::INFINITY), None),
        item(MediaKind::Audio, 5_000, Some(-3.0), None),
        item(MediaKind::Picture, 5_000, None, Some((0, 0))),
        item(
            MediaKind::Picture,
            u64::MAX,
            None,
            Some((u32::MAX, u32::MAX)),
        ),
    ];
    for p in [
        Preset::Original,
        Preset::High,
        Preset::Standard,
        Preset::Light,
    ] {
        let q = OutputQuality::preset(p);
        for it in &items {
            let (orig, est) = estimate(std::slice::from_ref(it), &q, 1280);
            assert!(est <= orig, "{p:?} {it:?}: {est} > {orig}");
        }
        let (orig, est) = estimate(&course(), &q, 1280);
        assert!(est <= orig);
    }
    // Lighter presets estimate smaller packages.
    let size = |p| estimate(&course(), &OutputQuality::preset(p), 1280).1;
    assert!(size(Preset::High) > size(Preset::Standard));
    assert!(size(Preset::Standard) > size(Preset::Light));
}

#[test]
fn original_preset_estimates_original_size() {
    let (orig, est) = estimate(&course(), &OutputQuality::preset(Preset::Original), 1280);
    assert_eq!(orig, est);
    assert_eq!(orig, 10_584_000 + 6_000_000 + 180_000_000 + 50_000);
    assert_eq!(estimate(&[], &OutputQuality::default(), 1280), (0, 0));
}
