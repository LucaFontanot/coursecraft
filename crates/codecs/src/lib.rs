//! CourseCraft codecs: output quality settings and presets, audio decode and re-encode, and
//! package size estimates.
//!
//! Every codec is a pure-Rust craft-libs crate. There is no file access, thread or platform
//! API here, so this crate also builds for `wasm32-unknown-unknown`. Input bytes are hostile:
//! a file that cannot be decoded, or decodes to more than the limits allow, is shipped as it is.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]
#![forbid(unsafe_code)]

pub mod audio;
pub mod estimate;
pub mod settings;

pub use audio::{
    CodecError, Pcm, decode_pcm, decode_pcm_limited, header_duration_ms, reencode_audio,
};
pub use estimate::{EstimateItem, MediaKind, estimate};

pub use settings::{
    AudioCodec, AudioSettings, Channels, MaxSide, OutputQuality, PictureCodec, PictureSettings,
    Preset, VideoCodec, VideoQuality, VideoSettings,
};

#[cfg(test)]
mod tests;

/// A re-encoded file: its bytes and the extension it is written with (lower case, no dot).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Encoded {
    /// The file's bytes.
    pub bytes: Vec<u8>,
    /// The extension, such as `"m4a"`.
    pub ext: &'static str,
}
