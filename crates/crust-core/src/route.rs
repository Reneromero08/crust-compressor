use crate::analyze::{analyze_image_with_ref, ForensicReport};
use crate::codec::{roundtrip, CodecFormat, EncodedFrame};
use crate::color::{
    adjust_saturation_contrast, apply_matrix_mismatch, apply_ycbcr_floor_drift, gaussian_blur,
    simulate_icc_p3_strip, unsharp_mask,
};
use crate::corrupt::corrupt_macroblocks;
use crate::jitter::apply_stage_jitter;
use crate::profiles::find_profile;
use crate::resample::{
    apply_dpr_scale, apply_letterbox_aspect, crop_bottom_banner, resize_cap_long_edge,
};
use anyhow::{bail, Result};
use image::RgbImage;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone)]
pub struct RouteHopOutput {
    pub hop_index: usize,
    pub profile_id: String,
    pub label: String,
    pub frame: EncodedFrame,
    pub report: ForensicReport,
}

#[derive(Debug, Clone)]
pub struct RouteRun {
    pub seed: u64,
    pub hops: Vec<RouteHopOutput>,
}

impl RouteRun {
    pub fn final_hop(&self) -> &RouteHopOutput {
        self.hops
            .last()
            .expect("route run always has at least one hop")
    }
}

/// Run an ordered list of platform profile IDs from `assets/platforms.json`.
/// Ordinary hops perform a real codec encode -> decode round-trip. Passthrough
/// hops (AirDrop, document/file modes) carry the current RGB through a lossless
/// PNG round-trip and skip all transforms, jitter and lossy codecs.
pub fn run_route<S: AsRef<str>>(
    input: &RgbImage,
    profile_ids: &[S],
    seed: u64,
) -> Result<RouteRun> {
    let cancel = AtomicBool::new(false);
    run_route_with_preview(
        input,
        profile_ids,
        seed,
        &cancel,
        |_, _, _| {},
        |_, _, _| {},
    )
}

/// Run an ordered list of platform profile IDs with cooperative cancellation and per-hop progress.
pub fn run_route_with_progress<S: AsRef<str>, F>(
    input: &RgbImage,
    profile_ids: &[S],
    seed: u64,
    cancel: &AtomicBool,
    mut on_progress: F,
) -> Result<RouteRun>
where
    F: FnMut(usize, usize, &str),
{
    run_route_with_preview(
        input,
        profile_ids,
        seed,
        cancel,
        |idx, total, label| on_progress(idx, total, label),
        |_, _, _| {},
    )
}

/// Run an ordered list of platform profile IDs, emitting each completed `RouteHopOutput` for live preview.
pub fn run_route_with_preview<S: AsRef<str>, P, H>(
    input: &RgbImage,
    profile_ids: &[S],
    seed: u64,
    cancel: &AtomicBool,
    mut on_progress: P,
    mut on_hop: H,
) -> Result<RouteRun>
where
    P: FnMut(usize, usize, &str),
    H: FnMut(usize, usize, &RouteHopOutput),
{
    if profile_ids.is_empty() {
        bail!("route must contain at least one platform profile");
    }

    let total = profile_ids.len();
    let mut rng = StdRng::seed_from_u64(seed);
    let mut current = input.clone();
    let mut hops = Vec::with_capacity(total);

    for (idx, raw_id) in profile_ids.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            bail!("cancelled");
        }
        let profile = find_profile(raw_id.as_ref())?;
        on_progress(idx + 1, total, &profile.label);

        // Lossless passthrough/document routes: no resize, no transforms, no
        // jitter, no lossy codec. The route engine receives decoded RGB, so the
        // original container bytes and metadata are not recoverable here; PNG
        // preserves the current pixel buffer exactly.
        if profile.passthrough {
            let frame = roundtrip(&current, CodecFormat::Png, 0, false)?;
            let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, input);
            current = frame.rgb.clone();
            let hop = RouteHopOutput {
                hop_index: idx + 1,
                profile_id: profile.id.clone(),
                label: profile.label.clone(),
                frame,
                report,
            };
            on_hop(idx + 1, total, &hop);
            hops.push(hop);
            continue;
        }

        let mut img = current;

        if let Some(trim_px) = profile.watermark_crop_px {
            img = crop_bottom_banner(&img, trim_px);
        }
        if let Some([aw, ah]) = profile.letterbox_aspect {
            img = apply_letterbox_aspect(&img, aw, ah);
        }
        if let Some(dpr) = profile.dpr_scale {
            img = apply_dpr_scale(&img, dpr)?;
        }
        if let Some(sigma) = profile.blur_sigma {
            img = gaussian_blur(&img, sigma);
        }
        if let (Some(r), Some(amt)) = (profile.unsharp_radius, profile.unsharp_amount_pct) {
            let thr = profile.unsharp_threshold.unwrap_or(2);
            img = unsharp_mask(&img, r, amt, thr);
        }
        if let Some(max_dim) = profile.max_long_edge {
            img = resize_cap_long_edge(&img, max_dim, profile.resample, profile.allow_upscale)?;
        }
        if profile.icc_strip {
            img = simulate_icc_p3_strip(&img);
        }
        if let Some(mismatch) = profile.matrix_mismatch {
            img = apply_matrix_mismatch(&img, mismatch);
        }
        if let Some(passes) = profile.ycbcr_drift_passes {
            img = apply_ycbcr_floor_drift(&img, passes);
        }
        if profile.saturation.is_some() || profile.contrast.is_some() {
            img = adjust_saturation_contrast(
                &img,
                profile.saturation.unwrap_or(1.0),
                profile.contrast.unwrap_or(1.0),
            );
        }
        if let Some(defects) = profile.corrupt_defects {
            let sub_seed: u64 = rng.gen();
            img = corrupt_macroblocks(&img, sub_seed, defects);
        }

        let (jittered, j) = apply_stage_jitter(
            &img,
            &mut rng,
            idx + 1,
            profile.quality,
            profile.progressive,
            profile.heavy_jitter,
        )?;

        let frame = if let Some(max_kb) = profile.target_max_kb {
            let min_q = profile.min_quality.unwrap_or(20).min(j.effective_quality);
            encode_adaptive_target_kb(
                &jittered,
                profile.codec,
                j.effective_quality,
                min_q,
                j.effective_progressive,
                max_kb,
            )?
        } else {
            roundtrip(
                &jittered,
                profile.codec,
                j.effective_quality,
                j.effective_progressive,
            )?
        };
        let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, input);
        current = frame.rgb.clone();

        let hop = RouteHopOutput {
            hop_index: idx + 1,
            profile_id: profile.id.clone(),
            label: profile.label.clone(),
            frame,
            report,
        };
        on_hop(idx + 1, total, &hop);
        hops.push(hop);
    }

    Ok(RouteRun { seed, hops })
}

fn encode_adaptive_target_kb(
    img: &RgbImage,
    codec: CodecFormat,
    start_q: u8,
    min_q: u8,
    progressive: bool,
    target_max_kb: u32,
) -> Result<EncodedFrame> {
    let limit_bytes = (target_max_kb as usize) * 1024;
    let first = roundtrip(img, codec, start_q, progressive)?;
    if first.bytes.len() <= limit_bytes || start_q <= min_q {
        return Ok(first);
    }

    let mut lo = min_q;
    let mut hi = start_q.saturating_sub(1);
    let mut best: Option<EncodedFrame> = None;

    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = roundtrip(img, codec, mid, progressive)?;
        if candidate.bytes.len() <= limit_bytes {
            best = Some(candidate);
            lo = mid.saturating_add(1);
        } else if mid == 0 {
            break;
        } else {
            hi = mid - 1;
        }
    }

    match best {
        Some(frame) => Ok(frame),
        None => roundtrip(img, codec, min_q, progressive),
    }
}
