//! Animated GIF and WebP decoding (L2).
//!
//! Frames are decoded up front behind hard caps so a hostile file cannot pin
//! memory. Timing is normalised to what browsers do: a zero or tiny delay is
//! treated as 100 ms, and every other delay is clamped to 20..=10000 ms.

use craft_image_codecs::{CodecError, DecodeOptions};

use crate::{Limits, MediaError, PictureFormat, Rgba8Image, checked_size, sniff_picture_format};

/// Largest number of frames accepted in one animation.
pub const MAX_ANIMATION_FRAMES: usize = 300;

/// Largest total decoded animation size accepted, in bytes (256 MiB).
pub const MAX_ANIMATION_BYTES: u64 = 256 * 1024 * 1024;

/// Smallest frame delay kept, in milliseconds.
pub const MIN_FRAME_DELAY_MS: u32 = 20;

/// Largest frame delay kept, in milliseconds.
pub const MAX_FRAME_DELAY_MS: u32 = 10_000;

/// Delay used for 0 ms and other tiny delays, matching browsers (100 ms).
pub const TINY_FRAME_DELAY_MS: u32 = 100;

/// One decoded animation frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnimationFrame {
    /// Delay before the next frame, in milliseconds.
    pub delay_ms: u32,
    /// Full-canvas frame pixels.
    pub image: Rgba8Image,
}

/// A decoded looping animation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Animation {
    /// Frame width in pixels.
    pub width: u32,
    /// Frame height in pixels.
    pub height: u32,
    /// Frames in playback order; never empty.
    pub frames: Vec<AnimationFrame>,
}

impl Animation {
    /// Total loop duration in milliseconds.
    #[must_use]
    pub fn total_duration_ms(&self) -> u64 {
        self.frames.iter().fold(0u64, |sum, frame| {
            sum.saturating_add(u64::from(frame.delay_ms))
        })
    }

    /// Index of the frame shown `elapsed_ms` after the animation started.
    ///
    /// Always loops. Returns 0 for an empty frame list (which decoding never
    /// produces) and for a zero-duration animation.
    #[must_use]
    pub fn frame_index_at(&self, elapsed_ms: u64) -> usize {
        if self.frames.is_empty() {
            return 0;
        }
        let total = self.total_duration_ms();
        if total == 0 {
            return 0;
        }
        let position = elapsed_ms % total;
        let mut end = 0u64;
        for (index, frame) in self.frames.iter().enumerate() {
            end = end.saturating_add(u64::from(frame.delay_ms));
            if position < end {
                return index;
            }
        }
        self.frames.len().saturating_sub(1)
    }

    /// Milliseconds from `elapsed_ms` until the next frame is due.
    #[must_use]
    pub fn ms_until_next_frame(&self, elapsed_ms: u64) -> u32 {
        if self.frames.is_empty() {
            return TINY_FRAME_DELAY_MS;
        }
        let total = self.total_duration_ms();
        if total == 0 {
            return TINY_FRAME_DELAY_MS;
        }
        let position = elapsed_ms % total;
        let mut end = 0u64;
        for frame in &self.frames {
            end = end.saturating_add(u64::from(frame.delay_ms));
            if position < end {
                let remaining = end.saturating_sub(position);
                return u32::try_from(remaining)
                    .unwrap_or(MAX_FRAME_DELAY_MS)
                    .max(1);
            }
        }
        1
    }
}

/// Normalise a GIF/WebP frame delay.
#[must_use]
pub fn clamp_frame_delay_ms(delay_ms: u32) -> u32 {
    if delay_ms <= 10 {
        TINY_FRAME_DELAY_MS
    } else {
        delay_ms.clamp(MIN_FRAME_DELAY_MS, MAX_FRAME_DELAY_MS)
    }
}

/// Decode an animated GIF or WebP into frames.
///
/// Returns `Ok(None)` for a still image (PNG, JPEG, a single-frame GIF/WebP).
/// The whole animation is decoded up front so the playback timing never blocks.
///
/// # Errors
/// Returns [`MediaError`] for unsupported/corrupt input, or when the frame,
/// per-frame size or total decoded size cap is exceeded.
pub fn decode_animation(bytes: &[u8], limits: &Limits) -> Result<Option<Animation>, MediaError> {
    let Some(format) = sniff_picture_format(bytes) else {
        return Err(MediaError::Unsupported);
    };
    if matches!(format, PictureFormat::Png | PictureFormat::Jpeg) {
        // Any other accepted image type is a still picture.
        return Ok(None);
    }

    // Validate the canvas before the decoder allocates a frame.
    // `max_alloc` below is a cumulative budget: craft-image-codecs refuses the
    // next frame once frame size × frames decoded would pass it, so all frames
    // together stay within MAX_ANIMATION_BYTES during decoding. The frame-count
    // check after decoding is policy, not the memory bound.
    let (width, height) = checked_size(bytes, limits)?;
    let opts = DecodeOptions {
        limits: craft_image_codecs::Limits::new(
            limits.max_width,
            limits.max_height,
            limits.max_decoded_bytes / 4,
            MAX_ANIMATION_BYTES,
        ),
        keep_orientation: false,
    };
    let decoded = if format == PictureFormat::Gif {
        craft_image_codecs::decode_gif_frames(bytes, &opts)
    } else {
        craft_image_codecs::decode_webp_frames(bytes, &opts)
    };
    let decoded = decoded.map_err(|e| match e {
        CodecError::LimitExceeded(_) => MediaError::AnimationTooLarge {
            frames: 0,
            bytes: MAX_ANIMATION_BYTES.saturating_add(1),
        },
        other => MediaError::from_codec(other, width, height),
    })?;
    if decoded.len() > MAX_ANIMATION_FRAMES {
        return Err(MediaError::AnimationTooLarge {
            frames: decoded.len(),
            bytes: 0,
        });
    }
    if decoded.len() <= 1 {
        return Ok(None);
    }

    let mut frames: Vec<AnimationFrame> = Vec::with_capacity(decoded.len());
    let mut total_bytes = 0u64;
    for frame in decoded {
        let (frame_w, frame_h) = frame.image.dimensions();
        if frame_w == 0 || frame_h == 0 {
            return Err(MediaError::Corrupt(
                "animation frame has zero size".to_string(),
            ));
        }
        if (frame_w, frame_h) != (width, height) {
            return Err(MediaError::Corrupt(
                "animation frames have inconsistent sizes".to_string(),
            ));
        }
        let Some(frame_bytes) = u64::from(frame_w)
            .checked_mul(u64::from(frame_h))
            .and_then(|pixels| pixels.checked_mul(4))
        else {
            return Err(MediaError::TooLarge { width, height });
        };
        total_bytes = total_bytes.saturating_add(frame_bytes);
        if total_bytes > MAX_ANIMATION_BYTES || frame_bytes > limits.max_decoded_bytes {
            return Err(MediaError::AnimationTooLarge {
                frames: frames.len().saturating_add(1),
                bytes: total_bytes,
            });
        }
        let pixels = frame
            .image
            .into_rgba8(&limits.codec())
            .map_err(|e| MediaError::from_codec(e, width, height))?;
        frames.push(AnimationFrame {
            delay_ms: clamp_frame_delay_ms(frame.delay_ms),
            image: Rgba8Image {
                width: frame_w,
                height: frame_h,
                pixels,
            },
        });
    }

    Ok(Some(Animation {
        width,
        height,
        frames,
    }))
}
