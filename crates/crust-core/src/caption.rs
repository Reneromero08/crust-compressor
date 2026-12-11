use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};

const FONT_BOLD_BYTES: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSans-Bold.ttf");
const FONT_REG_BYTES: &[u8] = include_bytes!("../../../assets/fonts/IBMPlexSans-Regular.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionStyle {
    #[default]
    TopBar,
    ImpactOverlay,
}

impl CaptionStyle {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptionStyle::TopBar => "topbar",
            CaptionStyle::ImpactOverlay => "impact",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionFont {
    Impact,
    #[default]
    Bold,
    Arial,
    Serif,
}

impl CaptionFont {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptionFont::Impact => "Impact",
            CaptionFont::Bold => "Bold",
            CaptionFont::Arial => "Arial",
            CaptionFont::Serif => "Serif",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaptionSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl CaptionSize {
    pub fn as_str(self) -> &'static str {
        match self {
            CaptionSize::Small => "S",
            CaptionSize::Medium => "M",
            CaptionSize::Large => "L",
        }
    }

    pub fn multiplier(self) -> f32 {
        match self {
            CaptionSize::Small => 0.78,
            CaptionSize::Medium => 1.0,
            CaptionSize::Large => 1.28,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AspectCrop {
    #[default]
    Original,
    Square1x1,
    Portrait4x5,
}

impl AspectCrop {
    pub fn as_str(self) -> &'static str {
        match self {
            AspectCrop::Original => "Orig",
            AspectCrop::Square1x1 => "1:1",
            AspectCrop::Portrait4x5 => "4:5",
        }
    }
}

/// Center-crop an image to the requested aspect ratio.
pub fn apply_aspect_crop(img: &RgbImage, crop: AspectCrop) -> RgbImage {
    let (w, h) = img.dimensions();
    let target_ratio = match crop {
        AspectCrop::Original => return img.clone(),
        AspectCrop::Square1x1 => 1.0_f64,
        AspectCrop::Portrait4x5 => 0.8_f64,
    };
    let cur_ratio = w as f64 / h.max(1) as f64;
    let (cw, ch) = if cur_ratio > target_ratio {
        (((h as f64) * target_ratio).round() as u32, h)
    } else {
        (w, ((w as f64) / target_ratio).round() as u32)
    };
    let cw = cw.clamp(8, w);
    let ch = ch.clamp(8, h);
    let x0 = (w - cw) / 2;
    let y0 = (h - ch) / 2;
    let mut out = RgbImage::new(cw, ch);
    for y in 0..ch {
        for x in 0..cw {
            out.put_pixel(x, y, *img.get_pixel(x0 + x, y0 + y));
        }
    }
    out
}

/// Bake a meme caption (White Top Bar or Impact Overlay) and optional aspect crop into an image.
pub fn apply_caption_bake(
    img: &RgbImage,
    text: &str,
    style: CaptionStyle,
    font_choice: CaptionFont,
    size: CaptionSize,
    crop: AspectCrop,
) -> RgbImage {
    let cropped = apply_aspect_crop(img, crop);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return cropped;
    }

    let font_bytes = match font_choice {
        CaptionFont::Impact | CaptionFont::Bold => FONT_BOLD_BYTES,
        CaptionFont::Arial | CaptionFont::Serif => FONT_REG_BYTES,
    };
    let Ok(font) = FontRef::try_from_slice(font_bytes) else {
        return cropped;
    };

    let (w, h) = cropped.dimensions();
    let horiz_scale = match font_choice {
        CaptionFont::Impact => 0.82_f32,
        CaptionFont::Serif => 1.04_f32,
        _ => 1.0_f32,
    };

    match style {
        CaptionStyle::TopBar => {
            let px_h = ((w as f32) * 0.056 * size.multiplier()).clamp(16.0, 96.0);
            let scale = PxScale {
                x: px_h * horiz_scale,
                y: px_h,
            };
            let max_text_w = (w as f32 * 0.90).max(40.0);
            let lines = wrap_text(&font, scale, trimmed, max_text_w);
            let line_h = (px_h * 1.18).ceil() as u32;
            let pad_y = (px_h * 0.55).ceil() as u32;
            let bar_h = (lines.len() as u32 * line_h + pad_y * 2).max(28);

            let mut out = RgbImage::from_pixel(w, h + bar_h, Rgb([255, 255, 255]));
            for y in 0..h {
                for x in 0..w {
                    out.put_pixel(x, y + bar_h, *cropped.get_pixel(x, y));
                }
            }

            let mut cursor_y = pad_y as f32;
            for line in &lines {
                let lw = measure_line_width(&font, scale, line);
                let x0 = ((w as f32 - lw) * 0.5).max(8.0);
                draw_text_line(
                    &mut out,
                    &font,
                    scale,
                    x0,
                    cursor_y,
                    line,
                    [15, 15, 18],
                    None,
                );
                cursor_y += line_h as f32;
            }
            out
        }
        CaptionStyle::ImpactOverlay => {
            let mut out = cropped;
            let px_h = ((w as f32) * 0.082 * size.multiplier()).clamp(20.0, 118.0);
            let scale = PxScale {
                x: px_h * horiz_scale,
                y: px_h,
            };
            let max_text_w = (w as f32 * 0.92).max(40.0);
            let stroke_r = (px_h * 0.075).round().clamp(2.0, 6.0) as i32;
            let upper = trimmed.to_uppercase();

            if let Some((top_raw, bot_raw)) = upper.split_once('|') {
                let top_lines = wrap_text(&font, scale, top_raw.trim(), max_text_w);
                let bot_lines = wrap_text(&font, scale, bot_raw.trim(), max_text_w);
                let line_h = px_h * 1.08;
                let mut ty = (h as f32 * 0.04).max(8.0);
                for line in &top_lines {
                    let lw = measure_line_width(&font, scale, line);
                    let x0 = ((w as f32 - lw) * 0.5).max(8.0);
                    draw_text_line(
                        &mut out,
                        &font,
                        scale,
                        x0,
                        ty,
                        line,
                        [255, 255, 255],
                        Some(([0, 0, 0], stroke_r)),
                    );
                    ty += line_h;
                }
                let total_bot = bot_lines.len() as f32 * line_h;
                let mut by = (h as f32 - total_bot - (h as f32 * 0.04).max(10.0)).max(8.0);
                for line in &bot_lines {
                    let lw = measure_line_width(&font, scale, line);
                    let x0 = ((w as f32 - lw) * 0.5).max(8.0);
                    draw_text_line(
                        &mut out,
                        &font,
                        scale,
                        x0,
                        by,
                        line,
                        [255, 255, 255],
                        Some(([0, 0, 0], stroke_r)),
                    );
                    by += line_h;
                }
            } else {
                let lines = wrap_text(&font, scale, &upper, max_text_w);
                let line_h = px_h * 1.08;
                let total_h = lines.len() as f32 * line_h;
                let mut by = (h as f32 - total_h - (h as f32 * 0.045).max(10.0)).max(8.0);
                for line in &lines {
                    let lw = measure_line_width(&font, scale, line);
                    let x0 = ((w as f32 - lw) * 0.5).max(8.0);
                    draw_text_line(
                        &mut out,
                        &font,
                        scale,
                        x0,
                        by,
                        line,
                        [255, 255, 255],
                        Some(([0, 0, 0], stroke_r)),
                    );
                    by += line_h;
                }
            }
            out
        }
    }
}

/// Draw a single line of anti-aliased text onto `img` (used by both caption baking and proof sheets).
#[allow(clippy::too_many_arguments)]
pub fn draw_text_line(
    img: &mut RgbImage,
    font: &FontRef<'_>,
    scale: PxScale,
    x0: f32,
    y0: f32,
    text: &str,
    fg: [u8; 3],
    outline: Option<([u8; 3], i32)>,
) {
    let scaled = font.as_scaled(scale);
    let baseline_y = y0 + scaled.ascent();

    if let Some((stroke_col, radius)) = outline {
        let mut pen_x = x0;
        let mut prev_id = None;
        for ch in text.chars() {
            let gid = scaled.glyph_id(ch);
            if let Some(prev) = prev_id {
                pen_x += scaled.kern(prev, gid);
            }
            let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline_y));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                outlined.draw(|gx, gy, cov| {
                    if cov < 0.12 {
                        return;
                    }
                    let cx = bounds.min.x as i32 + gx as i32;
                    let cy = bounds.min.y as i32 + gy as i32;
                    for dy in -radius..=radius {
                        for dx in -radius..=radius {
                            if dx * dx + dy * dy <= radius * radius + 1 {
                                blend_pixel(img, cx + dx, cy + dy, stroke_col, cov);
                            }
                        }
                    }
                });
            }
            pen_x += scaled.h_advance(gid);
            prev_id = Some(gid);
        }
    }

    let mut pen_x = x0;
    let mut prev_id = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(prev) = prev_id {
            pen_x += scaled.kern(prev, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(pen_x, baseline_y));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            outlined.draw(|gx, gy, cov| {
                if cov <= 0.01 {
                    return;
                }
                let px = bounds.min.x as i32 + gx as i32;
                let py = bounds.min.y as i32 + gy as i32;
                blend_pixel(img, px, py, fg, cov);
            });
        }
        pen_x += scaled.h_advance(gid);
        prev_id = Some(gid);
    }
}

/// Helper to load the embedded IBM Plex Bold font for proof sheets.
pub fn embedded_bold_font() -> Option<FontRef<'static>> {
    FontRef::try_from_slice(FONT_BOLD_BYTES).ok()
}

/// Helper to load the embedded IBM Plex Regular font for proof sheets.
pub fn embedded_regular_font() -> Option<FontRef<'static>> {
    FontRef::try_from_slice(FONT_REG_BYTES).ok()
}

fn measure_line_width(font: &FontRef<'_>, scale: PxScale, text: &str) -> f32 {
    let scaled = font.as_scaled(scale);
    let mut w = 0.0_f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = scaled.glyph_id(ch);
        if let Some(p) = prev {
            w += scaled.kern(p, gid);
        }
        w += scaled.h_advance(gid);
        prev = Some(gid);
    }
    w
}

fn wrap_text(font: &FontRef<'_>, scale: PxScale, text: &str, max_w: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.split('\n') {
        let mut current = String::new();
        for word in para.split_whitespace() {
            let candidate = if current.is_empty() {
                word.to_string()
            } else {
                format!("{current} {word}")
            };
            if !current.is_empty() && measure_line_width(font, scale, &candidate) > max_w {
                lines.push(current);
                current = word.to_string();
            } else {
                current = candidate;
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    if lines.is_empty() {
        lines.push(text.to_string());
    }
    lines
}

fn blend_pixel(img: &mut RgbImage, x: i32, y: i32, fg: [u8; 3], alpha: f32) {
    if x < 0 || y < 0 {
        return;
    }
    let (ux, uy) = (x as u32, y as u32);
    if ux >= img.width() || uy >= img.height() {
        return;
    }
    let a = alpha.clamp(0.0, 1.0);
    let inv = 1.0 - a;
    let bg = img.get_pixel(ux, uy);
    let r = (fg[0] as f32 * a + bg[0] as f32 * inv).round() as u8;
    let g = (fg[1] as f32 * a + bg[1] as f32 * inv).round() as u8;
    let b = (fg[2] as f32 * a + bg[2] as f32 * inv).round() as u8;
    img.put_pixel(ux, uy, Rgb([r, g, b]));
}

/// Generates a crisp 800×600 darkroom test image (high-contrast edges, smooth skin/sky gradients,
/// chroma saturation bars, and sharp typography) ideal for immediate compression auditioning.
pub fn generate_sample_crust_image() -> RgbImage {
    let (w, h) = (800u32, 600u32);
    let mut img = RgbImage::new(w, h);

    for y in 0..h {
        let ny = y as f32 / h as f32;
        for x in 0..w {
            let nx = x as f32 / w as f32;
            // Warm sunset-to-slate sky gradient + dark studio floor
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

            // Crisp glowing sun disc + diagonal architectural grid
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

            // Fine 16px checkerboard patch in upper-left (exposes DCT ringing & Mosquito noise)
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

            let _ = nx;
            img.put_pixel(x, y, Rgb([r, g, b]));
        }
    }

    if let Some(bold) = embedded_bold_font() {
        draw_text_line(
            &mut img,
            &bold,
            PxScale::from(46.0),
            40.0,
            235.0,
            "CRUST TEST CHART",
            [250, 250, 252],
            Some(([10, 10, 14], 3)),
        );
        draw_text_line(
            &mut img,
            &bold,
            PxScale::from(22.0),
            40.0,
            296.0,
            "8x8 DCT RINGING · 4:2:0 CHROMA BLEED · SSIM2",
            [225, 225, 232],
            Some(([10, 10, 14], 2)),
        );
    }

    img
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caption_topbar_and_impact_bake_cleanly() {
        let base = generate_sample_crust_image();
        let top = apply_caption_bake(
            &base,
            "WHEN THE JPEG HITS GEN 16",
            CaptionStyle::TopBar,
            CaptionFont::Bold,
            CaptionSize::Medium,
            AspectCrop::Original,
        );
        assert_eq!(top.width(), base.width());
        assert!(top.height() > base.height());

        let sq = apply_caption_bake(
            &base,
            "TOP TEXT | BOTTOM TEXT",
            CaptionStyle::ImpactOverlay,
            CaptionFont::Impact,
            CaptionSize::Large,
            AspectCrop::Square1x1,
        );
        assert_eq!(sq.width(), sq.height());
    }
}
