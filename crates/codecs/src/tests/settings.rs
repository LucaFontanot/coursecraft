use crate::settings::*;

#[test]
fn presets_match_spec_table() {
    let high = OutputQuality::preset(Preset::High);
    assert_eq!(high.preset, Preset::High);
    assert_eq!(
        high.pictures,
        PictureSettings {
            codec: PictureCodec::Jpeg,
            quality: 90,
            max_side: MaxSide::SlideTimes(2)
        }
    );
    assert_eq!(
        high.video,
        VideoSettings {
            codec: VideoCodec::H264,
            quality: VideoQuality::High,
            max_height: Some(1080)
        }
    );
    assert_eq!(
        high.audio,
        AudioSettings {
            codec: AudioCodec::Aac,
            bitrate_kbps: 160,
            channels: Channels::Keep,
            sample_rate: None
        }
    );

    let standard = OutputQuality::preset(Preset::Standard);
    assert_eq!(
        standard.pictures,
        PictureSettings {
            codec: PictureCodec::Jpeg,
            quality: 80,
            max_side: MaxSide::SlideTimes(2)
        }
    );
    assert_eq!(
        standard.video,
        VideoSettings {
            codec: VideoCodec::H264,
            quality: VideoQuality::Medium,
            max_height: Some(720)
        }
    );
    assert_eq!(
        standard.audio,
        AudioSettings {
            codec: AudioCodec::Aac,
            bitrate_kbps: 96,
            channels: Channels::MonoWhenVoice,
            sample_rate: None
        }
    );

    let light = OutputQuality::preset(Preset::Light);
    assert_eq!(
        light.pictures,
        PictureSettings {
            codec: PictureCodec::Webp,
            quality: 70,
            max_side: MaxSide::SlideTimes(1)
        }
    );
    assert_eq!(
        light.video,
        VideoSettings {
            codec: VideoCodec::H264,
            quality: VideoQuality::Low,
            max_height: Some(540)
        }
    );
    assert_eq!(
        light.audio,
        AudioSettings {
            codec: AudioCodec::Aac,
            bitrate_kbps: 64,
            channels: Channels::Mono,
            sample_rate: Some(32_000)
        }
    );

    let original = OutputQuality::preset(Preset::Original);
    assert_eq!(original, OutputQuality::default());
    assert_eq!(original.pictures.codec, PictureCodec::Original);
    assert_eq!(original.pictures.max_side, MaxSide::Original);
    assert_eq!(original.video.codec, VideoCodec::Original);
    assert_eq!(original.audio.codec, AudioCodec::Original);

    let custom = OutputQuality::preset(Preset::Custom);
    assert_eq!(custom.preset, Preset::Custom);
    assert_eq!(
        (custom.pictures, custom.video, custom.audio),
        (high.pictures, high.video, high.audio)
    );

    for p in Preset::NAMED {
        assert_eq!(OutputQuality::preset(p).matched_preset(), p);
    }
}

#[test]
fn editing_a_field_makes_custom() {
    let mut q = OutputQuality::preset(Preset::Standard);
    q.audio.bitrate_kbps = 128;
    assert_eq!(q.matched_preset(), Preset::Custom);

    let mut q = OutputQuality::preset(Preset::Light);
    q.pictures.max_side = MaxSide::SlideTimes(2);
    assert_eq!(q.matched_preset(), Preset::Custom);

    // Editing back to the preset's values matches it again, whatever the stored preset says.
    q.pictures.max_side = MaxSide::SlideTimes(1);
    q.preset = Preset::Custom;
    assert_eq!(q.matched_preset(), Preset::Light);
}

#[test]
fn serde_round_trip() {
    for p in [
        Preset::Original,
        Preset::High,
        Preset::Standard,
        Preset::Light,
        Preset::Custom,
    ] {
        let q = OutputQuality::preset(p);
        let json = serde_json::to_string(&q).unwrap();
        let back: OutputQuality = serde_json::from_str(&json).unwrap();
        assert_eq!(back, q);
    }
    let json = serde_json::to_value(OutputQuality::preset(Preset::Light)).unwrap();
    assert_eq!(json["preset"], "light");
    assert_eq!(json["pictures"]["codec"], "webp");
    assert_eq!(json["pictures"]["max_side"]["slide_times"], 1);
    assert_eq!(json["audio"]["channels"], "mono");
    assert_eq!(json["audio"]["sample_rate"], 32_000);
    assert_eq!(json["video"]["codec"], "h264");

    // Unknown fields are refused.
    let mut bad = json.clone();
    bad["audio"]["bitrate"] = 1.into();
    assert!(serde_json::from_value::<OutputQuality>(bad).is_err());
    let mut bad = json;
    bad["extra"] = true.into();
    assert!(serde_json::from_value::<OutputQuality>(bad).is_err());
}
