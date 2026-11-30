//! Y'CbCr to RGBA8 for decoded pictures, RGBA8 to I420 for the encoder, and RGBA downscaling.
//!
//! The Y'CbCr to RGBA conversion is adapted from DeckCraft's `deckcraft-media`
//! (<https://github.com/storytold/deckcraft>, MIT OR Apache-2.0).

/// Y'CbCr matrix (ISO/IEC 23091-2 MatrixCoefficients).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Matrix {
    Bt601,
    Bt709,
    Bt2020,
}

impl Matrix {
    /// From a `matrix_coefficients` code; unspecified codes pick by picture height (SD is 601).
    pub(crate) fn from_code(code: u8, height: u32) -> Matrix {
        match code {
            1 => Matrix::Bt709,
            5 | 6 => Matrix::Bt601,
            9 | 10 => Matrix::Bt2020,
            _ if height <= 576 => Matrix::Bt601,
            _ => Matrix::Bt709,
        }
    }

    /// (Kr, Kb).
    fn k(self) -> (f32, f32) {
        match self {
            Matrix::Bt601 => (0.299, 0.114),
            Matrix::Bt709 => (0.2126, 0.0722),
            Matrix::Bt2020 => (0.2627, 0.0593),
        }
    }
}

/// Borrowed planes of one picture. Chroma planes are `width >> sx` (rounded up) wide.
pub(crate) struct Planes<'a, T> {
    pub y: &'a [T],
    pub u: &'a [T],
    pub v: &'a [T],
    pub y_stride: usize,
    pub c_stride: usize,
    pub width: usize,
    pub height: usize,
    /// Chroma subsampling shifts (1 = halved).
    pub sx: u32,
    pub sy: u32,
    /// Bits per sample, 8 to 16.
    pub bits: u32,
    /// No chroma: grey.
    pub mono: bool,
}

/// Convert to tightly packed, opaque RGBA8. Short planes read as black (or neutral chroma).
pub(crate) fn to_rgba<T: Copy + Into<u32>>(p: &Planes<T>, m: Matrix, full_range: bool) -> Vec<u8> {
    let bits = p.bits.clamp(8, 16);
    let (kr, kb) = m.k();
    let kg = 1.0 - kr - kb;
    let max = ((1u32 << bits) - 1) as f32;
    let scale = (1u32 << (bits - 8)) as f32;
    // Normalised luma and chroma: Y in 0..1, Cb and Cr in -0.5..0.5.
    let (y_off, y_mul, c_mul) = if full_range {
        (0.0, 1.0 / max, 1.0 / max)
    } else {
        (16.0 * scale, 1.0 / (219.0 * scale), 1.0 / (224.0 * scale))
    };
    let mid = 1u32 << (bits - 1);
    let cr_r = 2.0 * (1.0 - kr);
    let cb_b = 2.0 * (1.0 - kb);
    let cb_g = -2.0 * kb * (1.0 - kb) / kg;
    let cr_g = -2.0 * kr * (1.0 - kr) / kg;
    let px = |v: f32| (v * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
    let mut out = vec![0u8; p.width.saturating_mul(p.height).saturating_mul(4)];
    for (row, line) in out.chunks_exact_mut(p.width.max(1) * 4).enumerate() {
        let yrow = row.saturating_mul(p.y_stride);
        let crow = (row >> p.sy).saturating_mul(p.c_stride);
        for (col, o) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let yv: u32 = p.y.get(yrow + col).copied().map(Into::into).unwrap_or(0);
            let yn = (yv as f32 - y_off) * y_mul;
            let (cb, cr) = if p.mono {
                (0.0, 0.0)
            } else {
                let ci = crow + (col >> p.sx);
                let u: u32 = p.u.get(ci).copied().map(Into::into).unwrap_or(mid);
                let v: u32 = p.v.get(ci).copied().map(Into::into).unwrap_or(mid);
                (
                    (u as f32 - mid as f32) * c_mul,
                    (v as f32 - mid as f32) * c_mul,
                )
            };
            o[0] = px(yn + cr_r * cr);
            o[1] = px(yn + cb_g * cb + cr_g * cr);
            o[2] = px(yn + cb_b * cb);
            o[3] = 255;
        }
    }
    out
}

/// Resize tightly packed RGBA8 from `sw`x`sh` to `dw`x`dh` by averaging the source pixels each
/// destination pixel covers (an axis that grows repeats pixels). The same size, an empty target
/// or a short input returns the input unchanged.
pub(crate) fn downscale(rgba: Vec<u8>, sw: usize, sh: usize, dw: usize, dh: usize) -> Vec<u8> {
    if (dw == sw && dh == sh) || dw == 0 || dh == 0 || rgba.len() < sw * sh * 4 {
        return rgba;
    }
    let mut out = vec![0u8; dw * dh * 4];
    // Source column span of each destination column, computed once.
    let spans: Vec<(usize, usize)> = (0..dw)
        .map(|dx| {
            let x0 = dx * sw / dw;
            let x1 = ((dx + 1) * sw / dw).max(x0 + 1).min(sw);
            (x0, x1)
        })
        .collect();
    for dy in 0..dh {
        let y0 = dy * sh / dh;
        let y1 = ((dy + 1) * sh / dh).max(y0 + 1).min(sh);
        for (dx, &(x0, x1)) in spans.iter().enumerate() {
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            for y in y0..y1 {
                let row = y * sw * 4;
                for x in x0..x1 {
                    let i = row + x * 4;
                    if let Some(p) = rgba.get(i..i + 3) {
                        sum[0] += u32::from(p[0]);
                        sum[1] += u32::from(p[1]);
                        sum[2] += u32::from(p[2]);
                        n += 1;
                    }
                }
            }
            let n = n.max(1);
            let o = (dy * dw + dx) * 4;
            if let Some(d) = out.get_mut(o..o + 4) {
                d[0] = ((sum[0] + n / 2) / n) as u8;
                d[1] = ((sum[1] + n / 2) / n) as u8;
                d[2] = ((sum[2] + n / 2) / n) as u8;
                d[3] = 255;
            }
        }
    }
    out
}

/// RGBA8 to planar I420 (BT.709, limited range), chroma averaged over each 2x2 block. `width`
/// and `height` are even. Returns (Y, Cb, Cr).
pub(crate) fn rgba_to_i420(
    rgba: &[u8],
    width: usize,
    height: usize,
) -> (Vec<u8>, Vec<u8>, Vec<u8>) {
    let (kr, kb) = Matrix::Bt709.k();
    let kg = 1.0 - kr - kb;
    let at = |x: usize, y: usize| -> (f32, f32, f32) {
        let i = (y * width + x) * 4;
        match rgba.get(i..i + 3) {
            Some(p) => (
                f32::from(p[0]) / 255.0,
                f32::from(p[1]) / 255.0,
                f32::from(p[2]) / 255.0,
            ),
            None => (0.0, 0.0, 0.0),
        }
    };
    let luma = |(r, g, b): (f32, f32, f32)| kr * r + kg * g + kb * b;
    let q = |v: f32| v.round().clamp(0.0, 255.0) as u8;
    let mut y_plane = vec![0u8; width * height];
    for y in 0..height {
        for x in 0..width {
            y_plane[y * width + x] = q(16.0 + 219.0 * luma(at(x, y)));
        }
    }
    let (cw, ch) = (width / 2, height / 2);
    let mut u_plane = vec![128u8; cw * ch];
    let mut v_plane = vec![128u8; cw * ch];
    for cy in 0..ch {
        for cx in 0..cw {
            let mut acc = (0.0, 0.0, 0.0);
            for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                let p = at(cx * 2 + dx, cy * 2 + dy);
                acc = (acc.0 + p.0, acc.1 + p.1, acc.2 + p.2);
            }
            let (r, g, b) = (acc.0 / 4.0, acc.1 / 4.0, acc.2 / 4.0);
            let yy = luma((r, g, b));
            let cb = (b - yy) / (2.0 * (1.0 - kb));
            let cr = (r - yy) / (2.0 * (1.0 - kr));
            u_plane[cy * cw + cx] = q(128.0 + 224.0 * cb);
            v_plane[cy * cw + cx] = q(128.0 + 224.0 * cr);
        }
    }
    (y_plane, u_plane, v_plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(y: u8, u: u8, v: u8, full: bool) -> [u8; 4] {
        let p = Planes {
            y: &[y],
            u: &[u],
            v: &[v],
            y_stride: 1,
            c_stride: 1,
            width: 1,
            height: 1,
            sx: 0,
            sy: 0,
            bits: 8,
            mono: false,
        };
        let o = to_rgba(&p, Matrix::Bt709, full);
        [o[0], o[1], o[2], o[3]]
    }

    #[test]
    fn limited_range_black_white_and_red() {
        assert_eq!(one(16, 128, 128, false), [0, 0, 0, 255]);
        assert_eq!(one(235, 128, 128, false), [255, 255, 255, 255]);
        // BT.709 red: Y 63, Cb 102, Cr 240.
        let r = one(63, 102, 240, false);
        assert!(r[0] > 250 && r[1] < 5 && r[2] < 5, "{r:?}");
    }

    #[test]
    fn full_range_grey() {
        assert_eq!(one(128, 128, 128, true), [128, 128, 128, 255]);
    }

    #[test]
    fn ten_bit_white() {
        let y = [940u16];
        let c = [512u16];
        let p = Planes {
            y: &y,
            u: &c,
            v: &c,
            y_stride: 1,
            c_stride: 1,
            width: 1,
            height: 1,
            sx: 0,
            sy: 0,
            bits: 10,
            mono: false,
        };
        assert_eq!(to_rgba(&p, Matrix::Bt709, false), vec![255, 255, 255, 255]);
    }

    #[test]
    fn right_half_of_a_subsampled_row_keeps_its_colour() {
        // 8 pixels wide, chroma halved: the right half is saturated red.
        let y = [81u8; 8];
        let u = [128u8, 128, 90, 90];
        let v = [128u8, 128, 240, 240];
        let p = Planes {
            y: &y,
            u: &u,
            v: &v,
            y_stride: 8,
            c_stride: 4,
            width: 8,
            height: 1,
            sx: 1,
            sy: 1,
            bits: 8,
            mono: false,
        };
        let o = to_rgba(&p, Matrix::Bt709, false);
        assert_eq!(o[0], o[1], "left half is grey");
        assert!(o[7 * 4] > 200 && o[7 * 4 + 1] < 110, "right half is red");
    }

    #[test]
    fn downscale_averages_blocks() {
        let mut src = vec![0u8; 4 * 2 * 4];
        for (i, px) in src.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let v = if i % 2 == 0 { 0 } else { 200 };
            px.copy_from_slice(&[v, v, v, 255]);
        }
        let out = downscale(src, 4, 2, 2, 1);
        assert_eq!(out, vec![100, 100, 100, 255, 100, 100, 100, 255]);
    }

    #[test]
    fn i420_round_trips_a_solid_colour() {
        let rgba: Vec<u8> = [200u8, 40, 60, 255].repeat(16);
        let (y, u, v) = rgba_to_i420(&rgba, 4, 4);
        let p = Planes {
            y: &y,
            u: &u,
            v: &v,
            y_stride: 4,
            c_stride: 2,
            width: 4,
            height: 4,
            sx: 1,
            sy: 1,
            bits: 8,
            mono: false,
        };
        let back = to_rgba(&p, Matrix::Bt709, false);
        for (a, b) in back[..3].iter().zip([200u8, 40, 60]) {
            assert!(a.abs_diff(b) <= 3, "{back:?}");
        }
    }
}
