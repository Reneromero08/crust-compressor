use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatrixMismatch {
    /// Encode RGB using BT.601 (SD/JPEG), decode using BT.709 (HD) -> orange-shifted reds, darker greens.
    Bt601AsBt709,
    /// Encode RGB using BT.709 (HD), decode using BT.601 (SD/JPEG) -> darker reds, sickly yellow-green shift.
    Bt709AsBt601,
}

/// Separable Gaussian blur on an `RgbImage` with standard deviation `sigma`.
pub fn gaussian_blur(img: &RgbImage, sigma: f32) -> RgbImage {
    if sigma <= 0.05 {
        return img.clone();
    }
    let radius = (sigma * 3.0).ceil().max(1.0) as i32;
    let kernel_len = (2 * radius + 1) as usize;
    let mut kernel = vec![0.0f32; kernel_len];
    let denom = 2.0 * sigma * sigma;
    let mut sum = 0.0f32;
    for i in -radius..=radius {
        let val = (-(i * i) as f32 / denom).exp();
        kernel[(i + radius) as usize] = val;
        sum += val;
    }
    for v in &mut kernel {
        *v /= sum;
    }

    let (w, h) = img.dimensions();
    let wi = w as i32;
    let hi = h as i32;
    let mut horiz = vec![0.0f32; (w * h * 3) as usize];

    for y in 0..hi {
        for x in 0..wi {
            let mut acc = [0.0f32; 3];
            for k in -radius..=radius {
                let sx = (x + k).clamp(0, wi - 1) as u32;
                let p = img.get_pixel(sx, y as u32).0;
                let weight = kernel[(k + radius) as usize];
                acc[0] += p[0] as f32 * weight;
                acc[1] += p[1] as f32 * weight;
                acc[2] += p[2] as f32 * weight;
            }
            let idx = ((y as u32 * w + x as u32) * 3) as usize;
            horiz[idx] = acc[0];
            horiz[idx + 1] = acc[1];
            horiz[idx + 2] = acc[2];
        }
    }

    let mut out = RgbImage::new(w, h);
    for y in 0..hi {
        for x in 0..wi {
            let mut acc = [0.0f32; 3];
            for k in -radius..=radius {
                let sy = (y + k).clamp(0, hi - 1) as u32;
                let idx = ((sy * w + x as u32) * 3) as usize;
                let weight = kernel[(k + radius) as usize];
                acc[0] += horiz[idx] * weight;
                acc[1] += horiz[idx + 1] * weight;
                acc[2] += horiz[idx + 2] * weight;
            }
            out.put_pixel(
                x as u32,
                y as u32,
                Rgb([
                    acc[0].round().clamp(0.0, 255.0) as u8,
                    acc[1].round().clamp(0.0, 255.0) as u8,
                    acc[2].round().clamp(0.0, 255.0) as u8,
                ]),
            );
        }
    }
    out
}

/// Unsharp mask: `orig + (orig - blurred) * (amount_pct / 100.0)` where `|orig - blurred| >= threshold`.
pub fn unsharp_mask(img: &RgbImage, radius: f32, amount_pct: f32, threshold: u8) -> RgbImage {
    let blurred = gaussian_blur(img, radius);
    let amount = amount_pct / 100.0;
    let thr = threshold as f32;
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);

    for (x, y, orig) in img.enumerate_pixels() {
        let blur = blurred.get_pixel(x, y);
        let mut px = [0u8; 3];
        for c in 0..3 {
            let o = orig.0[c] as f32;
            let b = blur.0[c] as f32;
            let diff = o - b;
            let val = if diff.abs() >= thr {
                o + diff * amount
            } else {
                o
            };
            px[c] = val.round().clamp(0.0, 255.0) as u8;
        }
        out.put_pixel(x, y, Rgb(px));
    }
    out
}

/// Standard luma-preserving saturation multiplier and midpoint-128 contrast multiplier.
pub fn adjust_saturation_contrast(img: &RgbImage, saturation: f32, contrast: f32) -> RgbImage {
    if (saturation - 1.0).abs() < 1e-4 && (contrast - 1.0).abs() < 1e-4 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);

    for (x, y, p) in img.enumerate_pixels() {
        let r = p.0[0] as f32;
        let g = p.0[1] as f32;
        let b = p.0[2] as f32;

        let luma = 0.299 * r + 0.587 * g + 0.114 * b;
        let sr = luma + (r - luma) * saturation;
        let sg = luma + (g - luma) * saturation;
        let sb = luma + (b - luma) * saturation;

        let cr = 128.0 + (sr - 128.0) * contrast;
        let cg = 128.0 + (sg - 128.0) * contrast;
        let cb = 128.0 + (sb - 128.0) * contrast;

        out.put_pixel(
            x,
            y,
            Rgb([
                cr.round().clamp(0.0, 255.0) as u8,
                cg.round().clamp(0.0, 255.0) as u8,
                cb.round().clamp(0.0, 255.0) as u8,
            ]),
        );
    }
    out
}

#[inline]
fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

#[inline]
fn linear_to_srgb(c: f32) -> f32 {
    let clamped = c.clamp(0.0, 1.0);
    if clamped <= 0.0031308 {
        clamped * 12.92
    } else {
        1.055 * clamped.powf(1.0 / 2.4) - 0.055
    }
}

/// Exact Display-P3 -> sRGB stripped ICC profile dulling shift.
pub fn simulate_icc_p3_strip(img: &RgbImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);

    for (x, y, p) in img.enumerate_pixels() {
        let rl = srgb_to_linear(p.0[0] as f32 / 255.0);
        let gl = srgb_to_linear(p.0[1] as f32 / 255.0);
        let bl = srgb_to_linear(p.0[2] as f32 / 255.0);

        let nr = 0.8225 * rl + 0.1775 * gl;
        let ng = 0.0332 * rl + 0.9668 * gl;
        let nb = 0.0171 * rl + 0.0724 * gl + 0.9105 * bl;

        out.put_pixel(
            x,
            y,
            Rgb([
                (linear_to_srgb(nr) * 255.0).round().clamp(0.0, 255.0) as u8,
                (linear_to_srgb(ng) * 255.0).round().clamp(0.0, 255.0) as u8,
                (linear_to_srgb(nb) * 255.0).round().clamp(0.0, 255.0) as u8,
            ]),
        );
    }
    out
}

/// Opt-in biased YCbCr floor-truncation drift (models speed-optimized integer YUV paths
/// that truncate fractional values toward zero, draining R & B while nudging G upward).
pub fn apply_ycbcr_floor_drift(img: &RgbImage, passes: u8) -> RgbImage {
    if passes == 0 {
        return img.clone();
    }
    let mut cur = img.clone();
    let (w, h) = cur.dimensions();

    for _ in 0..passes {
        let mut next = RgbImage::new(w, h);
        for (x, y, p) in cur.enumerate_pixels() {
            let r = p.0[0] as f32;
            let g = p.0[1] as f32;
            let b = p.0[2] as f32;

            let yv = (0.299 * r + 0.587 * g + 0.114 * b)
                .floor()
                .clamp(0.0, 255.0);
            let cb = (128.0 - 0.168736 * r - 0.331264 * g + 0.5 * b)
                .floor()
                .clamp(0.0, 255.0);
            let cr = (128.0 + 0.5 * r - 0.418688 * g - 0.081312 * b)
                .floor()
                .clamp(0.0, 255.0);

            let nr = (yv + 1.402 * (cr - 128.0)).round().clamp(0.0, 255.0) as u8;
            let ng = (yv - 0.344136 * (cb - 128.0) - 0.714136 * (cr - 128.0))
                .round()
                .clamp(0.0, 255.0) as u8;
            let nb = (yv + 1.772 * (cb - 128.0)).round().clamp(0.0, 255.0) as u8;

            next.put_pixel(x, y, Rgb([nr, ng, nb]));
        }
        cur = next;
    }
    cur
}

/// Simulate untagged BT.601 <-> BT.709 Y'CbCr matrix mismatches when video memes
/// or screen captures cross SD and HD pipelines.
pub fn apply_matrix_mismatch(img: &RgbImage, mode: MatrixMismatch) -> RgbImage {
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);

    for (x, y, p) in img.enumerate_pixels() {
        let r = p.0[0] as f64;
        let g = p.0[1] as f64;
        let b = p.0[2] as f64;

        let (nr, ng, nb) = match mode {
            MatrixMismatch::Bt601AsBt709 => {
                // Forward BT.601 (Kr=0.299, Kb=0.114)
                let yv = 0.299 * r + 0.587 * g + 0.114 * b;
                let cb = (b - yv) / 1.772;
                let cr = (r - yv) / 1.402;
                // Inverse BT.709 (Kr=0.2126, Kb=0.0722)
                let r2 = yv + 1.5748 * cr;
                let g2 = yv - 0.187324 * cb - 0.468124 * cr;
                let b2 = yv + 1.8556 * cb;
                (r2, g2, b2)
            }
            MatrixMismatch::Bt709AsBt601 => {
                // Forward BT.709 (Kr=0.2126, Kb=0.0722)
                let yv = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                let cb = (b - yv) / 1.8556;
                let cr = (r - yv) / 1.5748;
                // Inverse BT.601 (Kr=0.299, Kb=0.114)
                let r2 = yv + 1.402 * cr;
                let g2 = yv - 0.344136 * cb - 0.714136 * cr;
                let b2 = yv + 1.772 * cb;
                (r2, g2, b2)
            }
        };

        out.put_pixel(
            x,
            y,
            Rgb([
                nr.round().clamp(0.0, 255.0) as u8,
                ng.round().clamp(0.0, 255.0) as u8,
                nb.round().clamp(0.0, 255.0) as u8,
            ]),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icc_p3_strip_matches_exact_matrix_values() {
        let mut img = RgbImage::new(2, 1);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 255, 0]));
        let stripped = simulate_icc_p3_strip(&img);
        let red = stripped.get_pixel(0, 0).0;
        let green = stripped.get_pixel(1, 0).0;
        assert!((red[0] as i16 - 234).abs() <= 1);
        assert!((red[1] as i16 - 51).abs() <= 1);
        assert!((red[2] as i16 - 35).abs() <= 1);
        assert!((green[0] as i16 - 117).abs() <= 1);
        assert!((green[1] as i16 - 251).abs() <= 1);
        assert!((green[2] as i16 - 76).abs() <= 1);
    }

    #[test]
    fn bt601_bt709_matrix_mismatch_matches_expected_shifts() {
        let mut img = RgbImage::new(2, 1);
        img.put_pixel(0, 0, Rgb([255, 0, 0]));
        img.put_pixel(1, 0, Rgb([0, 255, 0]));

        let m601_709 = apply_matrix_mismatch(&img, MatrixMismatch::Bt601AsBt709);
        let r1 = m601_709.get_pixel(0, 0).0;
        let g1 = m601_709.get_pixel(1, 0).0;
        assert_eq!(r1[0], 255);
        assert!((r1[1] as i16 - 25).abs() <= 1);
        assert!((g1[1] as i16 - 216).abs() <= 1);

        let m709_601 = apply_matrix_mismatch(&img, MatrixMismatch::Bt709AsBt601);
        let r2 = m709_601.get_pixel(0, 0).0;
        let g2 = m709_601.get_pixel(1, 0).0;
        assert!((r2[0] as i16 - 233).abs() <= 1);
        assert!((g2[0] as i16 - 20).abs() <= 1);
        assert_eq!(g2[1], 255);
    }
}
