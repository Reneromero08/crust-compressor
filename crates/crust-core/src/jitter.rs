use crate::resample::crop_1px_slip;
use anyhow::Result;
use image::{Rgb, RgbImage};
use rand::rngs::StdRng;
use rand::Rng;
use rand_distr::{Distribution, Normal};

#[derive(Debug, Clone, Copy)]
pub struct JitterOutcome {
    pub effective_quality: u8,
    pub effective_progressive: bool,
    pub crop_slipped: bool,
}

/// Apply tolerance jitter to pixels and return jittered encoding parameters:
/// 1. Per-channel gain drift (±0.8%)
/// 2. Exposure wobble (±1.2%)
/// 3. Gaussian grain: sigma = 0.4 + 0.13 * stage_index (+ extra 0..=2.0 on heavy stages)
/// 4. 1px crop slip (15% probability) + bilinear restore
/// 5. Quality jitter (±3, clamped 5..=95)
/// 6. Progressive flip (12% probability on baseline stages)
pub fn apply_stage_jitter(
    img: &RgbImage,
    rng: &mut StdRng,
    stage_index: usize,
    nominal_q: u8,
    nominal_progressive: bool,
    heavy_grain: bool,
) -> Result<(RgbImage, JitterOutcome)> {
    let gain_r: f64 = 1.0 + rng.gen_range(-0.008..=0.008);
    let gain_g: f64 = 1.0 + rng.gen_range(-0.008..=0.008);
    let gain_b: f64 = 1.0 + rng.gen_range(-0.008..=0.008);
    let exposure: f64 = 1.0 + rng.gen_range(-0.012..=0.012);

    let extra_sigma = if heavy_grain {
        rng.gen_range(0.0..=2.0)
    } else {
        0.0
    };
    let sigma = 0.4 + 0.13 * (stage_index as f64) + extra_sigma;
    let normal = Normal::new(0.0, sigma).unwrap_or_else(|_| Normal::new(0.0, 0.5).unwrap());

    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);
    let mul = [gain_r * exposure, gain_g * exposure, gain_b * exposure];

    for (x, y, p) in img.enumerate_pixels() {
        let mut px = [0u8; 3];
        for c in 0..3 {
            let v = p.0[c] as f64 * mul[c] + normal.sample(rng);
            px[c] = v.round().clamp(0.0, 255.0) as u8;
        }
        out.put_pixel(x, y, Rgb(px));
    }

    // 15% probability of 1px crop slip + bilinear restore
    let crop_slipped = rng.gen_bool(0.15);
    let final_img = if crop_slipped {
        let edge: u8 = rng.gen_range(0..4);
        crop_1px_slip(&out, edge)?
    } else {
        out
    };

    let q_delta: i16 = rng.gen_range(-3..=3);
    let effective_quality = (nominal_q as i16 + q_delta).clamp(5, 95) as u8;
    let effective_progressive = if nominal_progressive {
        true
    } else {
        rng.gen_bool(0.12)
    };

    Ok((
        final_img,
        JitterOutcome {
            effective_quality,
            effective_progressive,
            crop_slipped,
        },
    ))
}

/// Add zero-mean Gaussian noise of standard deviation `sigma` (used by deep-fry presets).
pub fn add_gaussian_noise(img: &RgbImage, rng: &mut StdRng, sigma: f64) -> RgbImage {
    let normal = Normal::new(0.0, sigma.max(0.01)).unwrap();
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, p) in img.enumerate_pixels() {
        let mut px = [0u8; 3];
        for c in 0..3 {
            let v = p.0[c] as f64 + normal.sample(rng);
            px[c] = v.round().clamp(0.0, 255.0) as u8;
        }
        out.put_pixel(x, y, Rgb(px));
    }
    out
}
