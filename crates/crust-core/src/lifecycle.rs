use crate::analyze::{analyze_image_with_ref, ForensicReport};
use crate::codec::{roundtrip_jpeg, EncodedFrame};
use crate::color::{
    adjust_saturation_contrast, gaussian_blur, simulate_icc_p3_strip, unsharp_mask,
};
use crate::corrupt::corrupt_macroblocks;
use crate::jitter::apply_stage_jitter;
use crate::resample::{resize_cap_long_edge, ResampleFilter};
use anyhow::{bail, Result};
use image::RgbImage;
use rand::rngs::StdRng;
use rand::SeedableRng;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// Full 16-stage 2006-2024 lifecycle ending in a 420px Google cache thumbnail.
    Natural,
    /// Stages 01-12 followed by one final hop: 500 -> 700px Lanczos, JPEG q35 (nominal, with jitter).
    Medium,
}

impl Surface {
    pub fn as_str(self) -> &'static str {
        match self {
            Surface::Natural => "natural",
            Surface::Medium => "medium",
        }
    }

    pub fn stage_count(self) -> usize {
        match self {
            Surface::Natural => 16,
            Surface::Medium => 13,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StageOutput {
    pub index: usize,
    pub date: String,
    pub platform: String,
    pub slug: String,
    pub nominal_quality: u8,
    pub effective_quality: u8,
    pub progressive: bool,
    pub frame: EncodedFrame,
    pub report: ForensicReport,
}

#[derive(Debug, Clone)]
pub struct LifecycleRun {
    pub seed: u64,
    pub surface: Surface,
    pub stages: Vec<StageOutput>,
}

impl LifecycleRun {
    pub fn final_stage(&self) -> &StageOutput {
        self.stages
            .last()
            .expect("lifecycle run always contains at least one stage")
    }
}

/// Run the 2006-2024 internet lifecycle simulator on `input`.
/// Every stage performs a real JPEG encode -> decode round-trip.
pub fn run_lifecycle(input: &RgbImage, surface: Surface, seed: u64) -> Result<LifecycleRun> {
    let cancel = AtomicBool::new(false);
    run_lifecycle_with_preview(input, surface, seed, &cancel, |_, _, _| {}, |_, _, _| {})
}

/// Run the 2006-2024 internet lifecycle simulator with cooperative cancellation and per-stage progress.
pub fn run_lifecycle_with_progress<F>(
    input: &RgbImage,
    surface: Surface,
    seed: u64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<LifecycleRun>
where
    F: FnMut(usize, usize, &str),
{
    run_lifecycle_with_preview(
        input,
        surface,
        seed,
        cancel,
        |idx, total, label| on_progress(idx, total, label),
        |_, _, _| {},
    )
}

/// Run the lifecycle simulator, emitting each completed `StageOutput` immediately for live preview.
pub fn run_lifecycle_with_preview<P, S>(
    input: &RgbImage,
    surface: Surface,
    seed: u64,
    cancel: &AtomicBool,
    mut on_progress: P,
    mut on_stage: S,
) -> Result<LifecycleRun>
where
    P: FnMut(usize, usize, &str),
    S: FnMut(usize, usize, &StageOutput),
{
    let total = surface.stage_count();
    let mut rng = StdRng::seed_from_u64(seed);
    let mut current = input.clone();
    let mut stages = Vec::with_capacity(total);

    #[allow(clippy::too_many_arguments)]
    let mut push_stage = |idx: usize,
                          date: &str,
                          platform: &str,
                          slug: &str,
                          img: RgbImage,
                          nominal_q: u8,
                          nominal_prog: bool,
                          heavy_grain: bool,
                          rng: &mut StdRng|
     -> Result<RgbImage> {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        on_progress(idx, total, platform);
        let (jittered, j) =
            apply_stage_jitter(&img, rng, idx, nominal_q, nominal_prog, heavy_grain)?;
        let frame = roundtrip_jpeg(&jittered, j.effective_quality, j.effective_progressive)?;
        let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, input);
        let next_rgb = frame.rgb.clone();
        let stage = StageOutput {
            index: idx,
            date: date.to_string(),
            platform: platform.to_string(),
            slug: slug.to_string(),
            nominal_quality: nominal_q,
            effective_quality: frame.quality,
            progressive: frame.progressive,
            frame,
            report,
        };
        on_stage(idx, total, &stage);
        stages.push(stage);
        Ok(next_rgb)
    };

    // 01: 2006-11-14 ImageShack — cap 520px, Lanczos (no upscale), q82, baseline
    let s1 = resize_cap_long_edge(&current, 520, ResampleFilter::Lanczos, false)?;
    current = push_stage(
        1,
        "2006-11-14",
        "ImageShack",
        "imageshack",
        s1,
        82,
        false,
        false,
        &mut rng,
    )?;

    // 02: 2008-03-02 Photobucket — cap 500px, Lanczos (no upscale), q78, baseline
    let s2 = resize_cap_long_edge(&current, 500, ResampleFilter::Lanczos, false)?;
    current = push_stage(
        2,
        "2008-03-02",
        "Photobucket",
        "photobucket",
        s2,
        78,
        false,
        false,
        &mut rng,
    )?;

    // 03: 2009-08-21 4chan — keep, q78, baseline
    current = push_stage(
        3,
        "2009-08-21",
        "4chan",
        "4chan",
        current,
        78,
        false,
        false,
        &mut rng,
    )?;

    // 04: 2010-04-09 Forum repost — keep, q76, baseline
    current = push_stage(
        4,
        "2010-04-09",
        "Forum repost",
        "forum_repost",
        current,
        76,
        false,
        false,
        &mut rng,
    )?;

    // 05: 2010-08-17 HD reupload — upscale to 750px, Bicubic, q74, baseline
    let s5 = resize_cap_long_edge(&current, 750, ResampleFilter::Bicubic, true)?;
    current = push_stage(
        5,
        "2010-08-17",
        "HD reupload",
        "hd_reupload",
        s5,
        74,
        false,
        false,
        &mut rng,
    )?;

    // 06: 2011-06-15 Facebook 2011 — cap 640px, Lanczos, q60, baseline
    let s6 = resize_cap_long_edge(&current, 640, ResampleFilter::Lanczos, false)?;
    current = push_stage(
        6,
        "2011-06-15",
        "Facebook 2011",
        "facebook_2011",
        s6,
        60,
        false,
        false,
        &mut rng,
    )?;

    // 07: 2012-12-08 Tumblr 2012 — cap 500px, Lanczos, q78, baseline
    let s7 = resize_cap_long_edge(&current, 500, ResampleFilter::Lanczos, false)?;
    current = push_stage(
        7,
        "2012-12-08",
        "Tumblr 2012",
        "tumblr_2012",
        s7,
        78,
        false,
        false,
        &mut rng,
    )?;

    // 08: 2013-03-22 9GAG 2013 — keep, q58, baseline
    current = push_stage(
        8,
        "2013-03-22",
        "9GAG 2013",
        "9gag_2013",
        current,
        58,
        false,
        false,
        &mut rng,
    )?;

    // 09: 2014-09-30 Imgur 2014 — keep, q80, baseline
    current = push_stage(
        9,
        "2014-09-30",
        "Imgur 2014",
        "imgur_2014",
        current,
        80,
        false,
        false,
        &mut rng,
    )?;

    // 10: 2016-02-11 WhatsApp 2016 — keep, q52, baseline, heavy jitter + ICC strip
    let s10 = simulate_icc_p3_strip(&current);
    current = push_stage(
        10,
        "2016-02-11",
        "WhatsApp 2016",
        "whatsapp_2016",
        s10,
        52,
        false,
        true,
        &mut rng,
    )?;

    // 11: 2018-07-19 Twitter 2018 — keep, q85, progressive
    current = push_stage(
        11,
        "2018-07-19",
        "Twitter 2018",
        "twitter_2018",
        current,
        85,
        true,
        false,
        &mut rng,
    )?;

    // 12: 2019-11-05 Facebook group 2019 — keep, q65, progressive
    current = push_stage(
        12,
        "2019-11-05",
        "Facebook group 2019",
        "facebook_group_2019",
        current,
        65,
        true,
        false,
        &mut rng,
    )?;

    match surface {
        Surface::Medium => {
            let med = resize_cap_long_edge(&current, 700, ResampleFilter::Lanczos, true)?;
            let _ = push_stage(
                13,
                "2020-01-01",
                "Medium Surface (700px)",
                "medium_700px",
                med,
                35,
                false,
                false,
                &mut rng,
            )?;
        }
        Surface::Natural => {
            // 13: 2019-12-02 Bad mirror 2019 — keep, q60, baseline, corrupt(seed=23, defects=3)
            let s13 = corrupt_macroblocks(&current, 23, 3);
            current = push_stage(
                13,
                "2019-12-02",
                "Bad mirror 2019",
                "bad_mirror_2019",
                s13,
                60,
                false,
                false,
                &mut rng,
            )?;

            // 14: 2020-05-03 Instagram 2020 — cap 1080px (no upscale), Lanczos, q72, sat 1.12, contrast 1.05
            let s14_resized = resize_cap_long_edge(&current, 1080, ResampleFilter::Lanczos, false)?;
            let s14 = adjust_saturation_contrast(&s14_resized, 1.12, 1.05);
            current = push_stage(
                14,
                "2020-05-03",
                "Instagram 2020",
                "instagram_2020",
                s14,
                72,
                false,
                false,
                &mut rng,
            )?;

            // 15: 2022-01-27 Screenshot 2022 — blur 0.5 -> unsharp(1.0, 60%, 3) -> 620px Bilinear, q80, heavy jitter
            let s15_blur = gaussian_blur(&current, 0.5);
            let s15_sharp = unsharp_mask(&s15_blur, 1.0, 60.0, 3);
            let s15 = resize_cap_long_edge(&s15_sharp, 620, ResampleFilter::Bilinear, true)?;
            current = push_stage(
                15,
                "2022-01-27",
                "Screenshot 2022",
                "screenshot_2022",
                s15,
                80,
                false,
                true,
                &mut rng,
            )?;

            // 16: 2024-11-30 Google cache 2024 — 620->320px Bilinear -> corrupt(seed=7, defects=2) -> blur 0.3 -> 420px Bilinear, q50
            let s16_down = resize_cap_long_edge(&current, 320, ResampleFilter::Bilinear, false)?;
            let s16_corr = corrupt_macroblocks(&s16_down, 7, 2);
            let s16_blur = gaussian_blur(&s16_corr, 0.3);
            let s16 = resize_cap_long_edge(&s16_blur, 420, ResampleFilter::Bilinear, true)?;
            let _ = push_stage(
                16,
                "2024-11-30",
                "Google cache 2024",
                "google_cache_2024",
                s16,
                50,
                false,
                false,
                &mut rng,
            )?;
        }
    }

    Ok(LifecycleRun {
        seed,
        surface,
        stages,
    })
}
