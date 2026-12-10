use crate::analyze::{analyze_image_with_ref, ForensicReport};
use crate::codec::{roundtrip_jpeg, EncodedFrame};
use crate::color::unsharp_mask;
use crate::jitter::add_gaussian_noise;
use crate::resample::{resize_cap_long_edge, ResampleFilter};
use anyhow::Result;
use image::RgbImage;
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FryLevel {
    Classic,
    DeepFried,
    LowRes,
}

impl FryLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            FryLevel::Classic => "classic",
            FryLevel::DeepFried => "deepfried",
            FryLevel::LowRes => "lowres",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FryResult {
    pub level: FryLevel,
    pub frame: EncodedFrame,
    pub report: ForensicReport,
}

/// Run an exact multi-generation deep-fry preset.
/// Every step performs a real JPEG encode -> decode round-trip.
pub fn run_fry(input: &RgbImage, level: FryLevel, seed: u64) -> Result<FryResult> {
    let mut rng = StdRng::seed_from_u64(seed);

    let frame = match level {
        FryLevel::Classic => {
            let s1 = resize_cap_long_edge(input, 560, ResampleFilter::Lanczos, false)?;
            let f1 = roundtrip_jpeg(&s1, 26, false)?;

            let s2 = resize_cap_long_edge(&f1.rgb, 430, ResampleFilter::Lanczos, false)?;
            let s2 = unsharp_mask(&s2, 0.8, 70.0, 2);
            let f2 = roundtrip_jpeg(&s2, 22, false)?;

            let s3 = resize_cap_long_edge(&f2.rgb, 470, ResampleFilter::Bilinear, true)?;
            let s3 = unsharp_mask(&s3, 0.7, 60.0, 2);
            let f3 = roundtrip_jpeg(&s3, 19, false)?;

            let s4 = resize_cap_long_edge(&f3.rgb, 1080, ResampleFilter::Nearest, true)?;
            roundtrip_jpeg(&s4, 80, false)?
        }
        FryLevel::DeepFried => {
            let s1 = resize_cap_long_edge(input, 480, ResampleFilter::Lanczos, false)?;
            let f1 = roundtrip_jpeg(&s1, 22, false)?;

            let s2 = resize_cap_long_edge(&f1.rgb, 360, ResampleFilter::Lanczos, false)?;
            let s2 = add_gaussian_noise(&s2, &mut rng, 10.0);
            let s2 = unsharp_mask(&s2, 1.0, 80.0, 3);
            let f2 = roundtrip_jpeg(&s2, 18, false)?;

            let s3 = resize_cap_long_edge(&f2.rgb, 340, ResampleFilter::Bilinear, false)?;
            let s3 = unsharp_mask(&s3, 1.0, 90.0, 3);
            let f3 = roundtrip_jpeg(&s3, 15, false)?;

            let s4 = resize_cap_long_edge(&f3.rgb, 380, ResampleFilter::Bilinear, true)?;
            let s4 = unsharp_mask(&s4, 0.8, 70.0, 2);
            let f4 = roundtrip_jpeg(&s4, 16, false)?;

            let s5 = resize_cap_long_edge(&f4.rgb, 1000, ResampleFilter::Nearest, true)?;
            roundtrip_jpeg(&s5, 78, false)?
        }
        FryLevel::LowRes => {
            let s1 = resize_cap_long_edge(input, 380, ResampleFilter::Lanczos, false)?;
            let f1 = roundtrip_jpeg(&s1, 24, false)?;

            let s2 = resize_cap_long_edge(&f1.rgb, 300, ResampleFilter::Lanczos, false)?;
            let s2 = unsharp_mask(&s2, 0.9, 70.0, 2);
            let f2 = roundtrip_jpeg(&s2, 18, false)?;

            let s3 = resize_cap_long_edge(&f2.rgb, 900, ResampleFilter::Nearest, true)?;
            let f3 = roundtrip_jpeg(&s3, 30, false)?;

            roundtrip_jpeg(&f3.rgb, 20, false)?
        }
    };

    let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, input);
    Ok(FryResult {
        level,
        frame,
        report,
    })
}
