use crate::analyze::{analyze_image_with_ref, ForensicReport};
use crate::codec::{roundtrip_jpeg, EncodedFrame};
use crate::color::unsharp_mask;
use crate::jitter::add_gaussian_noise;
use crate::resample::{resize_cap_long_edge, ResampleFilter};
use anyhow::{bail, Result};
use image::RgbImage;
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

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

    pub fn pass_count(self) -> usize {
        match self {
            FryLevel::Classic => 4,
            FryLevel::DeepFried => 5,
            FryLevel::LowRes => 4,
        }
    }
}

#[derive(Debug, Clone)]
pub struct FryPassOutput {
    pub pass_index: usize,
    pub label: String,
    pub frame: EncodedFrame,
    pub report: ForensicReport,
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
    let cancel = AtomicBool::new(false);
    run_fry_with_preview(input, level, seed, &cancel, |_, _, _| {}, |_, _, _| {})
}

/// Run a deep-fry preset with cooperative cancellation and per-pass live preview.
///
/// `on_progress` fires before each pass; `on_pass` fires after each pass has been
/// encoded, decoded, analysed and is ready to display.
pub fn run_fry_with_preview<P, S>(
    input: &RgbImage,
    level: FryLevel,
    seed: u64,
    cancel: &AtomicBool,
    mut on_progress: P,
    mut on_pass: S,
) -> Result<FryResult>
where
    P: FnMut(usize, usize, &str),
    S: FnMut(usize, usize, &FryPassOutput),
{
    let mut rng = StdRng::seed_from_u64(seed);
    let total = level.pass_count();
    let mut last: Option<FryPassOutput> = None;

    let check_cancel = || -> Result<()> {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        Ok(())
    };

    let mut emit = |idx: usize, label: &str, frame: EncodedFrame| -> Result<EncodedFrame> {
        check_cancel()?;
        let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, input);
        let pass = FryPassOutput {
            pass_index: idx,
            label: label.to_string(),
            frame: frame.clone(),
            report,
        };
        on_pass(idx, total, &pass);
        last = Some(pass);
        Ok(frame)
    };

    match level {
        FryLevel::Classic => {
            check_cancel()?;
            on_progress(1, total, "Classic pass 1/4 (560px q26)");
            let s1 = resize_cap_long_edge(input, 560, ResampleFilter::Lanczos, false)?;
            let f1 = emit(
                1,
                "Classic pass 1/4 (560px q26)",
                roundtrip_jpeg(&s1, 26, false)?,
            )?;

            check_cancel()?;
            on_progress(2, total, "Classic pass 2/4 (430px q22)");
            let s2 = resize_cap_long_edge(&f1.rgb, 430, ResampleFilter::Lanczos, false)?;
            let s2 = unsharp_mask(&s2, 0.8, 70.0, 2);
            let f2 = emit(
                2,
                "Classic pass 2/4 (430px q22)",
                roundtrip_jpeg(&s2, 22, false)?,
            )?;

            check_cancel()?;
            on_progress(3, total, "Classic pass 3/4 (470px q19)");
            let s3 = resize_cap_long_edge(&f2.rgb, 470, ResampleFilter::Bilinear, true)?;
            let s3 = unsharp_mask(&s3, 0.7, 60.0, 2);
            let f3 = emit(
                3,
                "Classic pass 3/4 (470px q19)",
                roundtrip_jpeg(&s3, 19, false)?,
            )?;

            check_cancel()?;
            on_progress(4, total, "Classic pass 4/4 (1080px q80)");
            let s4 = resize_cap_long_edge(&f3.rgb, 1080, ResampleFilter::Nearest, true)?;
            emit(
                4,
                "Classic pass 4/4 (1080px q80)",
                roundtrip_jpeg(&s4, 80, false)?,
            )?;
        }
        FryLevel::DeepFried => {
            check_cancel()?;
            on_progress(1, total, "Deep-Fried pass 1/5 (480px q22)");
            let s1 = resize_cap_long_edge(input, 480, ResampleFilter::Lanczos, false)?;
            let f1 = emit(
                1,
                "Deep-Fried pass 1/5 (480px q22)",
                roundtrip_jpeg(&s1, 22, false)?,
            )?;

            check_cancel()?;
            on_progress(2, total, "Deep-Fried pass 2/5 (360px noise q18)");
            let s2 = resize_cap_long_edge(&f1.rgb, 360, ResampleFilter::Lanczos, false)?;
            let s2 = add_gaussian_noise(&s2, &mut rng, 10.0);
            let s2 = unsharp_mask(&s2, 1.0, 80.0, 3);
            let f2 = emit(
                2,
                "Deep-Fried pass 2/5 (360px noise q18)",
                roundtrip_jpeg(&s2, 18, false)?,
            )?;

            check_cancel()?;
            on_progress(3, total, "Deep-Fried pass 3/5 (340px q15)");
            let s3 = resize_cap_long_edge(&f2.rgb, 340, ResampleFilter::Bilinear, false)?;
            let s3 = unsharp_mask(&s3, 1.0, 90.0, 3);
            let f3 = emit(
                3,
                "Deep-Fried pass 3/5 (340px q15)",
                roundtrip_jpeg(&s3, 15, false)?,
            )?;

            check_cancel()?;
            on_progress(4, total, "Deep-Fried pass 4/5 (380px q16)");
            let s4 = resize_cap_long_edge(&f3.rgb, 380, ResampleFilter::Bilinear, true)?;
            let s4 = unsharp_mask(&s4, 0.8, 70.0, 2);
            let f4 = emit(
                4,
                "Deep-Fried pass 4/5 (380px q16)",
                roundtrip_jpeg(&s4, 16, false)?,
            )?;

            check_cancel()?;
            on_progress(5, total, "Deep-Fried pass 5/5 (1000px q78)");
            let s5 = resize_cap_long_edge(&f4.rgb, 1000, ResampleFilter::Nearest, true)?;
            emit(
                5,
                "Deep-Fried pass 5/5 (1000px q78)",
                roundtrip_jpeg(&s5, 78, false)?,
            )?;
        }
        FryLevel::LowRes => {
            check_cancel()?;
            on_progress(1, total, "Low-Res pass 1/4 (380px q24)");
            let s1 = resize_cap_long_edge(input, 380, ResampleFilter::Lanczos, false)?;
            let f1 = emit(
                1,
                "Low-Res pass 1/4 (380px q24)",
                roundtrip_jpeg(&s1, 24, false)?,
            )?;

            check_cancel()?;
            on_progress(2, total, "Low-Res pass 2/4 (300px q18)");
            let s2 = resize_cap_long_edge(&f1.rgb, 300, ResampleFilter::Lanczos, false)?;
            let s2 = unsharp_mask(&s2, 0.9, 70.0, 2);
            let f2 = emit(
                2,
                "Low-Res pass 2/4 (300px q18)",
                roundtrip_jpeg(&s2, 18, false)?,
            )?;

            check_cancel()?;
            on_progress(3, total, "Low-Res pass 3/4 (900px q30)");
            let s3 = resize_cap_long_edge(&f2.rgb, 900, ResampleFilter::Nearest, true)?;
            let f3 = emit(
                3,
                "Low-Res pass 3/4 (900px q30)",
                roundtrip_jpeg(&s3, 30, false)?,
            )?;

            check_cancel()?;
            on_progress(4, total, "Low-Res pass 4/4 (q20)");
            emit(
                4,
                "Low-Res pass 4/4 (q20)",
                roundtrip_jpeg(&f3.rgb, 20, false)?,
            )?;
        }
    }

    drop(emit);
    let final_pass = last.expect("fry always emits at least one pass");
    Ok(FryResult {
        level,
        frame: final_pass.frame,
        report: final_pass.report,
    })
}
