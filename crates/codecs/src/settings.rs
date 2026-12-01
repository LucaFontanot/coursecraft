//! Output quality settings: what publish writes for pictures, video and audio, and the presets.
//!
//! Every struct rejects unknown fields and every enum is written in `snake_case`, so a
//! `course.json` with a typo fails to load instead of publishing at the wrong quality.

use serde::{Deserialize, Serialize};

/// A named set of output settings. [`Preset::Custom`] is any set that matches no named one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// Media ships as it is in the project.
    #[default]
    Original,
    /// Near-transparent quality (the default for new courses).
    High,
    /// Smaller packages for typical courses.
    Standard,
    /// The smallest packages: WebP pictures, low video, mono 32 kHz audio.
    Light,
    /// Settings edited by hand.
    Custom,
}

impl Preset {
    /// The presets with fixed values, in the order menus list them.
    pub const NAMED: [Preset; 4] = [
        Preset::Original,
        Preset::High,
        Preset::Standard,
        Preset::Light,
    ];
}

/// The codec pictures are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureCodec {
    /// Keep each picture's format.
    #[default]
    Original,
    /// JPEG (pictures with transparency become WebP instead).
    Jpeg,
    /// Lossy WebP, keeps transparency.
    Webp,
    /// Lossless PNG.
    Png,
}

/// The longest side a picture keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaxSide {
    /// No resize.
    #[default]
    Original,
    /// At most this many times the slide's longest side.
    SlideTimes(u8),
}

/// What publish does with pictures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PictureSettings {
    /// Output codec.
    pub codec: PictureCodec,
    /// Lossy quality, 1 to 100 (ignored by PNG and Original).
    pub quality: u8,
    /// Longest side.
    pub max_side: MaxSide,
}

impl Default for PictureSettings {
    fn default() -> Self {
        Self {
            codec: PictureCodec::Original,
            quality: 90,
            max_side: MaxSide::Original,
        }
    }
}

/// The codec videos are written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCodec {
    /// Keep each video as it is.
    #[default]
    Original,
    /// H.264 in MP4.
    H264,
    /// VP9 in WebM.
    Vp9,
    /// AV1 in MP4.
    Av1,
}

/// Video quality: the bit rate for a given height.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoQuality {
    /// The smallest files.
    Low,
    /// Typical courses.
    Medium,
    /// Near-transparent.
    #[default]
    High,
}

/// What publish does with videos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VideoSettings {
    /// Output codec.
    pub codec: VideoCodec,
    /// Quality.
    pub quality: VideoQuality,
    /// The tallest frame, in pixels; `None` keeps the height.
    pub max_height: Option<u32>,
}

/// The codec audio is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioCodec {
    /// Keep each sound as it is.
    #[default]
    Original,
    /// AAC-LC in M4A.
    Aac,
    /// MP3.
    Mp3,
    /// Opus in Ogg.
    Opus,
}

/// How many channels audio keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channels {
    /// As recorded.
    #[default]
    Keep,
    /// Mono when every channel carries the same signal (a voice recorded in stereo).
    MonoWhenVoice,
    /// Always mono.
    Mono,
}

/// What publish does with audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioSettings {
    /// Output codec.
    pub codec: AudioCodec,
    /// Bit rate for all channels together, kbit/s.
    pub bitrate_kbps: u32,
    /// Channels.
    pub channels: Channels,
    /// Output sample rate in Hz; `None` keeps the rate.
    pub sample_rate: Option<u32>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            codec: AudioCodec::Original,
            bitrate_kbps: 160,
            channels: Channels::Keep,
            sample_rate: None,
        }
    }
}

/// Every output setting of a course.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutputQuality {
    /// The preset the settings came from, or [`Preset::Custom`].
    pub preset: Preset,
    /// Pictures.
    pub pictures: PictureSettings,
    /// Video.
    pub video: VideoSettings,
    /// Audio.
    pub audio: AudioSettings,
}

impl OutputQuality {
    /// The values of `p`. [`Preset::Custom`] starts from High's values.
    pub fn preset(p: Preset) -> Self {
        let mut q = match p {
            Preset::Original => Self::default(),
            Preset::High | Preset::Custom => Self::values(
                PictureSettings {
                    codec: PictureCodec::Jpeg,
                    quality: 90,
                    max_side: MaxSide::SlideTimes(2),
                },
                VideoSettings {
                    codec: VideoCodec::H264,
                    quality: VideoQuality::High,
                    max_height: Some(1080),
                },
                AudioSettings {
                    codec: AudioCodec::Aac,
                    bitrate_kbps: 160,
                    channels: Channels::Keep,
                    sample_rate: None,
                },
            ),
            Preset::Standard => Self::values(
                PictureSettings {
                    codec: PictureCodec::Jpeg,
                    quality: 80,
                    max_side: MaxSide::SlideTimes(2),
                },
                VideoSettings {
                    codec: VideoCodec::H264,
                    quality: VideoQuality::Medium,
                    max_height: Some(720),
                },
                AudioSettings {
                    codec: AudioCodec::Aac,
                    bitrate_kbps: 96,
                    channels: Channels::MonoWhenVoice,
                    sample_rate: None,
                },
            ),
            Preset::Light => Self::values(
                PictureSettings {
                    codec: PictureCodec::Webp,
                    quality: 70,
                    max_side: MaxSide::SlideTimes(1),
                },
                VideoSettings {
                    codec: VideoCodec::H264,
                    quality: VideoQuality::Low,
                    max_height: Some(540),
                },
                AudioSettings {
                    codec: AudioCodec::Aac,
                    bitrate_kbps: 64,
                    channels: Channels::Mono,
                    sample_rate: Some(32_000),
                },
            ),
        };
        q.preset = p;
        q
    }

    fn values(pictures: PictureSettings, video: VideoSettings, audio: AudioSettings) -> Self {
        Self {
            preset: Preset::Custom,
            pictures,
            video,
            audio,
        }
    }

    /// The named preset whose values these are, or [`Preset::Custom`]. The stored
    /// [`OutputQuality::preset`] is not looked at.
    pub fn matched_preset(&self) -> Preset {
        Preset::NAMED
            .into_iter()
            .find(|&p| {
                let named = Self::preset(p);
                named.pictures == self.pictures
                    && named.video == self.video
                    && named.audio == self.audio
            })
            .unwrap_or(Preset::Custom)
    }
}
