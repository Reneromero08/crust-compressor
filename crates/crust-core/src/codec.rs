use anyhow::{anyhow, bail, Context, Result};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};
use jpeg_encoder::{ColorType, Encoder as JpegEncoder, SamplingFactor};
use serde::{Deserialize, Serialize};
use std::io::Cursor;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodecFormat {
    Jpeg,
    Webp,
    Avif,
    Png,
}

impl CodecFormat {
    pub fn extension(self) -> &'static str {
        match self {
            CodecFormat::Jpeg => "jpg",
            CodecFormat::Webp => "webp",
            CodecFormat::Avif => "avif",
            CodecFormat::Png => "png",
        }
    }
}

/// A frame that has undergone a real encode -> decode round-trip.
#[derive(Debug, Clone)]
pub struct EncodedFrame {
    pub rgb: RgbImage,
    pub bytes: Vec<u8>,
    pub format: CodecFormat,
    pub quality: u8,
    pub progressive: bool,
}

/// Alpha-composite an RGBA pixel over a solid RGB matte (default white for social platforms).
#[inline]
pub fn composite_rgba_pixel(r: u8, g: u8, b: u8, a: u8, matte: [u8; 3]) -> Rgb<u8> {
    if a == 255 {
        return Rgb([r, g, b]);
    }
    if a == 0 {
        return Rgb(matte);
    }
    let alpha = a as u32;
    let inv = 255 - alpha;
    let out_r = ((r as u32 * alpha + matte[0] as u32 * inv + 127) / 255) as u8;
    let out_g = ((g as u32 * alpha + matte[1] as u32 * inv + 127) / 255) as u8;
    let out_b = ((b as u32 * alpha + matte[2] as u32 * inv + 127) / 255) as u8;
    Rgb([out_r, out_g, out_b])
}

/// Flatten a `DynamicImage` to `RgbImage`, compositing alpha over white if present.
fn dynamic_to_rgb_flattened(dyn_img: DynamicImage) -> RgbImage {
    if !dyn_img.color().has_alpha() {
        return dyn_img.to_rgb8();
    }
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        out.put_pixel(
            x,
            y,
            composite_rgba_pixel(px[0], px[1], px[2], px[3], [255, 255, 255]),
        );
    }
    out
}

/// Inspect an ISO BMFF `ftyp` box and return all 4-byte brand tags (major + compatible).
fn parse_ftyp_brands(bytes: &[u8]) -> Option<Vec<[u8; 4]>> {
    if bytes.len() < 16 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let box_size = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize;
    let end = if box_size >= 16 {
        box_size.min(bytes.len())
    } else {
        bytes.len().min(64)
    };
    let mut brands = Vec::new();
    // Major brand at bytes[8..12]
    brands.push([bytes[8], bytes[9], bytes[10], bytes[11]]);
    // Compatible brands start at byte 16 in 4-byte chunks
    let mut offset = 16usize;
    while offset + 4 <= end {
        brands.push([
            bytes[offset],
            bytes[offset + 1],
            bytes[offset + 2],
            bytes[offset + 3],
        ]);
        offset += 4;
    }
    Some(brands)
}

fn is_avif_bytes(bytes: &[u8]) -> bool {
    parse_ftyp_brands(bytes).is_some_and(|brands| {
        brands
            .iter()
            .any(|b| b == b"avif" || b == b"avis" || b == b"MA1B" || b == b"MA1A")
    })
}

fn is_heic_bytes(bytes: &[u8]) -> bool {
    if is_avif_bytes(bytes) {
        return false;
    }
    parse_ftyp_brands(bytes).is_some_and(|brands| {
        brands
            .iter()
            .any(|b| b == b"heic" || b == b"heix" || b == b"hevc" || b == b"hevx" || b == b"mif1")
    })
}

/// Decode raw image bytes (JPEG, PNG, WebP, GIF, or AVIF) into an `RgbImage`,
/// automatically applying embedded EXIF orientation tags and flattening alpha over white.
pub fn decode_image_bytes(bytes: &[u8]) -> Result<RgbImage> {
    if is_avif_bytes(bytes) {
        return decode_avif_to_rgb(bytes);
    }
    if is_heic_bytes(bytes) {
        bail!("HEIC/HEIF input is not supported in this pure-Rust build; convert to PNG, JPEG, WebP, or AVIF first");
    }

    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .context("failed to guess image format")?;
    let mut decoder = reader
        .into_decoder()
        .context("failed to initialize image decoder")?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut dyn_img =
        DynamicImage::from_decoder(decoder).context("failed to decode image bytes")?;
    if orientation != Orientation::NoTransforms {
        dyn_img.apply_orientation(orientation);
    }
    Ok(dynamic_to_rgb_flattened(dyn_img))
}

fn decode_avif_to_rgb(bytes: &[u8]) -> Result<RgbImage> {
    let decoder = avif_decode::Decoder::from_avif(bytes)
        .map_err(|e| anyhow!("failed to parse AVIF container: {}", e))?;
    let decoded = decoder
        .to_image()
        .map_err(|e| anyhow!("failed to decode AVIF pixels: {}", e))?;

    match decoded {
        avif_decode::Image::Rgb8(img) => {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut out = RgbImage::new(w, h);
            for (i, px) in img.buf().iter().enumerate() {
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                out.put_pixel(x, y, Rgb([px.r, px.g, px.b]));
            }
            Ok(out)
        }
        avif_decode::Image::Rgba8(img) => {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut out = RgbImage::new(w, h);
            for (i, px) in img.buf().iter().enumerate() {
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                out.put_pixel(
                    x,
                    y,
                    composite_rgba_pixel(px.r, px.g, px.b, px.a, [255, 255, 255]),
                );
            }
            Ok(out)
        }
        avif_decode::Image::Rgb16(img) => {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut out = RgbImage::new(w, h);
            for (i, px) in img.buf().iter().enumerate() {
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                out.put_pixel(
                    x,
                    y,
                    Rgb([(px.r >> 8) as u8, (px.g >> 8) as u8, (px.b >> 8) as u8]),
                );
            }
            Ok(out)
        }
        avif_decode::Image::Rgba16(img) => {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut out = RgbImage::new(w, h);
            for (i, px) in img.buf().iter().enumerate() {
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                out.put_pixel(
                    x,
                    y,
                    composite_rgba_pixel(
                        (px.r >> 8) as u8,
                        (px.g >> 8) as u8,
                        (px.b >> 8) as u8,
                        (px.a >> 8) as u8,
                        [255, 255, 255],
                    ),
                );
            }
            Ok(out)
        }
        avif_decode::Image::Gray8(img) => {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut out = RgbImage::new(w, h);
            for (i, px) in img.buf().iter().enumerate() {
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                let v = px.value();
                out.put_pixel(x, y, Rgb([v, v, v]));
            }
            Ok(out)
        }
        avif_decode::Image::Gray16(img) => {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut out = RgbImage::new(w, h);
            for (i, px) in img.buf().iter().enumerate() {
                let x = (i as u32) % w;
                let y = (i as u32) / w;
                let v = (px.value() >> 8) as u8;
                out.put_pixel(x, y, Rgb([v, v, v]));
            }
            Ok(out)
        }
    }
}

/// Real JPEG encode (4:2:0 chroma subsampling, standard IJG quantization tables,
/// interleaved Huffman scans, baseline or progressive) followed immediately by a full decode.
///
/// Optimized Huffman tables are intentionally disabled: `jpeg-encoder` emits one scan
/// per component in that mode, and some decoders (including `image`/zune-jpeg) read only
/// the first scan. See the v1.3.1 changelog and the coloured round-trip regression test.
pub fn roundtrip_jpeg(img: &RgbImage, quality: u8, progressive: bool) -> Result<EncodedFrame> {
    let q = quality.clamp(5, 95);
    let (w, h) = img.dimensions();
    anyhow::ensure!(
        w <= u16::MAX as u32 && h <= u16::MAX as u32,
        "image dimensions {}x{} exceed JPEG 16-bit limit",
        w,
        h
    );

    let mut bytes = Vec::with_capacity((w * h / 4) as usize);
    let mut encoder = JpegEncoder::new(&mut bytes, q);
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder.set_progressive(progressive);
    // `jpeg-encoder` emits one scan per component when optimized Huffman tables
    // are enabled. Many decoders (including the `image` crate used here) only
    // decode the first scan, which corrupts 3-component images into green
    // stripes. Keep interleaved scans so every decoder sees correct colour.
    encoder.set_optimized_huffman_tables(false);
    encoder
        .encode(img.as_raw(), w as u16, h as u16, ColorType::Rgb)
        .context("failed to encode JPEG")?;

    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)
        .context("failed to decode round-tripped JPEG")?
        .to_rgb8();

    Ok(EncodedFrame {
        rgb: decoded,
        bytes,
        format: CodecFormat::Jpeg,
        quality: q,
        progressive,
    })
}

/// Real lossy VP8 WebP encode (via bundled libwebp) followed immediately by a full decode.
pub fn roundtrip_webp(img: &RgbImage, quality: u8) -> Result<EncodedFrame> {
    let q = quality.clamp(5, 95);
    let (w, h) = img.dimensions();

    let encoder = webp::Encoder::from_rgb(img.as_raw(), w, h);
    let webp_mem = encoder.encode(q as f32);
    let bytes = webp_mem.to_vec();

    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::WebP)
        .context("failed to decode round-tripped WebP")?
        .to_rgb8();

    Ok(EncodedFrame {
        rgb: decoded,
        bytes,
        format: CodecFormat::Webp,
        quality: q,
        progressive: false,
    })
}

/// Real lossy AV1/AVIF encode (pure Rust `ravif`) followed immediately by a full decode (`avif-decode` / `rav1d`).
pub fn roundtrip_avif(img: &RgbImage, quality: u8) -> Result<EncodedFrame> {
    let q = quality.clamp(5, 95);
    let (w, h) = img.dimensions();

    let pixels: Vec<rgb::RGB8> = img
        .pixels()
        .map(|p| rgb::RGB8::new(p.0[0], p.0[1], p.0[2]))
        .collect();
    let img_ref = ravif::Img::new(pixels.as_slice(), w as usize, h as usize);

    let encoded = ravif::Encoder::new()
        .with_quality(q as f32)
        .with_speed(8)
        .encode_rgb(img_ref)
        .map_err(|e| anyhow!("failed to encode AVIF: {}", e))?;

    let bytes = encoded.avif_file;
    let decoded = decode_avif_to_rgb(&bytes)?;

    Ok(EncodedFrame {
        rgb: decoded,
        bytes,
        format: CodecFormat::Avif,
        quality: q,
        progressive: false,
    })
}

/// Lossless PNG encode followed immediately by decode (for intermediate screenshot captures).
pub fn roundtrip_png(img: &RgbImage) -> Result<EncodedFrame> {
    let mut bytes = Vec::new();
    let dyn_img = DynamicImage::ImageRgb8(img.clone());
    dyn_img
        .write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)
        .context("failed to encode PNG")?;

    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::Png)
        .context("failed to decode round-tripped PNG")?
        .to_rgb8();

    Ok(EncodedFrame {
        rgb: decoded,
        bytes,
        format: CodecFormat::Png,
        quality: 100,
        progressive: false,
    })
}

/// Dispatch a real encode -> decode round-trip for the requested codec format.
pub fn roundtrip(
    img: &RgbImage,
    format: CodecFormat,
    quality: u8,
    progressive: bool,
) -> Result<EncodedFrame> {
    match format {
        CodecFormat::Jpeg => roundtrip_jpeg(img, quality, progressive),
        CodecFormat::Webp => roundtrip_webp(img, quality),
        CodecFormat::Avif => roundtrip_avif(img, quality),
        CodecFormat::Png => roundtrip_png(img),
    }
}

/// Binary-search JPEG quality (`5..=92`) to fit the encoded payload under `target_kb` kilobytes.
pub fn recompress_to_target_kb(
    img: &RgbImage,
    target_kb: u32,
    progressive: bool,
) -> Result<EncodedFrame> {
    let budget = (target_kb.max(2) as usize) * 1024;
    let mut lo: u8 = 5;
    let mut hi: u8 = 92;
    let mut best: Option<EncodedFrame> = None;

    while lo <= hi {
        let mid = lo + (hi - lo) / 2;
        let frame = roundtrip_jpeg(img, mid, progressive)?;
        if frame.bytes.len() <= budget {
            best = Some(frame);
            if mid == 92 {
                break;
            }
            lo = mid.saturating_add(1);
        } else {
            if mid <= 5 {
                if best.is_none() {
                    best = Some(frame);
                }
                break;
            }
            hi = mid.saturating_sub(1);
        }
    }

    match best {
        Some(f) => Ok(f),
        None => roundtrip_jpeg(img, 5, progressive),
    }
}

#[cfg(test)]
mod target_kb_tests {
    use super::*;

    #[test]
    fn target_kb_squeeze_respects_budget() {
        let img = crate::caption::generate_sample_crust_image();
        let squeezed = recompress_to_target_kb(&img, 25, false).expect("target kb");
        assert!(squeezed.bytes.len() <= 25 * 1024);
    }
}
