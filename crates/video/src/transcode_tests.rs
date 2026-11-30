use super::*;

#[test]
fn target_size_keeps_aspect_and_evens() {
    assert_eq!(target_size(320, 240, Some(120)), Ok((160, 120)));
    assert_eq!(target_size(320, 240, None), Ok((320, 240)));
    assert_eq!(
        target_size(320, 240, Some(1080)),
        Ok((320, 240)),
        "never upscaled"
    );
    assert_eq!(target_size(1920, 1080, Some(720)), Ok((1280, 720)));
    assert_eq!(target_size(321, 241, None), Ok((320, 240)));
    assert_eq!(target_size(8000, 4000, None), Ok((4096, 2048)));
    assert!(target_size(0, 10, None).is_err());
    assert!(target_size(8, 8, None).is_err());
}

#[test]
fn bitrates_follow_quality_and_codec() {
    let h = video_kbps(VideoTarget::H264Mp4, TranscodeQuality::High, 1920, 1080);
    let m = video_kbps(VideoTarget::H264Mp4, TranscodeQuality::Medium, 1280, 720);
    let l = video_kbps(VideoTarget::H264Mp4, TranscodeQuality::Low, 960, 540);
    assert_eq!((h, m, l), (5000, 2000, 900));
    let v = video_kbps(VideoTarget::Vp9Webm, TranscodeQuality::Medium, 1280, 720);
    assert_eq!(v, 1400);
}

#[test]
fn planar_chunk_downmixes_and_resamples() {
    let pcm = Pcm {
        sample_rate: 24_000,
        channels: 2,
        samples: vec![16384, 0, 16384, 0, 16384, 0, 16384, 0],
    };
    let out = planar_chunk(&pcm, 1, 48_000, 0, 8);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].len(), 8);
    assert!(out[0].iter().all(|s| (s - 0.25).abs() < 1e-3));
}

// ---- end to end, on fixtures written with `Mp4Writer` ----

use crate::mp4::{AudioSettings, Mp4Settings, Mp4Writer};
use std::cell::Cell;
use std::path::PathBuf;
use std::time::Instant;

const FPS: u32 = 25;
const FRAMES: u32 = 64;

/// A moving pattern (`noise`: a fresh random picture every frame).
fn picture(width: u32, height: u32, i: u32, noise: bool, seed: &mut u32) -> Vec<u8> {
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let px = if noise {
                *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let r = seed.to_le_bytes();
                [r[1], r[2], r[3], 255]
            } else {
                let xs = x + i * 4;
                [
                    (xs % 256) as u8,
                    (y * 255 / height) as u8,
                    ((xs ^ y) & 255) as u8,
                    255,
                ]
            };
            rgba.extend_from_slice(&px);
        }
    }
    rgba
}

/// A 2.56 s 320x240 clip at 25 fps, with a 440 Hz stereo tone when `audio`.
fn fixture(dir: &Path, name: &str, audio: bool, noise: bool) -> PathBuf {
    let path = dir.join(name);
    let (width, height) = (320, 240);
    let settings = Mp4Settings {
        width,
        height,
        fps: FPS,
        audio: audio.then_some(AudioSettings {
            sample_rate: 48_000,
            channels: 2,
        }),
        video_bitrate_bps: 2_000_000,
    };
    let mut writer = Mp4Writer::create(&path, settings).expect("create fixture");
    let mut seed = 7u32;
    for i in 0..FRAMES {
        let pts_ms = u64::from(i) * 1000 / u64::from(FPS);
        if audio {
            // 40 ms of tone per frame.
            let samples: Vec<i16> = (0..1920)
                .flat_map(|k| {
                    let t = f64::from(i * 1920 + k) / 48_000.0;
                    let s = ((std::f64::consts::TAU * 440.0 * t).sin() * 8000.0) as i16;
                    [s, s]
                })
                .collect();
            writer.write_audio(&samples, pts_ms).expect("audio");
        }
        let rgba = picture(width, height, i, noise, &mut seed);
        writer.write_frame(&rgba, pts_ms).expect("frame");
    }
    writer.finish().expect("finish fixture");
    path
}

fn options(
    target: VideoTarget,
    quality: TranscodeQuality,
    max_height: Option<u32>,
) -> TranscodeOptions {
    TranscodeOptions {
        target,
        quality,
        max_height,
        audio_bitrate_bps: 64_000,
        audio_mono: false,
    }
}

fn run(input: &Path, opts: &TranscodeOptions) -> Option<Transcoded> {
    let started = Instant::now();
    let out = transcode(input, opts, &|_| {}, &|| false).expect("transcode");
    eprintln!("{:?} took {:?}", opts.target, started.elapsed());
    out
}

fn save(dir: &Path, out: &Transcoded) -> PathBuf {
    let path = dir.join(format!("out.{}", out.ext));
    std::fs::write(&path, &out.bytes).expect("write output");
    path
}

/// Decode every frame; returns (frames, width, height).
fn play(path: &Path) -> (usize, u32, u32) {
    let mut file = VideoFile::open(path).expect("output opens");
    file.set_max_width(MAX_DIMENSION);
    let (w, h) = (file.width(), file.height());
    let mut frames = 0;
    while let Some(frame) = file.next_frame().expect("output decodes") {
        assert_eq!((frame.width, frame.height), (w, h));
        frames += 1;
    }
    (frames, w, h)
}

#[test]
fn h264_downscales_to_max_height() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = fixture(dir.path(), "in.mp4", false, false);
    let opts = options(VideoTarget::H264Mp4, TranscodeQuality::Medium, Some(120));
    let out = run(&input, &opts).expect("smaller");
    assert_eq!(out.ext, "mp4");
    let path = save(dir.path(), &out);
    let (frames, w, h) = play(&path);
    assert_eq!((w, h), (160, 120), "aspect kept");
    assert_eq!(frames, FRAMES as usize);
    let file = VideoFile::open(&path).expect("opens");
    assert!(
        file.duration_ms().abs_diff(2560) <= 80,
        "{}",
        file.duration_ms()
    );
}

#[test]
fn vp9_webm_plays_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = fixture(dir.path(), "in.mp4", false, false);
    let opts = options(VideoTarget::Vp9Webm, TranscodeQuality::Low, Some(120));
    let out = run(&input, &opts).expect("smaller");
    assert_eq!(out.ext, "webm");
    assert!(out.bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]), "EBML");
    let (frames, w, h) = play(&save(dir.path(), &out));
    assert_eq!((w, h, frames), (160, 120, FRAMES as usize));
}

#[test]
fn av1_mp4_plays_back() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = fixture(dir.path(), "in.mp4", false, false);
    let opts = options(VideoTarget::Av1Mp4, TranscodeQuality::Low, Some(120));
    let out = run(&input, &opts).expect("smaller");
    assert_eq!(out.ext, "mp4");
    let (frames, w, h) = play(&save(dir.path(), &out));
    assert_eq!((w, h, frames), (160, 120, FRAMES as usize));
}

#[test]
fn keeps_original_when_not_smaller() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = fixture(dir.path(), "in.mp4", false, true);
    // Noise at Low and 120 lines: a small file …
    let low = run(
        &input,
        &options(VideoTarget::H264Mp4, TranscodeQuality::Low, Some(120)),
    )
    .expect("smaller");
    let small = save(dir.path(), &low);
    // … that High at the same size can only make bigger.
    let again = run(
        &small,
        &options(VideoTarget::H264Mp4, TranscodeQuality::High, None),
    );
    assert!(again.is_none(), "kept the original");
}

#[test]
fn audio_track_survives() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = fixture(dir.path(), "in.mp4", true, false);
    let source = VideoFile::decode_audio(&input)
        .expect("decodes")
        .expect("audio");
    let source_ms = source.samples.len() as u64 * 1000
        / u64::from(source.channels)
        / u64::from(source.sample_rate);
    for (target, mono) in [(VideoTarget::H264Mp4, false), (VideoTarget::Vp9Webm, true)] {
        let mut opts = options(target, TranscodeQuality::Low, Some(120));
        opts.audio_mono = mono;
        let out = run(&input, &opts).expect("smaller");
        let path = save(dir.path(), &out);
        assert!(VideoFile::open(&path).expect("opens").has_audio());
        let pcm = VideoFile::decode_audio(&path)
            .expect("decodes")
            .expect("audio");
        assert_eq!(pcm.channels, if mono { 1 } else { 2 }, "{target:?}");
        let ms =
            pcm.samples.len() as u64 * 1000 / u64::from(pcm.channels) / u64::from(pcm.sample_rate);
        assert!(
            ms.abs_diff(source_ms) <= 60,
            "{target:?}: {ms} ms vs {source_ms} ms"
        );
        let loud = pcm
            .samples
            .iter()
            .filter(|s| s.unsigned_abs() > 2000)
            .count();
        assert!(
            loud > pcm.samples.len() / 4,
            "{target:?}: the tone survives"
        );
    }
}

#[test]
fn cancel_stops_early() {
    let dir = tempfile::tempdir().expect("tempdir");
    let input = fixture(dir.path(), "in.mp4", false, false);
    let polls = Cell::new(0u32);
    let last = Cell::new(0.0f32);
    let opts = options(VideoTarget::H264Mp4, TranscodeQuality::Low, Some(120));
    let result = transcode(&input, &opts, &|p| last.set(p), &|| {
        polls.set(polls.get() + 1);
        polls.get() > 5
    });
    let e = result.expect_err("cancelled");
    assert!(e.is_cancelled(), "{e}");
    assert_eq!(polls.get(), 6, "stopped at the first poll that asked");
    assert!(last.get() < 0.5, "progress {}", last.get());
}

/// Encoder speed at 720p and an ffmpeg decode of every target, when ffmpeg is installed:
/// `cargo test -p coursecraft-video --release transcode_speed -- --ignored --nocapture`.
#[test]
#[ignore = "slow: measures encoder speed"]
fn transcode_speed_720p() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("720.mp4");
    let (width, height) = (1280, 720);
    let settings = Mp4Settings {
        width,
        height,
        fps: FPS,
        audio: Some(AudioSettings {
            sample_rate: 48_000,
            channels: 2,
        }),
        video_bitrate_bps: 8_000_000,
    };
    let mut writer = Mp4Writer::create(&path, settings).expect("create");
    let mut seed = 1;
    for i in 0..(FPS * 2) {
        let pts_ms = u64::from(i) * 1000 / u64::from(FPS);
        writer.write_audio(&[0i16; 3840], pts_ms).expect("audio");
        let rgba = picture(width, height, i, false, &mut seed);
        writer.write_frame(&rgba, pts_ms).expect("frame");
    }
    writer.finish().expect("finish");
    for target in [
        VideoTarget::H264Mp4,
        VideoTarget::Vp9Webm,
        VideoTarget::Av1Mp4,
    ] {
        let opts = options(target, TranscodeQuality::Medium, Some(720));
        let started = Instant::now();
        let out = transcode(&path, &opts, &|_| {}, &|| false).expect("transcode");
        let secs = started.elapsed().as_secs_f64() / 2.0;
        let Some(out) = out else {
            eprintln!("{target:?}: not smaller");
            continue;
        };
        eprintln!(
            "{target:?}: {secs:.2} s per second of 720p, {} bytes",
            out.bytes.len()
        );
        let file = save(dir.path(), &out);
        if let Ok(o) = std::process::Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(&file)
            .args(["-f", "null", "-"])
            .output()
        {
            let log = String::from_utf8_lossy(&o.stderr);
            assert!(
                o.status.success() && log.trim().is_empty(),
                "{target:?}: {log}"
            );
        }
    }
}
