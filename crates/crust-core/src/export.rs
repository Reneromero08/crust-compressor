use crate::analyze::ForensicReport;
use crate::chain::{ChainOp, ChainRecipe, ChainStepOutput};
use crate::codec::roundtrip_jpeg;
use crate::lifecycle::{LifecycleRun, Surface};
use crate::resample::{resize_cap_long_edge, ResampleFilter};
use crate::route::RouteRun;
use anyhow::{Context, Result};
use image::{Rgb, RgbImage};
use serde::Serialize;
use std::fs::{self, File};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize)]
struct ManifestStage {
    index: usize,
    date: String,
    platform: String,
    filename: String,
    nominal_quality: u8,
    effective_quality: u8,
    progressive: bool,
    report: ForensicReport,
}

#[derive(Debug, Serialize)]
struct ExportManifest {
    seed: u64,
    surface: Surface,
    source: ForensicReport,
    stages: Vec<ManifestStage>,
}

#[derive(Debug, Serialize)]
struct ManifestRouteHop {
    hop_index: usize,
    profile_id: String,
    label: String,
    filename: String,
    format: String,
    effective_quality: u8,
    progressive: bool,
    report: ForensicReport,
}

#[derive(Debug, Serialize)]
struct RouteExportManifest {
    seed: u64,
    source: ForensicReport,
    hops: Vec<ManifestRouteHop>,
}

#[derive(Debug, Serialize)]
struct ManifestChainStep {
    step_index: usize,
    label: String,
    op: ChainOp,
    filename: String,
    format: String,
    effective_quality: u8,
    progressive: bool,
    cumulative_ssim2: Option<f64>,
    report: ForensicReport,
}

#[derive(Debug, Serialize)]
struct ChainExportManifest {
    source: ForensicReport,
    steps: Vec<ManifestChainStep>,
}

#[derive(Debug, Clone)]
pub struct ExportSummary {
    pub out_dir: PathBuf,
    pub timeline_dir: PathBuf,
    pub manifest_path: PathBuf,
    pub contact_sheet_path: PathBuf,
    pub decay_gif_path: PathBuf,
    pub final_output_path: PathBuf,
}

/// Export a complete lifecycle bundle:
/// - `timeline/01_2006-11-14_imageshack_q82.jpg` ...
/// - `manifest.json`
/// - `contact_sheet.jpg` (4x4 grid with dark padding)
/// - `decay.gif` (animated flipbook at 600ms/frame, looping)
/// - `meme_lifecycle_final.jpg`
pub fn export_lifecycle_bundle(
    out_dir: &Path,
    source_report: &ForensicReport,
    run: &LifecycleRun,
) -> Result<ExportSummary> {
    anyhow::ensure!(
        !run.stages.is_empty(),
        "cannot export an empty lifecycle run"
    );

    let timeline_dir = out_dir.join("timeline");
    fs::create_dir_all(&timeline_dir).context("failed to create output timeline directory")?;

    let mut manifest_stages = Vec::with_capacity(run.stages.len());
    let mut frames: Vec<&RgbImage> = Vec::with_capacity(run.stages.len());

    for stage in &run.stages {
        let filename = format!(
            "{:02}_{}_{}_q{}.jpg",
            stage.index, stage.date, stage.slug, stage.effective_quality
        );
        let path = timeline_dir.join(&filename);
        fs::write(&path, &stage.frame.bytes)
            .with_context(|| format!("failed to write stage file {}", path.display()))?;

        manifest_stages.push(ManifestStage {
            index: stage.index,
            date: stage.date.clone(),
            platform: stage.platform.clone(),
            filename: format!("timeline/{}", filename),
            nominal_quality: stage.nominal_quality,
            effective_quality: stage.effective_quality,
            progressive: stage.progressive,
            report: stage.report.clone(),
        });
        frames.push(&stage.frame.rgb);
    }

    let final_output_path = out_dir.join("meme_lifecycle_final.jpg");
    fs::write(&final_output_path, &run.final_stage().frame.bytes)
        .context("failed to write meme_lifecycle_final.jpg")?;

    let manifest = ExportManifest {
        seed: run.seed,
        surface: run.surface,
        source: source_report.clone(),
        stages: manifest_stages,
    };
    let manifest_path = out_dir.join("manifest.json");
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(&manifest_path, manifest_json).context("failed to write manifest.json")?;

    let contact_sheet_path = out_dir.join("contact_sheet.jpg");
    write_contact_sheet_frames(&contact_sheet_path, &frames)?;

    let decay_gif_path = out_dir.join("decay.gif");
    write_decay_gif_frames(&decay_gif_path, &frames)?;

    Ok(ExportSummary {
        out_dir: out_dir.to_path_buf(),
        timeline_dir,
        manifest_path,
        contact_sheet_path,
        decay_gif_path,
        final_output_path,
    })
}

/// Export a complete custom route bundle:
/// - `timeline/01_<profile_id>_q<q>.<ext>` ...
/// - `manifest.json`
/// - `contact_sheet.jpg`
/// - `decay.gif`
/// - `route_final.<ext>`
pub fn export_route_bundle(
    out_dir: &Path,
    source_report: &ForensicReport,
    run: &RouteRun,
) -> Result<ExportSummary> {
    anyhow::ensure!(!run.hops.is_empty(), "cannot export an empty route run");

    let timeline_dir = out_dir.join("timeline");
    fs::create_dir_all(&timeline_dir).context("failed to create output timeline directory")?;

    let mut manifest_hops = Vec::with_capacity(run.hops.len());
    let mut frames: Vec<&RgbImage> = Vec::with_capacity(run.hops.len());

    for hop in &run.hops {
        let ext = hop.frame.format.extension();
        let filename = format!(
            "{:02}_{}_q{}.{}",
            hop.hop_index, hop.profile_id, hop.frame.quality, ext
        );
        let path = timeline_dir.join(&filename);
        fs::write(&path, &hop.frame.bytes)
            .with_context(|| format!("failed to write hop file {}", path.display()))?;

        manifest_hops.push(ManifestRouteHop {
            hop_index: hop.hop_index,
            profile_id: hop.profile_id.clone(),
            label: hop.label.clone(),
            filename: format!("timeline/{}", filename),
            format: ext.to_string(),
            effective_quality: hop.frame.quality,
            progressive: hop.frame.progressive,
            report: hop.report.clone(),
        });
        frames.push(&hop.frame.rgb);
    }

    let final_hop = run.final_hop();
    let final_ext = final_hop.frame.format.extension();
    let final_output_path = out_dir.join(format!("route_final.{}", final_ext));
    fs::write(&final_output_path, &final_hop.frame.bytes)
        .with_context(|| format!("failed to write {}", final_output_path.display()))?;

    let manifest = RouteExportManifest {
        seed: run.seed,
        source: source_report.clone(),
        hops: manifest_hops,
    };
    let manifest_path = out_dir.join("manifest.json");
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(&manifest_path, manifest_json).context("failed to write manifest.json")?;

    let contact_sheet_path = out_dir.join("contact_sheet.jpg");
    write_contact_sheet_frames(&contact_sheet_path, &frames)?;

    let decay_gif_path = out_dir.join("decay.gif");
    write_decay_gif_frames(&decay_gif_path, &frames)?;

    Ok(ExportSummary {
        out_dir: out_dir.to_path_buf(),
        timeline_dir,
        manifest_path,
        contact_sheet_path,
        decay_gif_path,
        final_output_path,
    })
}

fn sanitize_slug(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut prev_sep = false;
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('_');
            prev_sep = true;
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "step".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Export a complete multi-operation chain bundle:
/// - `timeline/01_<slug>.<ext>` ...
/// - `recipe.json` (replayable ChainRecipe)
/// - `manifest.json`
/// - `contact_sheet.jpg`
/// - `decay.gif`
/// - `chain_final.<ext>`
pub fn export_chain_bundle(
    out_dir: &Path,
    source_report: &ForensicReport,
    steps: &[ChainStepOutput],
) -> Result<ExportSummary> {
    anyhow::ensure!(!steps.is_empty(), "cannot export an empty chain");

    let timeline_dir = out_dir.join("timeline");
    fs::create_dir_all(&timeline_dir).context("failed to create output timeline directory")?;

    let mut manifest_steps = Vec::with_capacity(steps.len());
    let mut frames: Vec<&RgbImage> = Vec::with_capacity(steps.len());

    for (idx, step) in steps.iter().enumerate() {
        let step_index = idx + 1;
        let ext = step.frame.format.extension();
        let slug = sanitize_slug(&step.label);
        let filename = format!("{:02}_{}.{}", step_index, slug, ext);
        let path = timeline_dir.join(&filename);
        fs::write(&path, &step.frame.bytes)
            .with_context(|| format!("failed to write chain step file {}", path.display()))?;

        manifest_steps.push(ManifestChainStep {
            step_index,
            label: step.label.clone(),
            op: step.op.clone(),
            filename: format!("timeline/{}", filename),
            format: ext.to_string(),
            effective_quality: step.frame.quality,
            progressive: step.frame.progressive,
            cumulative_ssim2: step.cumulative_ssim2,
            report: step.report.clone(),
        });
        frames.push(&step.frame.rgb);
    }

    let final_step = steps.last().expect("steps is non-empty");
    let final_ext = final_step.frame.format.extension();
    let final_output_path = out_dir.join(format!("chain_final.{}", final_ext));
    fs::write(&final_output_path, &final_step.frame.bytes)
        .with_context(|| format!("failed to write {}", final_output_path.display()))?;

    let recipe = ChainRecipe::new(steps.iter().map(|s| s.op.clone()).collect());
    let recipe_path = out_dir.join("recipe.json");
    fs::write(&recipe_path, recipe.to_json_pretty()?).context("failed to write recipe.json")?;

    let manifest = ChainExportManifest {
        source: source_report.clone(),
        steps: manifest_steps,
    };
    let manifest_path = out_dir.join("manifest.json");
    let manifest_json = serde_json::to_string_pretty(&manifest)?;
    fs::write(&manifest_path, manifest_json).context("failed to write manifest.json")?;

    let contact_sheet_path = out_dir.join("contact_sheet.jpg");
    write_contact_sheet_frames(&contact_sheet_path, &frames)?;

    let decay_gif_path = out_dir.join("decay.gif");
    write_decay_gif_frames(&decay_gif_path, &frames)?;

    Ok(ExportSummary {
        out_dir: out_dir.to_path_buf(),
        timeline_dir,
        manifest_path,
        contact_sheet_path,
        decay_gif_path,
        final_output_path,
    })
}

fn write_contact_sheet_frames(path: &Path, frames: &[&RgbImage]) -> Result<()> {
    let cols = 4u32.min(frames.len().max(1) as u32);
    let rows = (frames.len() as u32).div_ceil(cols).max(1);
    let cell = 240u32;
    let pad = 12u32;
    let sheet_w = cols * cell + (cols + 1) * pad;
    let sheet_h = rows * cell + (rows + 1) * pad;

    let bg = Rgb([18u8, 18, 22]);
    let mut canvas = RgbImage::from_pixel(sheet_w, sheet_h, bg);

    for (i, frame) in frames.iter().enumerate() {
        let col = (i as u32) % cols;
        let row = (i as u32) / cols;
        let thumb = resize_cap_long_edge(frame, cell, ResampleFilter::Lanczos, true)?;
        let (tw, th) = thumb.dimensions();
        let ox = pad + col * (cell + pad) + (cell.saturating_sub(tw)) / 2;
        let oy = pad + row * (cell + pad) + (cell.saturating_sub(th)) / 2;

        for (x, y, p) in thumb.enumerate_pixels() {
            if ox + x < sheet_w && oy + y < sheet_h {
                canvas.put_pixel(ox + x, oy + y, *p);
            }
        }
    }

    let encoded = roundtrip_jpeg(&canvas, 88, true)?;
    fs::write(path, &encoded.bytes).context("failed to write contact_sheet.jpg")?;
    Ok(())
}

fn write_decay_gif_frames(path: &Path, frames: &[&RgbImage]) -> Result<()> {
    let Some(first_frame) = frames.first() else {
        return Ok(());
    };
    let canvas_max = 420u32;
    let first = resize_cap_long_edge(first_frame, canvas_max, ResampleFilter::Lanczos, false)?;
    let (gw, gh) = (first.width().max(1), first.height().max(1));
    let gw16 = gw as u16;
    let gh16 = gh as u16;

    let mut file = File::create(path).context("failed to create decay.gif")?;
    let mut encoder = gif::Encoder::new(&mut file, gw16, gh16, &[])
        .context("failed to initialize GIF encoder")?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .context("failed to set GIF repeat")?;

    for frame_img in frames {
        let fitted = fit_into_box(frame_img, gw, gh)?;
        let raw = fitted.into_raw();
        let mut frame = gif::Frame::from_rgb_speed(gw16, gh16, &raw, 10);
        frame.delay = 60; // 60 * 10ms = 600ms
        encoder
            .write_frame(&frame)
            .context("failed to write GIF frame")?;
    }

    Ok(())
}

fn fit_into_box(img: &RgbImage, target_w: u32, target_h: u32) -> Result<RgbImage> {
    let (w, h) = img.dimensions();
    if w == target_w && h == target_h {
        return Ok(img.clone());
    }
    let scale = (target_w as f64 / w as f64).min(target_h as f64 / h as f64);
    let nw = ((w as f64 * scale).round() as u32).clamp(1, target_w);
    let nh = ((h as f64 * scale).round() as u32).clamp(1, target_h);
    let resized = crate::resample::resize_exact(img, nw, nh, ResampleFilter::Bilinear)?;

    let mut canvas = RgbImage::from_pixel(target_w, target_h, Rgb([14, 14, 16]));
    let ox = (target_w - nw) / 2;
    let oy = (target_h - nh) / 2;
    for (x, y, p) in resized.enumerate_pixels() {
        canvas.put_pixel(ox + x, oy + y, *p);
    }
    Ok(canvas)
}

/// Renders a Swiss darkroom side-by-side Forensic Proof PNG (`ORIGINAL` | `PROCESSED`)
/// with a calibrated dark footer strip containing SSIMULACRA2, dimensions, payload delta,
/// quality, blockiness, and DNA recipe fingerprint.
pub fn render_forensic_proof(
    original: &RgbImage,
    processed: &RgbImage,
    orig_report: &ForensicReport,
    proc_report: &ForensicReport,
    dna_code: &str,
) -> Result<RgbImage> {
    let pad = 24u32;
    let gap = 16u32;
    let header_h = 34u32;
    let footer_h = 74u32;
    let tile_w = 560u32;
    let aspect = (original.height() as f64 / original.width().max(1) as f64).clamp(0.4, 1.8);
    let tile_h = ((tile_w as f64 * aspect).round() as u32).clamp(240, 720);

    let total_w = pad * 2 + tile_w * 2 + gap;
    let total_h = pad + header_h + tile_h + footer_h + pad;
    let mut canvas = RgbImage::from_pixel(total_w, total_h, Rgb([5, 5, 5]));

    // Draw subtle 1px panel frame around content
    let orig_fit = fit_into_box(original, tile_w, tile_h)?;
    let proc_fit = fit_into_box(processed, tile_w, tile_h)?;

    let left_x = pad;
    let right_x = pad + tile_w + gap;
    let img_y = pad + header_h;

    for (x, y, p) in orig_fit.enumerate_pixels() {
        canvas.put_pixel(left_x + x, img_y + y, *p);
    }
    for (x, y, p) in proc_fit.enumerate_pixels() {
        canvas.put_pixel(right_x + x, img_y + y, *p);
    }

    // Hairline divider above footer
    let footer_y = img_y + tile_h + 14;
    for x in pad..(total_w - pad) {
        canvas.put_pixel(x, footer_y, Rgb([28, 28, 32]));
    }

    if let (Some(bold), Some(reg)) = (proof_bold_font(), proof_regular_font()) {
        use ab_glyph::PxScale;
        draw_proof_text(
            &mut canvas,
            &bold,
            PxScale::from(14.0),
            left_x as f32,
            (pad + 8) as f32,
            "ORIGINAL SOURCE",
            [163, 163, 173],
        );
        draw_proof_text(
            &mut canvas,
            &bold,
            PxScale::from(14.0),
            right_x as f32,
            (pad + 8) as f32,
            "PROCESSED OUTPUT",
            [157, 130, 214],
        );

        let ssim = proc_report
            .ssimulacra2
            .map(|v| format!("{:.1}", v))
            .unwrap_or_else(|| "—".to_string());
        let q = proc_report
            .q_luma
            .map(|v| format!("Q{}", v))
            .unwrap_or_else(|| "—".to_string());
        let orig_kb = orig_report.file_bytes as f64 / 1024.0;
        let proc_kb = proc_report.file_bytes as f64 / 1024.0;
        let line1 = format!(
            "CRUST v2.3 FORENSIC PROOF  ·  SSIM2 {}  ·  {}x{}  ·  {:.1} KB -> {:.1} KB  ·  {}  ·  BLOCK {:.2}",
            ssim, proc_report.width, proc_report.height, orig_kb, proc_kb, q, proc_report.blockiness
        );
        draw_proof_text(
            &mut canvas,
            &bold,
            PxScale::from(15.0),
            left_x as f32,
            (footer_y + 12) as f32,
            &line1,
            [232, 232, 234],
        );

        let short_dna: String = if dna_code.len() > 78 {
            format!("{}...", &dna_code[..75])
        } else {
            dna_code.to_string()
        };
        let line2 = format!("DNA: {}", short_dna);
        draw_proof_text(
            &mut canvas,
            &reg,
            PxScale::from(13.0),
            left_x as f32,
            (footer_y + 36) as f32,
            &line2,
            [104, 104, 115],
        );
    }

    Ok(canvas)
}

/// Generates a crisp 800×600 darkroom test chart (smooth sky gradient, 4:2:0 chroma saturation
/// bars, high-frequency 8px checkerboard for DCT ringing, and a radial sunburst) with zero font overhead.
pub fn generate_sample_crust_image() -> RgbImage {
    let (w, h) = (800u32, 600u32);
    let mut img = RgbImage::new(w, h);

    for y in 0..h {
        let ny = y as f32 / h as f32;
        for x in 0..w {
            let (mut r, mut g, mut b) = if ny < 0.62 {
                let t = ny / 0.62;
                (
                    (28.0 + t * 185.0) as u8,
                    (34.0 + t * 96.0) as u8,
                    (74.0 + (1.0 - t) * 110.0) as u8,
                )
            } else {
                let t = (ny - 0.62) / 0.38;
                (
                    (24.0 + t * 18.0) as u8,
                    (24.0 + t * 18.0) as u8,
                    (28.0 + t * 22.0) as u8,
                )
            };

            // Sharp high-frequency chroma bars along bottom band (exposes 4:2:0 subsampling)
            if (500..560).contains(&y) && (40..760).contains(&x) {
                let bar = ((x - 40) / 90) % 8;
                let cols: [[u8; 3]; 8] = [
                    [235, 52, 52],
                    [240, 168, 36],
                    [235, 225, 48],
                    [52, 196, 98],
                    [44, 178, 224],
                    [82, 92, 232],
                    [168, 72, 218],
                    [238, 238, 242],
                ];
                let c = cols[bar as usize];
                r = c[0];
                g = c[1];
                b = c[2];
            }

            // Crisp glowing sun disc
            let dx = x as f32 - 580.0;
            let dy = y as f32 - 190.0;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < 74.0 {
                r = 250;
                g = 224;
                b = 160;
            } else if dist < 96.0 {
                let glow = 1.0 - (dist - 74.0) / 22.0;
                r = (r as f32 + glow * 85.0).min(255.0) as u8;
                g = (g as f32 + glow * 60.0).min(255.0) as u8;
                b = (b as f32 + glow * 25.0).min(255.0) as u8;
            }

            // Fine 8px checkerboard patch in upper-left (exposes DCT ringing & blockiness)
            if (40..168).contains(&x) && (40..168).contains(&y) {
                let checker = ((x / 8) + (y / 8)) % 2 == 0;
                if checker {
                    r = 240;
                    g = 240;
                    b = 244;
                } else {
                    r = 16;
                    g = 16;
                    b = 20;
                }
            }

            img.put_pixel(x, y, image::Rgb([r, g, b]));
        }
    }

    // High-contrast stepped luma ramp across middle band (exposes posterization & banding)
    for y in 235..295 {
        for x in 40..440 {
            let step = ((x - 40) / 50) as u8;
            let v = 24u8.saturating_add(step.saturating_mul(31));
            img.put_pixel(x, y, image::Rgb([v, v, v]));
        }
    }
    img
}

fn proof_bold_font() -> Option<ab_glyph::FontRef<'static>> {
    ab_glyph::FontRef::try_from_slice(include_bytes!("../../../assets/fonts/IBMPlexSans-Bold.ttf"))
        .ok()
}

fn proof_regular_font() -> Option<ab_glyph::FontRef<'static>> {
    ab_glyph::FontRef::try_from_slice(include_bytes!(
        "../../../assets/fonts/IBMPlexSans-Regular.ttf"
    ))
    .ok()
}

fn draw_proof_text(
    img: &mut RgbImage,
    font: &ab_glyph::FontRef<'_>,
    scale: ab_glyph::PxScale,
    x: f32,
    y: f32,
    text: &str,
    color: [u8; 3],
) {
    use ab_glyph::{point, Font, ScaleFont};
    let scaled = font.as_scaled(scale);
    let mut caret = x;
    let baseline = y + scaled.ascent();
    let (w, h) = img.dimensions();
    let mut prev: Option<ab_glyph::GlyphId> = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            caret += scaled.kern(p, gid);
        }
        prev = Some(gid);
        let glyph = gid.with_scale_and_position(scale, point(caret, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                if px >= 0 && py >= 0 && (px as u32) < w && (py as u32) < h {
                    let a = cov.clamp(0.0, 1.0);
                    let dst = img.get_pixel_mut(px as u32, py as u32);
                    for c in 0..3 {
                        dst[c] = (dst[c] as f32 * (1.0 - a) + color[c] as f32 * a).round() as u8;
                    }
                }
            });
        }
        caret += scaled.h_advance(gid);
    }
}

/// Export a 2-second looping horizontal Split-Wipe GIF revealing `original` -> `processed`
/// with a crisp 1px darkroom white divider line.
pub fn export_split_wipe_gif(
    original: &RgbImage,
    processed: &RgbImage,
    out_path: &Path,
) -> Result<()> {
    let canvas_max = 460u32;
    let orig_base = resize_cap_long_edge(original, canvas_max, ResampleFilter::Lanczos, false)?;
    let (gw, gh) = (orig_base.width().max(2), orig_base.height().max(2));
    let proc_base = fit_into_box(processed, gw, gh)?;

    let gw16 = gw as u16;
    let gh16 = gh as u16;
    let mut file = File::create(out_path).context("failed to create split-wipe GIF")?;
    let mut encoder = gif::Encoder::new(&mut file, gw16, gh16, &[])
        .context("failed to initialize split-wipe GIF encoder")?;
    encoder
        .set_repeat(gif::Repeat::Infinite)
        .context("failed to set split-wipe GIF repeat")?;

    // 24 smooth frames: 12 sweep right -> 12 sweep back
    let total_frames = 24usize;
    for i in 0..total_frames {
        let phase = i as f32 / total_frames as f32;
        let t = 0.5 - 0.5 * (phase * std::f32::consts::TAU).cos(); // smooth 0 -> 1 -> 0
        let split_x = ((t * gw as f32).round() as u32).min(gw.saturating_sub(1));

        let mut composed = RgbImage::new(gw, gh);
        for y in 0..gh {
            for x in 0..gw {
                let px = if x == split_x {
                    Rgb([240, 240, 244])
                } else if x < split_x {
                    *orig_base.get_pixel(x, y)
                } else {
                    *proc_base.get_pixel(x, y)
                };
                composed.put_pixel(x, y, px);
            }
        }

        let raw = composed.into_raw();
        let mut frame = gif::Frame::from_rgb_speed(gw16, gh16, &raw, 10);
        frame.delay = 8; // 8 * 10ms = 80ms (~1.92s full loop)
        encoder
            .write_frame(&frame)
            .context("failed to write split-wipe GIF frame")?;
    }
    Ok(())
}
