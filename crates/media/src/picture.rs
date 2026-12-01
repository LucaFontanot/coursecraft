//! Picture resizing and re-encoding (L2) on `craft-image-codecs`.
//!
//! Publish uses [`reencode_picture`] to ship lighter pictures: decode (bounded), turn upright
//! from the EXIF orientation, scale down to a longest side, encode. Anything it cannot improve
//! returns `None`, and the original bytes ship as they are.

use craft_image_codecs::{
    ChannelLayout, DecodeOptions, EncodeOptions, Format, Image, JpegFormat, Limits as CodecLimits,
};

/// Largest picture, in pixels, [`reencode_picture`] decodes; larger ones ship as they are.
pub const MAX_REENCODE_PIXELS: u64 = 40_000_000;

/// Largest side, in pixels, [`reencode_picture`] decodes.
const MAX_REENCODE_SIDE: u32 = 1 << 16;

/// Largest output buffer [`resize_rgba`] allocates, in bytes (1 GiB).
const MAX_RESIZE_BYTES: u64 = 1 << 30;

/// Lowest quality [`reencode_picture`] encodes at.
pub const MIN_REENCODE_QUALITY: u8 = 10;

/// The format [`reencode_picture`] writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PictureTarget {
    /// The source's own format (JPEG, PNG or WebP).
    Keep,
    /// JPEG; a picture with transparency becomes lossy WebP instead.
    Jpeg,
    /// Lossy WebP, keeping transparency.
    Webp,
    /// PNG (lossless; quality is ignored).
    Png,
}

/// A re-encoded picture and the file extension its format uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReencodedPicture {
    /// The encoded file.
    pub bytes: Vec<u8>,
    /// `"jpg"`, `"png"` or `"webp"`.
    pub ext: &'static str,
}

/// The size that fits `width` × `height` inside `max_w` × `max_h`, keeping the aspect ratio
/// (each side rounded, at least 1).
#[must_use]
pub fn fit_within(width: u32, height: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if width == 0 || height == 0 {
        return (width.max(1), height.max(1));
    }
    let ratio = (f64::from(max_w) / f64::from(width)).min(f64::from(max_h) / f64::from(height));
    let side = |v: u32| -> u32 {
        let scaled = (f64::from(v) * ratio).round();
        if scaled.is_finite() && scaled >= 1.0 {
            // In range: `scaled` is at most `max_w`/`max_h`, both u32.
            scaled.min(f64::from(u32::MAX)) as u32
        } else {
            1
        }
    };
    (side(width), side(height))
}

/// Resample 8-bit unmultiplied RGBA pixels from `w` × `h` to `nw` × `nh` with a triangle
/// (bilinear) filter widened to the scale factor, so a downscale averages every source pixel
/// it covers. Colour is filtered premultiplied by alpha, so transparent pixels never bleed
/// their colour into opaque edges.
///
/// `None` when a size is zero, `rgba` is not `w * h * 4` bytes, or the output would exceed
/// 1 GiB.
#[must_use]
pub fn resize_rgba(rgba: &[u8], w: u32, h: u32, nw: u32, nh: u32) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || nw == 0 || nh == 0 {
        return None;
    }
    let (sw, sh, dw, dh) = (
        usize::try_from(w).ok()?,
        usize::try_from(h).ok()?,
        usize::try_from(nw).ok()?,
        usize::try_from(nh).ok()?,
    );
    if rgba.len() != sw.checked_mul(sh)?.checked_mul(4)? {
        return None;
    }
    let out_bytes = u64::from(nw).checked_mul(u64::from(nh))?.checked_mul(4)?;
    let mid_bytes = u64::from(nw).checked_mul(u64::from(h))?.checked_mul(16)?;
    if out_bytes > MAX_RESIZE_BYTES || mid_bytes > MAX_RESIZE_BYTES.saturating_mul(4) {
        return None;
    }
    if (w, h) == (nw, nh) {
        return Some(rgba.to_vec());
    }

    let xs = weights(sw, dw);
    let ys = weights(sh, dh);

    // Horizontal pass: premultiplied f32, `dw` × `sh`.
    let mut mid = vec![0f32; dw.checked_mul(sh)?.checked_mul(4)?];
    for y in 0..sh {
        let row = rgba.get(y * sw * 4..(y + 1) * sw * 4)?;
        for (x, tap) in xs.iter().enumerate() {
            let mut acc = [0f32; 4];
            for (k, &wt) in tap.weights.iter().enumerate() {
                let px = row.get((tap.start + k) * 4..(tap.start + k) * 4 + 4)?;
                let a = f32::from(px[3]) / 255.0;
                acc[0] += wt * f32::from(px[0]) * a;
                acc[1] += wt * f32::from(px[1]) * a;
                acc[2] += wt * f32::from(px[2]) * a;
                acc[3] += wt * a;
            }
            let o = (y * dw + x) * 4;
            mid.get_mut(o..o + 4)?.copy_from_slice(&acc);
        }
    }

    // Vertical pass, then un-premultiply.
    let mut out = vec![0u8; dw.checked_mul(dh)?.checked_mul(4)?];
    for (y, tap) in ys.iter().enumerate() {
        for x in 0..dw {
            let mut acc = [0f32; 4];
            for (k, &wt) in tap.weights.iter().enumerate() {
                let o = ((tap.start + k) * dw + x) * 4;
                let px = mid.get(o..o + 4)?;
                for c in 0..4 {
                    acc[c] += wt * px[c];
                }
            }
            let alpha = acc[3].clamp(0.0, 1.0);
            let o = (y * dw + x) * 4;
            let dst = out.get_mut(o..o + 4)?;
            if alpha > 0.0 {
                for c in 0..3 {
                    dst[c] = to_u8(acc[c] / alpha);
                }
            }
            dst[3] = to_u8(alpha * 255.0);
        }
    }
    Some(out)
}

fn to_u8(v: f32) -> u8 {
    // Clamped to 0..=255 first, so the cast is exact.
    v.round().clamp(0.0, 255.0) as u8
}

/// The source pixels one output pixel reads and their normalised weights.
struct Tap {
    start: usize,
    weights: Vec<f32>,
}

fn weights(src: usize, dst: usize) -> Vec<Tap> {
    let scale = src as f64 / dst as f64;
    let support = scale.max(1.0);
    (0..dst)
        .map(|i| {
            let center = (i as f64 + 0.5) * scale;
            let lo = (center - support).floor().max(0.0) as usize;
            let hi = ((center + support).ceil() as usize).min(src);
            let mut ws: Vec<f32> = (lo..hi)
                .map(|j| {
                    let d = ((j as f64 + 0.5 - center) / support).abs();
                    (1.0 - d).max(0.0) as f32
                })
                .collect();
            let sum: f32 = ws.iter().sum();
            if sum > 0.0 {
                ws.iter_mut().for_each(|w| *w /= sum);
                Tap {
                    start: lo,
                    weights: ws,
                }
            } else {
                // Degenerate (never for valid sizes): the nearest pixel.
                let nearest = (center as usize).min(src.saturating_sub(1));
                Tap {
                    start: nearest,
                    weights: vec![1.0],
                }
            }
        })
        .collect()
}

/// Whether a PNG holds an animation (`acTL` before its first `IDAT`).
fn is_apng(bytes: &[u8]) -> bool {
    let mut pos = 8usize;
    while let Some(head) = bytes.get(pos..pos.saturating_add(8)) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        match &head[4..8] {
            b"acTL" => return true,
            b"IDAT" | b"IEND" => return false,
            _ => {}
        }
        pos = match pos.checked_add(12).and_then(|p| p.checked_add(len)) {
            Some(next) => next,
            None => return false,
        };
    }
    false
}

/// Re-encode a picture for publishing: decode it (at most [`MAX_REENCODE_PIXELS`]), turn it
/// upright from its EXIF orientation, scale it down so the longest side is at most `max_side`
/// (never up), and encode it as `target` at `quality` (clamped to 10..=100).
///
/// A picture with any translucent pixel never becomes JPEG: [`PictureTarget::Jpeg`] writes
/// lossy WebP for it. `None`, so the original ships, for GIF, animated PNG or WebP, any other
/// format, a decode or encode error, or a result that is not smaller than `bytes`.
#[must_use]
pub fn reencode_picture(
    bytes: &[u8],
    target: PictureTarget,
    quality: u8,
    max_side: Option<u32>,
) -> Option<ReencodedPicture> {
    let source = craft_image_codecs::detect(bytes)?;
    match source {
        Format::Jpeg => {}
        Format::Png if !is_apng(bytes) => {}
        Format::WebP if !craft_image_codecs::webp_is_animated(bytes) => {}
        _ => return None,
    }
    let quality = quality.clamp(MIN_REENCODE_QUALITY, 100);
    let (pw, ph) = craft_image_codecs::probe_size(bytes).ok()?;
    if pw == 0
        || ph == 0
        || pw > MAX_REENCODE_SIDE
        || ph > MAX_REENCODE_SIDE
        || u64::from(pw).saturating_mul(u64::from(ph)) > MAX_REENCODE_PIXELS
    {
        return None;
    }
    let limits = CodecLimits::new(
        MAX_REENCODE_SIDE,
        MAX_REENCODE_SIDE,
        MAX_REENCODE_PIXELS,
        // Room for a 16-bit RGBA source.
        MAX_REENCODE_PIXELS.saturating_mul(8),
    );
    let opts = DecodeOptions {
        limits,
        keep_orientation: false,
    };
    let decoded = craft_image_codecs::decode_with(bytes, &opts).ok()?;
    let icc = decoded.icc.clone();
    let (mut w, mut h) = decoded.dimensions();
    let mut rgba = decoded.into_rgba8(&limits).ok()?;

    if let Some(max) = max_side.filter(|&m| m > 0)
        && w.max(h) > max
    {
        let (nw, nh) = fit_within(w, h, max, max);
        rgba = resize_rgba(&rgba, w, h, nw, nh)?;
        (w, h) = (nw, nh);
    }

    let translucent = rgba.as_chunks::<4>().0.iter().any(|p| p[3] < 255);
    let (format, ext, lossless_webp) = match target {
        PictureTarget::Keep => match source {
            Format::Jpeg => (Format::Jpeg, "jpg", false),
            Format::Png => (Format::Png, "png", false),
            _ => (
                Format::WebP,
                "webp",
                matches!(
                    craft_image_codecs::webp_encoding(bytes),
                    Some(craft_image_codecs::WebpEncoding::Lossless)
                ),
            ),
        },
        PictureTarget::Jpeg if !translucent => (Format::Jpeg, "jpg", false),
        PictureTarget::Jpeg | PictureTarget::Webp => (Format::WebP, "webp", false),
        PictureTarget::Png => (Format::Png, "png", false),
    };
    // A JPEG source is opaque already; this guards Keep on a translucent JPEG-like decode.
    let (format, ext) = if format == Format::Jpeg && translucent {
        (Format::WebP, "webp")
    } else {
        (format, ext)
    };

    let image = if translucent {
        Image::from_u8(w, h, ChannelLayout::Rgba, rgba).ok()?
    } else {
        let rgb: Vec<u8> = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect();
        Image::from_u8(w, h, ChannelLayout::Rgb, rgb).ok()?
    }
    .with_icc(icc);
    let options = EncodeOptions {
        jpeg_quality: quality,
        jpeg_format: JpegFormat::Optimized,
        webp_lossless: lossless_webp,
        webp_quality: quality,
        embed_icc: true,
        // EXIF (orientation already applied, camera data, GPS) and XMP stay out.
        embed_metadata: false,
        ..EncodeOptions::default()
    };
    let out = craft_image_codecs::encode(&image, format, &options).ok()?;
    (out.len() < bytes.len()).then_some(ReencodedPicture { bytes: out, ext })
}

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;
