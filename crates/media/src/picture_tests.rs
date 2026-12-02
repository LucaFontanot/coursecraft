#![allow(clippy::unwrap_used, clippy::expect_used)]

use craft_image_codecs::web::{GifFrame, encode_gif_animated};
use craft_image_codecs::{ChannelLayout, DecodeOptions, EncodeOptions, Format, Image};

use super::*;

/// A noisy, photo-like RGB picture, so lossy encoders have something to throw away.
fn noisy_rgb(w: u32, h: u32) -> Vec<u8> {
    let mut seed: u32 = 0x1234_5678;
    let mut out = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 26) as u8;
            out.extend_from_slice(&[
                (x as u8).wrapping_add(noise),
                (y as u8).wrapping_add(noise),
                ((x + y) as u8) ^ noise,
            ]);
        }
    }
    out
}

/// A noisy JPEG; `exif` (a TIFF-structured block) goes in an APP1 segment right after SOI.
fn jpeg(w: u32, h: u32, quality: u8, exif: Option<Vec<u8>>) -> Vec<u8> {
    let image = Image::from_u8(w, h, ChannelLayout::Rgb, noisy_rgb(w, h)).unwrap();
    let opts = EncodeOptions {
        jpeg_quality: quality,
        ..EncodeOptions::default()
    };
    let mut out = craft_image_codecs::encode(&image, Format::Jpeg, &opts).unwrap();
    if let Some(exif) = exif {
        let mut app1 = vec![0xFF, 0xE1];
        app1.extend_from_slice(&u16::try_from(exif.len() + 8).unwrap().to_be_bytes());
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(&exif);
        out.splice(2..2, app1);
    }
    out
}

fn png_rgb(w: u32, h: u32) -> Vec<u8> {
    let image = Image::from_u8(w, h, ChannelLayout::Rgb, noisy_rgb(w, h)).unwrap();
    craft_image_codecs::encode(&image, Format::Png, &EncodeOptions::default()).unwrap()
}

/// A translucent gradient: half the pixels at alpha 128.
fn png_rgba_translucent(w: u32, h: u32) -> Vec<u8> {
    let rgb = noisy_rgb(w, h);
    let rgba: Vec<u8> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .enumerate()
        .flat_map(|(i, p)| [p[0], p[1], p[2], if i % 2 == 0 { 128 } else { 255 }])
        .collect();
    let image = Image::from_u8(w, h, ChannelLayout::Rgba, rgba).unwrap();
    craft_image_codecs::encode(&image, Format::Png, &EncodeOptions::default()).unwrap()
}

/// A little-endian EXIF block holding only Orientation = `orientation`.
fn exif_orientation(orientation: u16) -> Vec<u8> {
    let mut e = b"II*\0".to_vec();
    e.extend_from_slice(&8u32.to_le_bytes()); // IFD0 offset
    e.extend_from_slice(&1u16.to_le_bytes()); // one entry
    e.extend_from_slice(&0x0112u16.to_le_bytes()); // Orientation
    e.extend_from_slice(&3u16.to_le_bytes()); // SHORT
    e.extend_from_slice(&1u32.to_le_bytes()); // count
    e.extend_from_slice(&orientation.to_le_bytes());
    e.extend_from_slice(&[0, 0]);
    e.extend_from_slice(&0u32.to_le_bytes()); // no next IFD
    e
}

fn decoded_size(bytes: &[u8]) -> (u32, u32) {
    let opts = DecodeOptions {
        keep_orientation: true,
        ..DecodeOptions::default()
    };
    craft_image_codecs::decode_with(bytes, &opts)
        .unwrap()
        .dimensions()
}

#[test]
fn jpeg_quality_shrinks_large_photo() {
    let original = jpeg(400, 300, 100, None);
    let out = reencode_picture(&original, PictureTarget::Jpeg, 60, None).expect("re-encoded");
    assert_eq!(out.ext, "jpg");
    assert!(out.bytes.len() < original.len());
    assert_eq!(craft_image_codecs::detect(&out.bytes), Some(Format::Jpeg));
    assert_eq!(decoded_size(&out.bytes), (400, 300));
    // Quality is clamped to 10..=100: 0 still produces a picture.
    let low = reencode_picture(&original, PictureTarget::Jpeg, 0, None).expect("clamped");
    assert_eq!(decoded_size(&low.bytes), (400, 300));
}

#[test]
fn resizes_to_longest_side() {
    let original = jpeg(400, 200, 95, None);
    let out = reencode_picture(&original, PictureTarget::Jpeg, 90, Some(100)).expect("resized");
    assert_eq!(decoded_size(&out.bytes), (100, 50));
    let tall = jpeg(150, 300, 95, None);
    let out = reencode_picture(&tall, PictureTarget::Jpeg, 90, Some(120)).expect("resized");
    assert_eq!(decoded_size(&out.bytes), (60, 120));
    // Never upscaled.
    let out = reencode_picture(&original, PictureTarget::Jpeg, 50, Some(4000)).expect("smaller");
    assert_eq!(decoded_size(&out.bytes), (400, 200));
}

#[test]
fn alpha_picture_never_becomes_jpeg() {
    let original = png_rgba_translucent(200, 200);
    let out = reencode_picture(&original, PictureTarget::Jpeg, 70, None).expect("re-encoded");
    assert_eq!(out.ext, "webp");
    assert_eq!(craft_image_codecs::detect(&out.bytes), Some(Format::WebP));
    let back = craft_image_codecs::decode(&out.bytes).unwrap();
    assert!(back.has_translucency(), "transparency kept");
}

#[test]
fn larger_result_keeps_original() {
    // A tiny low-quality JPEG re-encoded at 100 only grows.
    let low = jpeg(64, 64, 20, None);
    assert!(reencode_picture(&low, PictureTarget::Jpeg, 100, None).is_none());
    // A flat PNG is already tiny; JPEG cannot beat it.
    let flat = Image::from_u8(64, 64, ChannelLayout::Rgb, vec![200; 64 * 64 * 3]).unwrap();
    let flat = craft_image_codecs::encode(&flat, Format::Png, &EncodeOptions::default()).unwrap();
    assert!(reencode_picture(&flat, PictureTarget::Jpeg, 100, None).is_none());
}

#[test]
fn undecodable_media_ships_as_is() {
    assert!(reencode_picture(b"", PictureTarget::Jpeg, 80, None).is_none());
    assert!(reencode_picture(b"not a picture", PictureTarget::Jpeg, 80, None).is_none());
    assert!(reencode_picture(&[0xFF, 0xD8, 0xFF], PictureTarget::Jpeg, 80, None).is_none());
    let png = png_rgb(64, 64);
    assert!(reencode_picture(&png[..40], PictureTarget::Webp, 80, None).is_none());
    let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"10\" height=\"10\"/>";
    assert!(reencode_picture(svg, PictureTarget::Jpeg, 80, None).is_none());
}

#[test]
fn exif_orientation_applied() {
    // Stored 80 × 40, EXIF says rotate 90° clockwise: upright it is 40 × 80.
    let original = jpeg(80, 40, 100, Some(exif_orientation(6)));
    assert_eq!(decoded_size(&original), (80, 40));
    assert_eq!(craft_image_codecs::probe_size(&original).unwrap(), (40, 80));
    let out = reencode_picture(&original, PictureTarget::Jpeg, 50, None).expect("re-encoded");
    // Read without applying any orientation: the pixels themselves are upright.
    assert_eq!(decoded_size(&out.bytes), (40, 80));
    assert!(
        craft_image_codecs::raw_exif(&out.bytes)
            .is_none_or(|e| { craft_image_codecs::exif_orientation(&e) == 1 })
    );
}

#[test]
fn keep_target_with_resize_keeps_format() {
    let png = png_rgb(300, 150);
    let out = reencode_picture(&png, PictureTarget::Keep, 80, Some(100)).expect("resized png");
    assert_eq!(out.ext, "png");
    assert_eq!(craft_image_codecs::detect(&out.bytes), Some(Format::Png));
    assert_eq!(decoded_size(&out.bytes), (100, 50));

    let photo = jpeg(300, 150, 95, None);
    let out = reencode_picture(&photo, PictureTarget::Keep, 80, Some(100)).expect("resized jpeg");
    assert_eq!(out.ext, "jpg");
    assert_eq!(decoded_size(&out.bytes), (100, 50));
}

#[test]
fn animated_gif_ships_as_is() {
    let frames: Vec<GifFrame> = (0..2u8)
        .map(|i| GifFrame {
            indices: vec![i; 64 * 64],
            palette: vec![[255, 0, 0], [0, 0, 255]],
            transparent: None,
            delay_cs: 10,
        })
        .collect();
    let gif = encode_gif_animated(64, 64, &frames, true).unwrap();
    for target in [
        PictureTarget::Keep,
        PictureTarget::Jpeg,
        PictureTarget::Webp,
        PictureTarget::Png,
    ] {
        assert!(reencode_picture(&gif, target, 50, Some(16)).is_none());
    }
}

#[test]
fn resize_rgba_averages_and_keeps_transparent_colour_out() {
    // 2×1: opaque red next to fully transparent green, down to 1×1.
    let px = [255, 0, 0, 255, 0, 255, 0, 0];
    let out = resize_rgba(&px, 2, 1, 1, 1).unwrap();
    assert_eq!(&out[..3], &[255, 0, 0], "no green bleeds in");
    assert!((126..=129).contains(&out[3]));
    // A flat picture stays flat at any scale.
    let flat = vec![7u8; 10 * 6 * 4];
    let out = resize_rgba(&flat, 10, 6, 3, 2).unwrap();
    assert!(out.iter().all(|&v| v == 7));
    let up = resize_rgba(&flat, 10, 6, 20, 12).unwrap();
    assert!(up.iter().all(|&v| v == 7));
    // Hostile sizes never panic.
    assert!(resize_rgba(&flat, 0, 6, 3, 2).is_none());
    assert!(resize_rgba(&flat, 10, 6, 0, 2).is_none());
    assert!(resize_rgba(&flat[..5], 10, 6, 3, 2).is_none());
    assert!(resize_rgba(&flat, 10, 6, u32::MAX, u32::MAX).is_none());
}

#[test]
fn shrink_to_limits_scales_a_too_wide_picture_into_the_side_limit() {
    let (w, h) = (9000u32, 12u32);
    let png = crate::encode_png_rgba(w, h, &vec![200u8; (w * h * 4) as usize]).unwrap();
    let shrunk = shrink_to_limits(&png, &crate::Limits::default()).unwrap();
    assert_eq!(shrunk.from, (9000, 12));
    assert_eq!(shrunk.to.0, 8192);
    assert_eq!(shrunk.picture.ext, "png");
    let decoded = crate::decode_image(&shrunk.picture.bytes, &crate::Limits::default()).unwrap();
    assert_eq!((decoded.width, decoded.height), shrunk.to);
}

#[test]
fn shrink_to_limits_keeps_the_pixel_budget() {
    let limits = crate::Limits {
        max_width: 8192,
        max_height: 8192,
        max_decoded_bytes: 100 * 100 * 4,
    };
    let (w, h) = (300u32, 200u32);
    let png = crate::encode_png_rgba(w, h, &vec![9u8; (w * h * 4) as usize]).unwrap();
    let shrunk = shrink_to_limits(&png, &limits).unwrap();
    let (nw, nh) = shrunk.to;
    assert!(u64::from(nw) * u64::from(nh) <= 10_000, "{nw}x{nh}");
    assert!(crate::decode_image(&shrunk.picture.bytes, &limits).is_ok());
}

#[test]
fn shrink_to_limits_leaves_a_picture_that_fits() {
    let png = crate::encode_png_rgba(4, 4, &[1u8; 64]).unwrap();
    assert!(shrink_to_limits(&png, &crate::Limits::default()).is_none());
}

#[test]
fn fit_to_limits_enforces_budget_on_extreme_aspect_ratios() {
    let limits = crate::Limits {
        max_width: 8192,
        max_height: 8192,
        max_decoded_bytes: 4000 * 4,
    };
    let (w, h) = fit_to_limits(8000, 1, &limits);
    assert!(u64::from(w) * u64::from(h) <= 4000, "{w}x{h}");
    assert_eq!((w, h), (4000, 1));

    let (w2, h2) = fit_to_limits(1, 8000, &limits);
    assert!(u64::from(w2) * u64::from(h2) <= 4000, "{w2}x{h2}");
    assert_eq!((w2, h2), (1, 4000));
}

#[test]
fn resize_rgba_handles_vertical_first_path() {
    // sw=10, sh=100, dw=8, dh=10 => vert_first (10*10=100) < horiz_first (8*100=800)
    let (sw, sh, dw, dh) = (10usize, 100usize, 8usize, 10usize);
    let mut src = Vec::with_capacity(sw * sh * 4);
    for y in 0..sh {
        for x in 0..sw {
            let px: [u8; 4] = match (x < sw / 2, y < sh / 2) {
                (true, true) => [255, 0, 0, 255],
                (false, true) => [0, 255, 0, 255],
                (true, false) => [0, 0, 255, 255],
                (false, false) => [255, 255, 0, 255],
            };
            src.extend_from_slice(&px);
        }
    }
    let out = resize_rgba(&src, sw as u32, sh as u32, dw as u32, dh as u32).unwrap();
    assert_eq!(out.len(), dw * dh * 4);
    let pixel = |x: usize, y: usize| -> &[u8] {
        let off = (y * dw + x) * 4;
        &out[off..off + 4]
    };
    assert_eq!(pixel(0, 0), [255, 0, 0, 255], "top-left stays red");
    assert_eq!(pixel(dw - 1, 0), [0, 255, 0, 255], "top-right stays green");
    assert_eq!(pixel(0, dh - 1), [0, 0, 255, 255], "bottom-left stays blue");
    assert_eq!(
        pixel(dw - 1, dh - 1),
        [255, 255, 0, 255],
        "bottom-right stays yellow"
    );
}
