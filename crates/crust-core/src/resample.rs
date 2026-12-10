use anyhow::{Context, Result};
use fast_image_resize::images::Image as FrImage;
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use image::{imageops, Rgb, RgbImage};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResampleFilter {
    Lanczos,
    Bicubic,
    Bilinear,
    Nearest,
}

impl ResampleFilter {
    fn to_alg(self) -> ResizeAlg {
        match self {
            ResampleFilter::Lanczos => ResizeAlg::Convolution(FilterType::Lanczos3),
            ResampleFilter::Bicubic => ResizeAlg::Convolution(FilterType::CatmullRom),
            ResampleFilter::Bilinear => ResizeAlg::Convolution(FilterType::Bilinear),
            ResampleFilter::Nearest => ResizeAlg::Nearest,
        }
    }
}

/// Resize an `RgbImage` to exact target dimensions using `fast_image_resize`.
pub fn resize_exact(
    img: &RgbImage,
    dst_width: u32,
    dst_height: u32,
    filter: ResampleFilter,
) -> Result<RgbImage> {
    let dst_w = dst_width.max(1);
    let dst_h = dst_height.max(1);
    let (src_w, src_h) = img.dimensions();
    if src_w == dst_w && src_h == dst_h {
        return Ok(img.clone());
    }

    let src_image = FrImage::from_vec_u8(src_w, src_h, img.as_raw().clone(), PixelType::U8x3)
        .context("failed to build fast_image_resize source buffer")?;
    let mut dst_image = FrImage::new(dst_w, dst_h, PixelType::U8x3);

    let mut resizer = Resizer::new();
    let options = ResizeOptions::new().resize_alg(filter.to_alg());
    resizer
        .resize(&src_image, &mut dst_image, &options)
        .context("fast_image_resize failed")?;

    RgbImage::from_raw(dst_w, dst_h, dst_image.into_vec())
        .context("failed to construct RgbImage from resized buffer")
}

/// Scale proportionally so the longest edge equals `max_dim`.
/// If `!allow_upscale` and `max(width, height) <= max_dim`, returns `img` unchanged.
pub fn resize_cap_long_edge(
    img: &RgbImage,
    max_dim: u32,
    filter: ResampleFilter,
    allow_upscale: bool,
) -> Result<RgbImage> {
    let (w, h) = img.dimensions();
    let long_edge = w.max(h);
    if long_edge == 0 || max_dim == 0 {
        return Ok(img.clone());
    }
    if !allow_upscale && long_edge <= max_dim {
        return Ok(img.clone());
    }
    if long_edge == max_dim {
        return Ok(img.clone());
    }

    let scale = max_dim as f64 / long_edge as f64;
    let new_w = ((w as f64 * scale).round() as u32).max(1);
    let new_h = ((h as f64 * scale).round() as u32).max(1);
    resize_exact(img, new_w, new_h, filter)
}

/// Simulate mobile Device Pixel Ratio (DPR) viewport scaling (e.g., 1.5x, 2.0x, 3.0x)
/// using Bilinear interpolation, capped at 3200px to avoid excessive memory on huge inputs.
pub fn apply_dpr_scale(img: &RgbImage, dpr: f32) -> Result<RgbImage> {
    if dpr <= 0.1 || (dpr - 1.0).abs() < 0.01 {
        return Ok(img.clone());
    }
    let (w, h) = img.dimensions();
    let max_canvas = 3200.0f64;
    let mut scale = dpr as f64;
    let long_edge = w.max(h) as f64;
    if long_edge * scale > max_canvas {
        scale = (max_canvas / long_edge).max(1.0);
    }
    let nw = ((w as f64 * scale).round() as u32).max(1);
    let nh = ((h as f64 * scale).round() as u32).max(1);
    resize_exact(img, nw, nh, ResampleFilter::Bilinear)
}

/// Embed an image inside a dark phone viewport canvas matching `aspect = [aspect_w, aspect_h]`
/// (for example `[9, 19]`), adding top/bottom letterboxing bars when the image is wider than the viewport.
pub fn apply_letterbox_aspect(img: &RgbImage, aspect_w: u32, aspect_h: u32) -> RgbImage {
    if aspect_w == 0 || aspect_h == 0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    let target_h = ((w as f64) * (aspect_h as f64) / (aspect_w as f64)).round() as u32;
    if target_h <= h {
        return img.clone();
    }

    let mut canvas = RgbImage::from_pixel(w, target_h, Rgb([12, 12, 14]));
    let offset_y = (target_h - h) / 2;
    for (x, y, p) in img.enumerate_pixels() {
        canvas.put_pixel(x, offset_y + y, *p);
    }
    canvas
}

/// Crop 1px off one edge (`0=top, 1=bottom, 2=left, 3=right`) and resample back
/// to the original dimensions using Bilinear. Misaligns the 8x8 DCT grid.
pub fn crop_1px_slip(img: &RgbImage, edge: u8) -> Result<RgbImage> {
    let (w, h) = img.dimensions();
    if w <= 2 || h <= 2 {
        return Ok(img.clone());
    }

    let (x, y, cw, ch) = match edge % 4 {
        0 => (0, 1, w, h - 1), // top
        1 => (0, 0, w, h - 1), // bottom
        2 => (1, 0, w - 1, h), // left
        _ => (0, 0, w - 1, h), // right
    };

    let cropped = imageops::crop_imm(img, x, y, cw, ch).to_image();
    resize_exact(&cropped, w, h, ResampleFilter::Bilinear)
}

/// Crop `trim_px` off the bottom edge (e.g. 20px attribution banner where 20 mod 8 = 4),
/// leaving the cropped dimensions so the vertical 8x8 DCT grid is permanently shifted.
pub fn crop_bottom_banner(img: &RgbImage, trim_px: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    if trim_px == 0 || h <= trim_px + 8 {
        return img.clone();
    }
    imageops::crop_imm(img, 0, 0, w, h - trim_px).to_image()
}
