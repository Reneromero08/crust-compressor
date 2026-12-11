use crate::resample::{resize_exact, ResampleFilter};
use image::RgbImage;
use serde::{Deserialize, Serialize};
use ssimulacra2::{
    compute_frame_ssimulacra2, ColorPrimaries, Rgb as SsimRgb, TransferCharacteristic,
};

/// Standard IJG Annex K luminance quantization table (zigzag order).
const IJG_LUMA_ZIGZAG: [u16; 64] = [
    16, 11, 12, 14, 12, 10, 16, 14, 13, 14, 18, 17, 16, 19, 24, 40, 26, 24, 22, 22, 24, 49, 35, 37,
    29, 40, 58, 51, 61, 60, 57, 51, 56, 55, 64, 72, 92, 78, 64, 68, 87, 69, 55, 56, 80, 109, 81,
    87, 95, 98, 103, 104, 103, 62, 77, 113, 121, 112, 100, 120, 92, 101, 103, 99,
];

/// Standard IJG Annex K chrominance quantization table (zigzag order).
const IJG_CHROMA_ZIGZAG: [u16; 64] = [
    17, 18, 18, 24, 21, 24, 47, 26, 26, 47, 99, 66, 56, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForensicReport {
    pub width: u32,
    pub height: u32,
    pub file_bytes: usize,
    /// Bits per pixel: (file_bytes * 8.0) / (width * height)
    pub bpp: f64,
    /// Bytes per pixel: file_bytes / (width * height)
    pub bytes_per_px: f64,
    /// Some(true) for SOF2 progressive JPEG, Some(false) for SOF0 baseline JPEG, None for non-JPEG
    pub progressive: Option<bool>,
    /// Estimated IJG luminance quality factor (1..=100) from DQT table 0
    pub q_luma: Option<u8>,
    /// Estimated IJG chrominance quality factor (1..=100) from DQT table 1
    pub q_chroma: Option<u8>,
    /// Best-effort encoder fingerprint inferred from JPEG header markers (DQT count, APP0 DPI, APP13 IRB)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoder_fingerprint: Option<String>,
    /// Variance of 3x3 Laplacian response on grayscale luminance
    pub laplacian_sharpness: f64,
    /// Ratio of mean absolute diff across 8px block boundaries to interior pixels
    pub blockiness: f64,
    /// Peak blockiness ratio across periods 6..=16 (detects stretched grids after upscaling, e.g. 12px)
    pub peak_blockiness: f64,
    /// Pixel period (6..=16) at which `peak_blockiness` occurred
    pub peak_block_period: u8,
    /// Optional SSIMULACRA2 perceptual score vs. reference original (higher = closer to reference, max ~100)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssimulacra2: Option<f64>,
}

/// Compute a complete forensic report from raw encoded bytes and decoded `RgbImage`.
pub fn analyze_image(raw_bytes: &[u8], img: &RgbImage) -> ForensicReport {
    let (width, height) = img.dimensions();
    let pixels = (width as f64 * height as f64).max(1.0);
    let file_bytes = raw_bytes.len();
    let bytes_per_px = file_bytes as f64 / pixels;
    let bpp = bytes_per_px * 8.0;

    let jpeg_info = parse_jpeg_headers(raw_bytes);
    let encoder_fingerprint = infer_encoder_fingerprint(raw_bytes, &jpeg_info);
    let laplacian_sharpness = compute_laplacian_variance(img);
    let (blockiness, peak_blockiness, peak_block_period) = compute_blockiness_spectrum(img);

    ForensicReport {
        width,
        height,
        file_bytes,
        bpp,
        bytes_per_px,
        progressive: jpeg_info.progressive,
        q_luma: jpeg_info.q_luma,
        q_chroma: jpeg_info.q_chroma,
        encoder_fingerprint,
        laplacian_sharpness,
        blockiness,
        peak_blockiness,
        peak_block_period,
        ssimulacra2: None,
    }
}

/// Compute a forensic report and populate `ssimulacra2` against a reference `RgbImage`.
pub fn analyze_image_with_ref(
    raw_bytes: &[u8],
    img: &RgbImage,
    reference: &RgbImage,
) -> ForensicReport {
    let mut report = analyze_image(raw_bytes, img);
    report.ssimulacra2 = compute_ssimulacra2(reference, img);
    report
}

/// Compute SSIMULACRA2 perceptual similarity between `reference` and `distorted`.
pub fn compute_ssimulacra2(reference: &RgbImage, distorted: &RgbImage) -> Option<f64> {
    let (rw, rh) = reference.dimensions();
    let (dw, dh) = distorted.dimensions();
    if rw < 8 || rh < 8 || dw < 8 || dh < 8 {
        return None;
    }

    let (eval_ref, eval_dst) = if rw.max(rh) > 1024 {
        let scale = 1024.0 / rw.max(rh) as f64;
        let nw = ((rw as f64 * scale).round() as u32).max(8);
        let nh = ((rh as f64 * scale).round() as u32).max(8);
        let r_scaled = resize_exact(reference, nw, nh, ResampleFilter::Lanczos).ok()?;
        let d_scaled = resize_exact(distorted, nw, nh, ResampleFilter::Lanczos).ok()?;
        (r_scaled, d_scaled)
    } else if (rw, rh) != (dw, dh) {
        let d_scaled = resize_exact(distorted, rw, rh, ResampleFilter::Lanczos).ok()?;
        (reference.clone(), d_scaled)
    } else {
        (reference.clone(), distorted.clone())
    };

    let (w, h) = eval_ref.dimensions();
    let ref_data: Vec<[f32; 3]> = eval_ref
        .pixels()
        .map(|p| {
            [
                p.0[0] as f32 / 255.0,
                p.0[1] as f32 / 255.0,
                p.0[2] as f32 / 255.0,
            ]
        })
        .collect();
    let dst_data: Vec<[f32; 3]> = eval_dst
        .pixels()
        .map(|p| {
            [
                p.0[0] as f32 / 255.0,
                p.0[1] as f32 / 255.0,
                p.0[2] as f32 / 255.0,
            ]
        })
        .collect();

    let src = SsimRgb::new(
        ref_data,
        w as usize,
        h as usize,
        TransferCharacteristic::SRGB,
        ColorPrimaries::BT709,
    )
    .ok()?;
    let dst = SsimRgb::new(
        dst_data,
        w as usize,
        h as usize,
        TransferCharacteristic::SRGB,
        ColorPrimaries::BT709,
    )
    .ok()?;

    compute_frame_ssimulacra2(src, dst).ok()
}

#[derive(Default)]
struct JpegHeaderInfo {
    is_jpeg: bool,
    progressive: Option<bool>,
    q_luma: Option<u8>,
    q_chroma: Option<u8>,
    dqt_table_ids: u8, // bitmask of seen table IDs
    jfif_units: Option<u8>,
    jfif_density: Option<(u16, u16)>,
    has_photoshop_app13: bool,
}

fn infer_encoder_fingerprint(raw_bytes: &[u8], info: &JpegHeaderInfo) -> Option<String> {
    if raw_bytes.len() >= 12 {
        if &raw_bytes[0..4] == b"RIFF" && &raw_bytes[8..12] == b"WEBP" {
            return Some("WebP (VP8/VP8L)".to_string());
        }
        if &raw_bytes[4..8] == b"ftyp"
            && (&raw_bytes[8..12] == b"avif" || &raw_bytes[8..12] == b"avis")
        {
            return Some("AVIF (AV1)".to_string());
        }
        if &raw_bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
            return Some("PNG (lossless)".to_string());
        }
    }
    if !info.is_jpeg {
        return None;
    }

    if info.has_photoshop_app13 {
        return Some("Adobe Photoshop (APP13)".to_string());
    }
    if info.dqt_table_ids.count_ones() >= 3 {
        return Some("Google jpegli (3 DQT)".to_string());
    }
    if info.progressive == Some(false)
        && info.jfif_units == Some(1)
        && info.jfif_density == Some((96, 96))
    {
        return Some("Windows GDI+ / MS Paint (96dpi)".to_string());
    }
    match info.progressive {
        Some(true) => Some("IJG / libjpeg (progressive)".to_string()),
        Some(false) => Some("IJG / libjpeg (baseline)".to_string()),
        None => Some("JPEG".to_string()),
    }
}

fn ijg_scaled_table(base: &[u16; 64], quality: u8) -> [u16; 64] {
    let q = quality.clamp(1, 100) as u32;
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let mut out = [0u16; 64];
    for i in 0..64 {
        let val = ((base[i] as u32 * scale + 50) / 100).clamp(1, 255);
        out[i] = val as u16;
    }
    out
}

fn estimate_ijg_quality(observed: &[u16; 64], base: &[u16; 64]) -> u8 {
    let mut best_q = 50u8;
    let mut best_err = u64::MAX;
    for q in 1u8..=100 {
        let candidate = ijg_scaled_table(base, q);
        let mut err = 0u64;
        for i in 0..64 {
            let d = observed[i] as i64 - candidate[i] as i64;
            err += (d * d) as u64;
        }
        if err < best_err {
            best_err = err;
            best_q = q;
        }
    }
    best_q
}

/// Directly parse JPEG bitstream markers: SOF0 (0xFFC0), SOF2 (0xFFC2), DQT (0xFFDB),
/// APP0 JFIF (0xFFE0), and APP13 Photoshop IRB (0xFFED).
fn parse_jpeg_headers(bytes: &[u8]) -> JpegHeaderInfo {
    let mut info = JpegHeaderInfo::default();
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return info;
    }
    info.is_jpeg = true;

    let mut i = 2usize;
    while i + 1 < bytes.len() {
        if bytes[i] != 0xFF {
            i += 1;
            continue;
        }
        while i < bytes.len() && bytes[i] == 0xFF {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let marker = bytes[i];
        i += 1;

        if marker == 0xD9 || marker == 0xDA {
            break;
        }
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }

        if i + 1 >= bytes.len() {
            break;
        }
        let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
        if seg_len < 2 || i + seg_len > bytes.len() {
            break;
        }
        let payload = &bytes[i + 2..i + seg_len];

        match marker {
            0xC0 => info.progressive = Some(false),
            0xC2 => info.progressive = Some(true),
            0xE0 => {
                // APP0 JFIF: "JFIF\0" + ver(2) + units(1) + Xdensity(2) + Ydensity(2)
                if payload.len() >= 12 && &payload[0..5] == b"JFIF\0" {
                    info.jfif_units = Some(payload[7]);
                    let xd = u16::from_be_bytes([payload[8], payload[9]]);
                    let yd = u16::from_be_bytes([payload[10], payload[11]]);
                    info.jfif_density = Some((xd, yd));
                }
            }
            0xED => {
                // APP13 Photoshop IRB
                if payload.len() >= 14 && &payload[0..14] == b"Photoshop 3.0\0" {
                    info.has_photoshop_app13 = true;
                }
            }
            0xDB => {
                let mut pos = 0usize;
                while pos < payload.len() {
                    let pq_tq = payload[pos];
                    pos += 1;
                    let precision = pq_tq >> 4;
                    let table_id = pq_tq & 0x0F;
                    let elem_size = if precision == 0 { 1 } else { 2 };
                    if pos + 64 * elem_size > payload.len() {
                        break;
                    }
                    if table_id < 8 {
                        info.dqt_table_ids |= 1u8 << table_id;
                    }
                    let mut table = [0u16; 64];
                    for k in 0..64 {
                        table[k] = if precision == 0 {
                            payload[pos + k] as u16
                        } else {
                            u16::from_be_bytes([payload[pos + 2 * k], payload[pos + 2 * k + 1]])
                        };
                    }
                    pos += 64 * elem_size;

                    if table_id == 0 {
                        info.q_luma = Some(estimate_ijg_quality(&table, &IJG_LUMA_ZIGZAG));
                    } else if table_id == 1 {
                        info.q_chroma = Some(estimate_ijg_quality(&table, &IJG_CHROMA_ZIGZAG));
                    }
                }
            }
            _ => {}
        }

        i += seg_len;
    }

    info
}

fn compute_laplacian_variance(img: &RgbImage) -> f64 {
    let (w, h) = img.dimensions();
    if w < 3 || h < 3 {
        return 0.0;
    }
    let w_us = w as usize;
    let h_us = h as usize;
    let mut gray = vec![0.0f64; w_us * h_us];
    for (x, y, p) in img.enumerate_pixels() {
        gray[y as usize * w_us + x as usize] =
            0.299 * p.0[0] as f64 + 0.587 * p.0[1] as f64 + 0.114 * p.0[2] as f64;
    }

    let mut count = 0u64;
    let mut mean = 0.0f64;
    let mut m2 = 0.0f64;

    for y in 1..(h_us - 1) {
        for x in 1..(w_us - 1) {
            let center = gray[y * w_us + x];
            let resp = gray[(y - 1) * w_us + x]
                + gray[(y + 1) * w_us + x]
                + gray[y * w_us + (x - 1)]
                + gray[y * w_us + (x + 1)]
                - 4.0 * center;
            count += 1;
            let delta = resp - mean;
            mean += delta / count as f64;
            let delta2 = resp - mean;
            m2 += delta * delta2;
        }
    }

    if count == 0 {
        0.0
    } else {
        m2 / count as f64
    }
}

fn compute_blockiness_spectrum(img: &RgbImage) -> (f64, f64, u8) {
    let (w, h) = img.dimensions();
    if w < 16 || h < 16 {
        return (1.0, 1.0, 8);
    }
    let w_us = w as usize;
    let h_us = h as usize;
    let mut gray = vec![0.0f64; w_us * h_us];
    for (x, y, p) in img.enumerate_pixels() {
        gray[y as usize * w_us + x as usize] =
            0.299 * p.0[0] as f64 + 0.587 * p.0[1] as f64 + 0.114 * p.0[2] as f64;
    }

    let mut col_diff = vec![0.0f64; w_us];
    for y in 0..h_us {
        let row = y * w_us;
        for x in 1..w_us {
            col_diff[x] += (gray[row + x] - gray[row + x - 1]).abs();
        }
    }
    let mut row_diff = vec![0.0f64; h_us];
    for (y, slot) in row_diff.iter_mut().enumerate().skip(1) {
        let row = y * w_us;
        let prev = (y - 1) * w_us;
        let mut s = 0.0f64;
        for x in 0..w_us {
            s += (gray[row + x] - gray[prev + x]).abs();
        }
        *slot = s;
    }

    let ratio_for_period = |p: usize| -> f64 {
        let mut b_sum = 0.0f64;
        let mut b_cnt = 0u64;
        let mut i_sum = 0.0f64;
        let mut i_cnt = 0u64;

        for (x, &val) in col_diff.iter().enumerate().skip(1) {
            if x % p == 0 {
                b_sum += val;
                b_cnt += h_us as u64;
            } else {
                i_sum += val;
                i_cnt += h_us as u64;
            }
        }
        for (y, &val) in row_diff.iter().enumerate().skip(1) {
            if y % p == 0 {
                b_sum += val;
                b_cnt += w_us as u64;
            } else {
                i_sum += val;
                i_cnt += w_us as u64;
            }
        }

        if b_cnt == 0 || i_cnt == 0 {
            return 1.0;
        }
        let b_mean = b_sum / b_cnt as f64;
        let i_mean = i_sum / i_cnt as f64;
        if i_mean < 1e-6 {
            1.0
        } else {
            b_mean / i_mean
        }
    };

    let b8 = ratio_for_period(8);
    let mut peak = b8;
    let mut peak_period = 8u8;
    for p in 6usize..=16 {
        let r = ratio_for_period(p);
        if r > peak {
            peak = r;
            peak_period = p as u8;
        }
    }
    (b8, peak, peak_period)
}

/// Compute a gain-amplified per-channel absolute difference map between `baseline` and `current`.
/// If dimensions differ, `baseline` is resampled to match `current`.
pub fn compute_amplified_diff(baseline: &RgbImage, current: &RgbImage, gain: f32) -> RgbImage {
    let aligned_owned;
    let base: &RgbImage = if baseline.dimensions() == current.dimensions() {
        baseline
    } else {
        aligned_owned = crate::resample::resize_exact(
            baseline,
            current.width(),
            current.height(),
            crate::resample::ResampleFilter::Bilinear,
        )
        .unwrap_or_else(|_| current.clone());
        &aligned_owned
    };

    let g = gain.max(1.0);
    let mut out = RgbImage::new(current.width(), current.height());
    for (o, (b, c)) in out.pixels_mut().zip(base.pixels().zip(current.pixels())) {
        let dr = ((c[0] as i16 - b[0] as i16).abs() as f32 * g).clamp(0.0, 255.0) as u8;
        let dg = ((c[1] as i16 - b[1] as i16).abs() as f32 * g).clamp(0.0, 255.0) as u8;
        let db = ((c[2] as i16 - b[2] as i16).abs() as f32 * g).clamp(0.0, 255.0) as u8;
        *o = image::Rgb([dr, dg, db]);
    }
    out
}

/// Compute an Error Level Analysis (ELA) heatmap by re-encoding `current` at JPEG `quality`
/// (typically 90) and amplifying the pixel difference by `gain` (typically 15.0).
pub fn compute_ela(current: &RgbImage, quality: u8, gain: f32) -> anyhow::Result<RgbImage> {
    let reencoded = crate::codec::roundtrip_jpeg(current, quality, false)?;
    Ok(compute_amplified_diff(current, &reencoded.rgb, gain))
}

/// Channel isolation modes for forensic inspection of luma vs 4:2:0 chroma artifacts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChannelView {
    #[default]
    Rgb,
    LumaY,
    ChromaCbCr,
}

impl ChannelView {
    pub fn as_str(self) -> &'static str {
        match self {
            ChannelView::Rgb => "RGB",
            ChannelView::LumaY => "Y",
            ChannelView::ChromaCbCr => "CbCr",
        }
    }

    pub fn next(self) -> Self {
        match self {
            ChannelView::Rgb => ChannelView::LumaY,
            ChannelView::LumaY => ChannelView::ChromaCbCr,
            ChannelView::ChromaCbCr => ChannelView::Rgb,
        }
    }
}

/// Extract an isolated BT.601 Luma (`Y`) or Chrominance (`CbCr` around neutral Y=128) view.
pub fn extract_channel_view(img: &RgbImage, channel: ChannelView) -> RgbImage {
    if matches!(channel, ChannelView::Rgb) {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let mut out = RgbImage::new(w, h);
    for (o, p) in out.pixels_mut().zip(img.pixels()) {
        let r = p[0] as f32;
        let g = p[1] as f32;
        let b = p[2] as f32;
        match channel {
            ChannelView::Rgb => *o = *p,
            ChannelView::LumaY => {
                let y = (0.299 * r + 0.587 * g + 0.114 * b)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                *o = image::Rgb([y, y, y]);
            }
            ChannelView::ChromaCbCr => {
                let cb = -0.168736 * r - 0.331264 * g + 0.5 * b;
                let cr = 0.5 * r - 0.418688 * g - 0.081312 * b;
                // Reconstruct RGB with flat Y=128 so 4:2:0 chroma blocking is immediately visible
                let rr = (128.0 + 1.402 * cr).round().clamp(0.0, 255.0) as u8;
                let gg = (128.0 - 0.344136 * cb - 0.714136 * cr)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let bb = (128.0 + 1.772 * cb).round().clamp(0.0, 255.0) as u8;
                *o = image::Rgb([rr, gg, bb]);
            }
        }
    }
    out
}

#[cfg(test)]
mod channel_tests {
    use super::*;

    #[test]
    fn channel_isolation_extracts_luma_and_chroma() {
        let img = RgbImage::from_pixel(8, 8, image::Rgb([220, 60, 40]));
        let y_img = extract_channel_view(&img, ChannelView::LumaY);
        let p = y_img.get_pixel(0, 0);
        assert_eq!(p[0], p[1]);
        assert_eq!(p[1], p[2]);

        let c_img = extract_channel_view(&img, ChannelView::ChromaCbCr);
        let cp = c_img.get_pixel(0, 0);
        assert!(cp[0] > cp[2]);
    }
}
