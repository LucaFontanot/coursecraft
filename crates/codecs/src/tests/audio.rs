use crate::audio::{decode_pcm, decode_pcm_limited, header_duration_ms, reencode_audio, resample};
use crate::settings::{AudioCodec, AudioSettings, Channels};
use craft_audio::AudioBuffer;

/// A 16-bit PCM WAV file of planar `channels`.
fn wav(rate: u32, channels: &[Vec<f32>]) -> Vec<u8> {
    let ch = channels.len() as u16;
    let frames = channels[0].len();
    let data_len = (frames * channels.len() * 2) as u32;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36 + data_len).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&1u16.to_le_bytes());
    v.extend_from_slice(&ch.to_le_bytes());
    v.extend_from_slice(&rate.to_le_bytes());
    v.extend_from_slice(&(rate.wrapping_mul(u32::from(ch) * 2)).to_le_bytes());
    v.extend_from_slice(&(ch * 2).to_le_bytes());
    v.extend_from_slice(&16u16.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&data_len.to_le_bytes());
    for f in 0..frames {
        for c in channels {
            let s = (c[f].clamp(-1.0, 1.0) * 32767.0) as i16;
            v.extend_from_slice(&s.to_le_bytes());
        }
    }
    v
}

/// A sine with a little deterministic noise, so lossy encoders spend their bit rate.
fn tone(rate: u32, secs: f32, freq: f32, seed: u32) -> Vec<f32> {
    let mut state = seed.wrapping_mul(2_654_435_761).max(1);
    (0..(rate as f32 * secs) as usize)
        .map(|i| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            let noise = (state as f32 / u32::MAX as f32 - 0.5) * 0.2;
            0.5 * (2.0 * std::f32::consts::PI * freq * i as f32 / rate as f32).sin() + noise
        })
        .collect()
}

fn settings(codec: AudioCodec, kbps: u32) -> AudioSettings {
    AudioSettings {
        codec,
        bitrate_kbps: kbps,
        channels: Channels::Keep,
        sample_rate: None,
    }
}

#[test]
fn aac_m4a_at_bitrate() {
    let secs = 4.0;
    let left = tone(44_100, secs, 440.0, 1);
    let right = tone(44_100, secs, 660.0, 2);
    let input = wav(44_100, &[left, right]);
    let out = reencode_audio(&input, Some("wav"), &settings(AudioCodec::Aac, 128)).unwrap();
    assert_eq!(out.ext, "m4a");
    let expected = 128_000.0 / 8.0 * f64::from(secs);
    let size = out.bytes.len() as f64;
    assert!(
        (size - expected).abs() <= expected * 0.25,
        "{size} bytes, expected about {expected}"
    );
    let pcm = decode_pcm(&out.bytes, Some("m4a")).unwrap();
    assert_eq!((pcm.sample_rate, pcm.channels), (44_100, 2));
    let frames = pcm.samples.len() / 2;
    assert!(
        (frames as f32 - 44_100.0 * secs).abs() < 2048.0,
        "{frames} frames"
    );
}

#[test]
fn mp3_output_decodes() {
    let input = wav(44_100, &[tone(44_100, 2.0, 440.0, 3)]);
    let out = reencode_audio(&input, Some("wav"), &settings(AudioCodec::Mp3, 64)).unwrap();
    assert_eq!(out.ext, "mp3");
    let pcm = decode_pcm(&out.bytes, Some("mp3")).unwrap();
    assert_eq!((pcm.sample_rate, pcm.channels), (44_100, 1));
    assert!(pcm.samples.len() >= 88_200, "{} samples", pcm.samples.len());
}

#[test]
fn opus_ogg_output_decodes() {
    let left = tone(44_100, 2.0, 440.0, 4);
    let right = tone(44_100, 2.0, 550.0, 5);
    let input = wav(44_100, &[left, right]);
    let out = reencode_audio(&input, Some("wav"), &settings(AudioCodec::Opus, 64)).unwrap();
    assert_eq!(out.ext, "opus");
    assert_eq!(&out.bytes[..4], b"OggS");
    let pcm = decode_pcm(&out.bytes, Some("opus")).unwrap();
    assert_eq!((pcm.sample_rate, pcm.channels), (48_000, 2));
    // Pre-skip and end trimming give back the input's length at 48 kHz.
    let frames = pcm.samples.len() / 2;
    assert!((frames as i64 - 96_000).abs() <= 960, "{frames} frames");
    let rms = (pcm.samples.iter().map(|s| s * s).sum::<f32>() / pcm.samples.len() as f32).sqrt();
    assert!(rms > 0.2, "rms {rms}");
}

#[test]
fn mono_when_voice_downmixes_identical_channels() {
    let voice = tone(44_100, 2.0, 220.0, 6);
    let input = wav(44_100, &[voice.clone(), voice]);
    let s = AudioSettings {
        channels: Channels::MonoWhenVoice,
        ..settings(AudioCodec::Aac, 96)
    };
    let out = reencode_audio(&input, Some("wav"), &s).unwrap();
    assert_eq!(decode_pcm(&out.bytes, Some("m4a")).unwrap().channels, 1);
}

#[test]
fn keeps_stereo_when_channels_differ() {
    let input = wav(
        44_100,
        &[tone(44_100, 2.0, 220.0, 7), tone(44_100, 2.0, 330.0, 8)],
    );
    let s = AudioSettings {
        channels: Channels::MonoWhenVoice,
        ..settings(AudioCodec::Aac, 96)
    };
    let out = reencode_audio(&input, Some("wav"), &s).unwrap();
    assert_eq!(decode_pcm(&out.bytes, Some("m4a")).unwrap().channels, 2);

    // Mono always downmixes.
    let s = AudioSettings {
        channels: Channels::Mono,
        ..s
    };
    let out = reencode_audio(&input, Some("wav"), &s).unwrap();
    assert_eq!(decode_pcm(&out.bytes, Some("m4a")).unwrap().channels, 1);
}

#[test]
fn resamples_to_32k() {
    let input = wav(44_100, &[tone(44_100, 2.0, 440.0, 9)]);
    let s = AudioSettings {
        sample_rate: Some(32_000),
        ..settings(AudioCodec::Aac, 64)
    };
    let out = reencode_audio(&input, Some("wav"), &s).unwrap();
    let pcm = decode_pcm(&out.bytes, Some("m4a")).unwrap();
    assert_eq!(pcm.sample_rate, 32_000);
    assert!(
        (pcm.samples.len() as i64 - 64_000).abs() < 2048,
        "{} samples",
        pcm.samples.len()
    );

    // The resampler keeps a tone's level and pitch: 1 kHz at 48 kHz has 1000 cycles a second.
    let sine: Vec<f32> = (0..48_000)
        .map(|i| (2.0 * std::f32::consts::PI * 1000.0 * i as f32 / 48_000.0).sin())
        .collect();
    let down = resample(
        &AudioBuffer {
            sample_rate: 48_000,
            channels: vec![sine],
        },
        32_000,
    )
    .unwrap();
    assert_eq!(down.sample_rate, 32_000);
    let ch = &down.channels[0];
    assert_eq!(ch.len(), 32_000);
    let middle = &ch[1000..31_000];
    let peak = middle.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    assert!((peak - 1.0).abs() < 0.01, "peak {peak}");
    let crossings = middle
        .windows(2)
        .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
        .count();
    assert!((crossings as i64 - 937).abs() <= 1, "{crossings} cycles");
}

#[test]
fn larger_result_keeps_original() {
    let input = wav(44_100, &[tone(44_100, 2.0, 440.0, 10)]);
    let small = reencode_audio(&input, Some("wav"), &settings(AudioCodec::Mp3, 32)).unwrap();
    assert!(reencode_audio(&small.bytes, Some("mp3"), &settings(AudioCodec::Mp3, 320)).is_none());
    // Original codec with nothing to change ships as is.
    assert!(reencode_audio(&input, Some("wav"), &settings(AudioCodec::Original, 32)).is_none());
}

#[test]
fn undecodable_media_ships_as_is() {
    let junk = b"definitely not audio, just some bytes".repeat(100);
    assert!(reencode_audio(&junk, Some("mp3"), &settings(AudioCodec::Aac, 64)).is_none());
    assert!(reencode_audio(&[], None, &settings(AudioCodec::Opus, 64)).is_none());
    assert!(decode_pcm(&junk, None).is_err());
    // A WAV header claiming more data than there is decodes what is there, or fails; never panics.
    let mut truncated = wav(44_100, &[tone(44_100, 0.5, 440.0, 11)]);
    truncated.truncate(100);
    let _ = reencode_audio(&truncated, Some("wav"), &settings(AudioCodec::Mp3, 64));
}

#[test]
fn hostile_sample_rate_is_rejected() {
    // A WAV header claiming 4 GHz: refused before any filter table is built.
    let input = wav(4_000_000_000, &[tone(44_100, 0.1, 440.0, 12)]);
    assert!(decode_pcm(&input, Some("wav")).is_err());
    for codec in [AudioCodec::Aac, AudioCodec::Mp3, AudioCodec::Opus] {
        let s = AudioSettings {
            sample_rate: Some(32_000),
            ..settings(codec, 64)
        };
        assert!(reencode_audio(&input, Some("wav"), &s).is_none());
    }
    // The resampler refuses extreme ratios either way, whatever the buffer holds.
    let buf = |rate| AudioBuffer {
        sample_rate: rate,
        channels: vec![vec![0.0; 16]],
    };
    assert!(resample(&buf(4_000_000_000), 48_000).is_err());
    assert!(resample(&buf(1), 48_000).is_err());
    assert!(resample(&buf(48_000), 0).is_err());
    assert!(resample(&buf(384_000), 24_000).is_ok());
    assert!(resample(&buf(8_000), 96_000).is_ok());
}

#[test]
fn decode_pcm_limited_refuses_audio_over_the_limit() {
    // One second of stereo at 8 kHz: 16 000 samples.
    let bytes = wav(
        8_000,
        &[tone(8_000, 1.0, 440.0, 1), tone(8_000, 1.0, 660.0, 2)],
    );
    let pcm = decode_pcm_limited(&bytes, Some("wav"), 16_000).unwrap();
    assert_eq!(pcm.samples.len(), 16_000);
    assert!(decode_pcm_limited(&bytes, Some("wav"), 15_999).is_err());
    assert!(decode_pcm_limited(&bytes, Some("wav"), 0).is_err());
    // decode_pcm keeps its own cap and decodes the same audio.
    assert_eq!(decode_pcm(&bytes, Some("wav")).unwrap(), pcm);
}

#[test]
fn header_duration_reads_the_length_without_decoding() {
    let bytes = wav(8_000, &[tone(8_000, 10.0, 440.0, 3)]);
    assert_eq!(
        header_duration_ms(&bytes, Some("wav")).unwrap(),
        Some(10_000)
    );
    assert!(header_duration_ms(b"not audio", Some("mp3")).is_err());
}
