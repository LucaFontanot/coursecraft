//! Measures how much a drawn slide differs from a reference picture of the same slide. Used by
//! the import fidelity checks: the PowerPoint test deck and `cargo xtask story-fidelity`.

use crate::offscreen::RgbaImage;

/// A block differs clearly when its strongest colour channel is this far off on average
/// (`0..=255`), after the blur. Other font smoothing stays well below it.
const CLEAR_DIFFERENCE: f64 = 24.0;
/// Picture width at which the blur reaches one pixel; larger pictures scale it up.
const UNIT_WIDTH: usize = 640;
/// Side of a compared block, in units of the blur's reach.
const BLOCK_UNITS: usize = 8;

/// How one picture differs from another of the same size. See [`compare`].
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    /// Mean difference per colour channel after a light blur, `0..=1`.
    pub mean: f64,
    /// Share of the blocks that differ clearly, `0..=1`.
    pub changed: f64,
    /// The strongest channel's difference of each pixel after the blur, row by row.
    pub strength: Vec<u8>,
}

impl Difference {
    /// One number to sort and compare by: `0` is the same picture, `1` a wholly different one.
    #[must_use]
    pub fn score(&self) -> f64 {
        f64::midpoint(self.mean, self.changed)
    }
}

/// The picture's size, when it has pixels and its buffer holds all of them.
fn checked_size(img: &RgbaImage) -> Option<(usize, usize)> {
    let (w, h) = (img.width as usize, img.height as usize);
    let len = w.checked_mul(h)?.checked_mul(4)?;
    (len > 0 && img.pixels.len() == len).then_some((w, h))
}

/// Both pictures' size, when they are sound and equally large.
fn common_size(a: &RgbaImage, b: &RgbaImage) -> Option<(usize, usize)> {
    let size = checked_size(a)?;
    (checked_size(b)? == size).then_some(size)
}

/// Bilinearly resize an RGBA image to `dst_w` x `dst_h`. `None` when either size is empty, or
/// the pixels do not fit the size the image states.
#[must_use]
pub fn resize_rgba(src: &RgbaImage, dst_w: u32, dst_h: u32) -> Option<RgbaImage> {
    let (src_w, src_h) = checked_size(src)?;
    if src.width == dst_w && src.height == dst_h {
        return Some(src.clone());
    }
    let (out_w, out_h) = (dst_w as usize, dst_h as usize);
    let len = out_w.checked_mul(out_h)?.checked_mul(4)?;
    if len == 0 {
        return None;
    }
    let mut out = vec![0u8; len];
    let x_scale = f64::from(src.width) / f64::from(dst_w);
    let y_scale = f64::from(src.height) / f64::from(dst_h);

    for dy in 0..out_h {
        let sy = ((dy as f64 + 0.5) * y_scale - 0.5).clamp(0.0, (src_h - 1) as f64);
        let y0 = sy.floor() as usize;
        let y1 = (y0 + 1).min(src_h - 1);
        let fy = sy - y0 as f64;

        for dx in 0..out_w {
            let sx = ((dx as f64 + 0.5) * x_scale - 0.5).clamp(0.0, (src_w - 1) as f64);
            let x0 = sx.floor() as usize;
            let x1 = (x0 + 1).min(src_w - 1);
            let fx = sx - x0 as f64;

            let dst_idx = (dy * out_w + dx) * 4;
            for c in 0..4 {
                let p00 = f64::from(src.pixels[(y0 * src_w + x0) * 4 + c]);
                let p10 = f64::from(src.pixels[(y0 * src_w + x1) * 4 + c]);
                let p01 = f64::from(src.pixels[(y1 * src_w + x0) * 4 + c]);
                let p11 = f64::from(src.pixels[(y1 * src_w + x1) * 4 + c]);
                let top = p00 * (1.0 - fx) + p10 * fx;
                let bot = p01 * (1.0 - fx) + p11 * fx;
                let val = top * (1.0 - fy) + bot * fy;
                out[dst_idx + c] = val.round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    Some(RgbaImage {
        width: dst_w,
        height: dst_h,
        pixels: out,
    })
}

/// Similarity in `0.0..=1.0` (1.0 = identical), from the mean absolute difference per RGB
/// channel. `None` when the pictures are not equally large.
#[must_use]
pub fn rgb_similarity(a: &RgbaImage, b: &RgbaImage) -> Option<f64> {
    let (w, h) = common_size(a, b)?;
    let mut sum_abs_diff: u64 = 0;
    for i in 0..w * h {
        let base = i * 4;
        for c in 0..3 {
            sum_abs_diff += u64::from(a.pixels[base + c].abs_diff(b.pixels[base + c]));
        }
    }
    let max_diff = ((w * h) as f64) * 3.0 * 255.0;
    Some(1.0 - (sum_abs_diff as f64 / max_diff))
}

/// Compare two pictures so that font smoothing hardly counts and a missing or moved object
/// does: both are blurred lightly, then judged by the mean difference and by the share of
/// small blocks that differ clearly. `None` when the pictures are not equally large.
///
/// The blur and the blocks grow with the picture, so one slide scores alike at any size.
#[must_use]
pub fn compare(a: &RgbaImage, b: &RgbaImage) -> Option<Difference> {
    let (w, h) = common_size(a, b)?;
    let reach = ((w + UNIT_WIDTH / 2) / UNIT_WIDTH).max(1);
    let window = ((2 * reach + 1) * (2 * reach + 1)) as f64;
    let mut strength = vec![0u8; w * h];
    let mut total = 0.0;
    for c in 0..3 {
        // Blurring the difference equals the difference of the blurred pictures.
        let diff: Vec<i32> = (0..w * h)
            .map(|i| i32::from(a.pixels[i * 4 + c]) - i32::from(b.pixels[i * 4 + c]))
            .collect();
        for (sum, strongest) in box_sums(&diff, w, h, reach).iter().zip(&mut strength) {
            let value = f64::from(sum.unsigned_abs()) / window;
            total += value;
            *strongest = (*strongest).max(value.round().clamp(0.0, 255.0) as u8);
        }
    }
    let mean = total / ((w * h) as f64 * 3.0 * 255.0);
    let changed = changed_share(&strength, w, h, reach * BLOCK_UNITS);
    Some(Difference {
        mean,
        changed,
        strength,
    })
}

/// Share of the `block`-sized squares whose mean strength is a clear difference.
fn changed_share(strength: &[u8], w: usize, h: usize, block: usize) -> f64 {
    let (mut blocks, mut changed) = (0u64, 0u64);
    for top in (0..h).step_by(block) {
        for left in (0..w).step_by(block) {
            let (bottom, right) = ((top + block).min(h), (left + block).min(w));
            let sum: u64 = (top..bottom)
                .flat_map(|y| &strength[y * w + left..y * w + right])
                .map(|v| u64::from(*v))
                .sum();
            let pixels = ((bottom - top) * (right - left)) as f64;
            blocks += 1;
            changed += u64::from(sum as f64 / pixels > CLEAR_DIFFERENCE);
        }
    }
    changed as f64 / blocks.max(1) as f64
}

/// For each pixel the sum of the square reaching `reach` pixels around it; the edge pixels
/// repeat outside the picture.
fn box_sums(values: &[i32], w: usize, h: usize, reach: usize) -> Vec<i32> {
    let mut rows = vec![0i32; values.len()];
    for y in 0..h {
        running_sums(values, &mut rows, (y * w, 1, w), reach);
    }
    let mut out = vec![0i32; values.len()];
    for x in 0..w {
        running_sums(&rows, &mut out, (x, w, h), reach);
    }
    out
}

/// [`box_sums`] along one line, given as its first index, the step between its values and
/// how many it has.
fn running_sums(
    src: &[i32],
    dst: &mut [i32],
    (first, step, len): (usize, usize, usize),
    reach: usize,
) {
    let at = |i: usize| src[first + i.min(len - 1) * step];
    // The window around the first value: its left half repeats that value.
    let mut sum = at(0) * reach as i32 + (0..=reach).map(at).sum::<i32>();
    for i in 0..len {
        dst[first + i * step] = sum;
        sum += at(i + reach + 1) - at(i.saturating_sub(reach));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: usize = 320;
    const H: usize = 180;

    /// A white picture with a blue box, and lines of thin upright strokes that stand in for
    /// small text. `shift` and `ink` change the strokes' smoothing, as another font renderer does.
    fn picture(card: Option<(usize, usize)>, strokes: Option<(f64, f64)>) -> RgbaImage {
        let mut pixels = vec![255u8; W * H * 4];
        if let Some((left, top)) = card {
            for y in top..top + 30 {
                for x in left..left + 40 {
                    pixels[(y * W + x) * 4..][..3].copy_from_slice(&[30, 90, 200]);
                }
            }
        }
        if let Some((shift, ink)) = strokes {
            for stroke in 0..30u8 {
                let left = 150.0 + f64::from(stroke) * 4.0 + shift;
                let right = left + 1.5;
                for x in left as usize..right as usize + 2 {
                    let cover = (right.min(x as f64 + 1.0) - left.max(x as f64)).max(0.0) * ink;
                    let grey = 255 - (cover * 235.0) as u8;
                    for y in (0..4).flat_map(|line| 40 + line * 16..50 + line * 16) {
                        let pixel = &mut pixels[(y * W + x) * 4..][..3];
                        let dark = pixel[0].min(grey);
                        pixel.fill(dark);
                    }
                }
            }
        }
        RgbaImage {
            width: W as u32,
            height: H as u32,
            pixels,
        }
    }

    fn score(a: &RgbaImage, b: &RgbaImage) -> f64 {
        compare(a, b).expect("same size").score()
    }

    #[test]
    fn the_same_picture_scores_zero() {
        let a = picture(Some((40, 40)), Some((0.0, 1.0)));
        let same = compare(&a, &a).expect("same size");
        assert_eq!((same.mean, same.changed, same.score()), (0.0, 0.0, 0.0));
        assert!(same.strength.iter().all(|v| *v == 0));
        assert_eq!(rgb_similarity(&a, &a), Some(1.0));
    }

    #[test]
    fn a_moved_or_missing_object_scores_clearly_worse_than_other_font_smoothing() {
        let card = Some((40, 40));
        let a = picture(card, Some((0.0, 1.0)));
        let smoothing = score(&a, &picture(card, Some((0.4, 1.0))))
            .max(score(&a, &picture(card, Some((0.2, 0.85)))));
        assert!(smoothing > 0.0);
        for (what, other) in [
            ("moved", picture(Some((52, 46)), Some((0.0, 1.0)))),
            ("missing", picture(None, Some((0.0, 1.0)))),
            ("missing text", picture(card, None)),
        ] {
            let got = score(&a, &other);
            assert!(
                got > smoothing * 3.0,
                "{what}: {got} against smoothing {smoothing}"
            );
        }
    }

    #[test]
    fn a_wholly_different_picture_scores_one() {
        let flat = |v: u8| RgbaImage {
            width: 50,
            height: 30,
            pixels: vec![v; 50 * 30 * 4],
        };
        assert!((score(&flat(0), &flat(255)) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_slide_scores_alike_at_twice_the_size() {
        let (a, b) = (picture(Some((40, 40)), None), picture(None, None));
        let grow = |img: &RgbaImage, by: u32| {
            resize_rgba(img, W as u32 * by, H as u32 * by).expect("resized")
        };
        let small = score(&grow(&a, 2), &grow(&b, 2));
        let large = score(&grow(&a, 4), &grow(&b, 4));
        assert!((small - large).abs() < 0.003, "{small} and {large}");
    }

    #[test]
    fn unequal_empty_and_damaged_pictures_are_refused() {
        let a = picture(None, None);
        let small = resize_rgba(&a, 10, 10).expect("resized");
        assert_eq!(
            (small.width, small.height, small.pixels.len()),
            (10, 10, 400)
        );
        assert_eq!(compare(&a, &small), None);
        assert_eq!(rgb_similarity(&a, &small), None);
        assert_eq!(resize_rgba(&a, 0, 10), None);
        let damaged = RgbaImage {
            width: u32::MAX,
            height: u32::MAX,
            pixels: vec![0; 4],
        };
        assert_eq!(compare(&damaged, &damaged), None);
        assert_eq!(resize_rgba(&damaged, 10, 10), None);
        let empty = RgbaImage {
            width: 0,
            height: 0,
            pixels: Vec::new(),
        };
        assert_eq!(compare(&empty, &empty), None);
    }
}
