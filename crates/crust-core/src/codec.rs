use anyhow::{anyhow, bail, Context, Result};
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Rgb, RgbImage};
use jpeg_encoder::{ColorType, Encoder as JpegEncoder, QuantizationTableType, SamplingFactor};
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

/// Standard JPEG Annex K Luminance Quantization Table (Q50 baseline, row-major 8x8).
pub const IJG_LUMA_BASE: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// Build an 8x8 row-major luma quantization table for `quality` (1..=100) plus per-cell
/// interactive `bias` (`0.0..=1.0`, each unit adding up to +220 divisor pressure).
pub fn build_luma_dqt(quality: u8, bias: &[f32; 64]) -> [u16; 64] {
    let q = (quality as u32).clamp(1, 100);
    let scale = if q < 50 { 5000 / q } else { 200 - q * 2 };
    let mut table = [1u16; 64];
    for i in 0..64 {
        let base_val = ((IJG_LUMA_BASE[i] as u32 * scale + 50) / 100).clamp(1, 255) as f32;
        let extra = bias[i].clamp(0.0, 1.0) * 220.0;
        table[i] = (base_val + extra).round().clamp(1.0, 255.0) as u16;
    }
    table
}

/// Real JPEG encode -> decode round-trip using a custom 8x8 luma quantization table
/// (row-major 8x8 divisors clamped to 1..=255) and standard chroma quantization at `chroma_quality`.
pub fn roundtrip_jpeg_with_custom_dqt(
    img: &RgbImage,
    luma_table: &[u16; 64],
    chroma_quality: u8,
    progressive: bool,
) -> Result<EncodedFrame> {
    let q = chroma_quality.clamp(5, 95);
    let (w, h) = img.dimensions();
    anyhow::ensure!(
        w <= u16::MAX as u32 && h <= u16::MAX as u32,
        "image dimensions {}x{} exceed JPEG 16-bit limit",
        w,
        h
    );

    let mut clamped = [1u16; 64];
    for (i, &v) in luma_table.iter().enumerate() {
        clamped[i] = v.clamp(1, 255);
    }

    let mut bytes = Vec::with_capacity((w * h / 4) as usize);
    let mut encoder = JpegEncoder::new(&mut bytes, q);
    encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
    encoder.set_progressive(progressive);
    encoder.set_optimized_huffman_tables(false);
    encoder.set_quantization_tables(
        QuantizationTableType::Custom(Box::new(clamped)),
        QuantizationTableType::Default,
    );
    encoder
        .encode(img.as_raw(), w as u16, h as u16, ColorType::Rgb)
        .context("failed to encode JPEG with custom DQT")?;

    let decoded = image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg)
        .context("failed to decode custom-DQT JPEG")?
        .to_rgb8();

    Ok(EncodedFrame {
        rgb: decoded,
        bytes,
        format: CodecFormat::Jpeg,
        quality: q,
        progressive,
    })
}

/// Blend `processed` over `base` using a DAW-style Wet/Dry mix (`wet_pct` in `0..=100`)
/// and an optional normalized Spotlight Region Mask `[x, y, w, h]` (`0.0..=1.0`).
/// Pixels outside the spotlight box remain untouched from `base`.
pub fn blend_wet_dry_and_region(
    base: &RgbImage,
    processed: &RgbImage,
    wet_pct: u8,
    region: Option<[f32; 4]>,
) -> RgbImage {
    let wet = wet_pct.min(100);
    if wet == 100 && region.is_none() {
        return processed.clone();
    }
    let (pw, ph) = processed.dimensions();
    let aligned_base = if base.dimensions() == (pw, ph) {
        std::borrow::Cow::Borrowed(base)
    } else {
        match crate::resample::resize_exact(base, pw, ph, crate::resample::ResampleFilter::Bilinear)
        {
            Ok(resized) => std::borrow::Cow::Owned(resized),
            Err(_) => return processed.clone(),
        }
    };

    let alpha = wet as f32 / 100.0;
    let inv = 1.0 - alpha;
    let rect = region.map(|[rx, ry, rw, rh]| {
        let x0 = rx.clamp(0.0, 1.0);
        let y0 = ry.clamp(0.0, 1.0);
        let x1 = (x0 + rw.clamp(0.02, 1.0)).min(1.0);
        let y1 = (y0 + rh.clamp(0.02, 1.0)).min(1.0);
        (x0, y0, x1, y1)
    });

    let mut out = RgbImage::new(pw, ph);
    let fw = pw.max(1) as f32;
    let fh = ph.max(1) as f32;
    for y in 0..ph {
        let v = (y as f32 + 0.5) / fh;
        for x in 0..pw {
            let b = aligned_base.get_pixel(x, y);
            let inside = match rect {
                Some((x0, y0, x1, y1)) => {
                    let u = (x as f32 + 0.5) / fw;
                    u >= x0 && u <= x1 && v >= y0 && v <= y1
                }
                None => true,
            };
            if !inside || wet == 0 {
                out.put_pixel(x, y, *b);
            } else if wet == 100 {
                out.put_pixel(x, y, *processed.get_pixel(x, y));
            } else {
                let p = processed.get_pixel(x, y);
                let r = (b[0] as f32 * inv + p[0] as f32 * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let g = (b[1] as f32 * inv + p[1] as f32 * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let bl = (b[2] as f32 * inv + p[2] as f32 * alpha)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                out.put_pixel(x, y, Rgb([r, g, bl]));
            }
        }
    }
    out
}

const CRUST_DNA_META_KEY: &str = "CrustDNA";

fn png_crc32(chunk_type: &[u8; 4], data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in chunk_type.iter().chain(data.iter()) {
        crc ^= byte as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

/// Embed a `CRUST2-...` DNA code inside a JPEG byte stream using a standard `COM` (`0xFF 0xFE`) segment.
pub fn embed_crust_dna_jpeg(bytes: &[u8], dna: &str) -> Vec<u8> {
    let trimmed = dna.trim();
    if trimmed.is_empty() || bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return bytes.to_vec();
    }
    let payload = format!("{}:{}", CRUST_DNA_META_KEY, trimmed);
    let payload_bytes = payload.as_bytes();
    if payload_bytes.len() > 65500 {
        return bytes.to_vec();
    }
    let seg_len = (payload_bytes.len() + 2) as u16;
    let mut out = Vec::with_capacity(bytes.len() + 4 + payload_bytes.len());
    out.extend_from_slice(&bytes[..2]); // SOI
    out.push(0xFF);
    out.push(0xFE); // COM marker
    out.extend_from_slice(&seg_len.to_be_bytes());
    out.extend_from_slice(payload_bytes);
    out.extend_from_slice(&bytes[2..]);
    out
}

/// Embed a `CRUST2-...` DNA code inside a PNG byte stream as a `tEXt` chunk (`CrustDNA\0CRUST2-...`)
/// inserted right before `IEND`.
pub fn embed_crust_dna_png(bytes: &[u8], dna: &str) -> Vec<u8> {
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    let trimmed = dna.trim();
    if trimmed.is_empty() || bytes.len() < 20 || &bytes[..8] != PNG_SIG {
        return bytes.to_vec();
    }

    // Locate IEND chunk
    let mut pos = 8usize;
    let mut iend_pos = None;
    while pos + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
            as usize;
        let ctype = &bytes[pos + 4..pos + 8];
        if ctype == b"IEND" {
            iend_pos = Some(pos);
            break;
        }
        let next = pos.saturating_add(12).saturating_add(len);
        if next > bytes.len() {
            break;
        }
        pos = next;
    }

    let Some(insert_at) = iend_pos else {
        return bytes.to_vec();
    };

    let mut data = Vec::with_capacity(CRUST_DNA_META_KEY.len() + 1 + trimmed.len());
    data.extend_from_slice(CRUST_DNA_META_KEY.as_bytes());
    data.push(0);
    data.extend_from_slice(trimmed.as_bytes());

    let ctype = b"tEXt";
    let crc = png_crc32(ctype, &data);

    let mut out = Vec::with_capacity(bytes.len() + 12 + data.len());
    out.extend_from_slice(&bytes[..insert_at]);
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(ctype);
    out.extend_from_slice(&data);
    out.extend_from_slice(&crc.to_be_bytes());
    out.extend_from_slice(&bytes[insert_at..]);
    out
}

/// Embed a `CRUST2-...` DNA code into an encoded image buffer when supported (JPEG `COM`, PNG `tEXt`).
pub fn embed_crust_dna(bytes: &[u8], format: CodecFormat, dna: &str) -> Vec<u8> {
    match format {
        CodecFormat::Jpeg => embed_crust_dna_jpeg(bytes, dna),
        CodecFormat::Png => embed_crust_dna_png(bytes, dna),
        CodecFormat::Webp | CodecFormat::Avif => bytes.to_vec(),
    }
}

fn find_valid_dna_token(text: &str) -> Option<String> {
    let start = text.find("CRUST2-")?;
    let candidate: String = text[start..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if crate::chain::ChainRecipe::from_dna_code(&candidate).is_ok() {
        Some(candidate)
    } else {
        None
    }
}

/// Extract an embedded `CRUST2-...` DNA recipe code from JPEG (`COM`) or PNG (`tEXt`) image bytes.
pub fn extract_crust_dna_from_bytes(bytes: &[u8]) -> Option<String> {
    // 1. JPEG COM segments (0xFF 0xFE)
    if bytes.len() >= 4 && bytes[0] == 0xFF && bytes[1] == 0xD8 {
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
                // EOI or SOS (scan data begins)
                break;
            }
            if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
                continue;
            }
            if i + 2 > bytes.len() {
                break;
            }
            let seg_len = u16::from_be_bytes([bytes[i], bytes[i + 1]]) as usize;
            if seg_len < 2 || i + seg_len > bytes.len() {
                break;
            }
            if marker == 0xFE {
                let payload = &bytes[i + 2..i + seg_len];
                if let Ok(s) = std::str::from_utf8(payload) {
                    if let Some(code) = find_valid_dna_token(s) {
                        return Some(code);
                    }
                }
            }
            i += seg_len;
        }
    }

    // 2. PNG tEXt chunks
    const PNG_SIG: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    if bytes.len() >= 20 && &bytes[..8] == PNG_SIG {
        let mut pos = 8usize;
        while pos + 12 <= bytes.len() {
            let len =
                u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                    as usize;
            let ctype = &bytes[pos + 4..pos + 8];
            let data_start = pos + 8;
            let data_end = data_start.saturating_add(len);
            if data_end + 4 > bytes.len() {
                break;
            }
            if ctype == b"tEXt" {
                let data = &bytes[data_start..data_end];
                if let Some(nul) = data.iter().position(|&b| b == 0) {
                    let val = &data[nul + 1..];
                    if let Ok(s) = std::str::from_utf8(val) {
                        if let Some(code) = find_valid_dna_token(s) {
                            return Some(code);
                        }
                    }
                }
            } else if ctype == b"IEND" {
                break;
            }
            pos = data_end + 4;
        }
    }

    None
}

#[cfg(test)]
mod target_kb_tests {
    use super::*;

    #[test]
    fn target_kb_squeeze_respects_budget() {
        let img = crate::export::generate_sample_crust_image();
        let squeezed = recompress_to_target_kb(&img, 25, false).expect("target kb");
        assert!(squeezed.bytes.len() <= 25 * 1024);
    }

    #[test]
    fn jpeg_and_png_dna_metadata_roundtrip() {
        use crate::chain::{ChainOp, ChainRecipe};
        use crate::fry::FryLevel;

        let img = crate::export::generate_sample_crust_image();
        let recipe = ChainRecipe::new(vec![
            ChainOp::Fry {
                level: FryLevel::Classic,
                seed: 777,
            },
            ChainOp::TargetKb {
                target_kb: 40,
                progressive: false,
            },
        ]);
        let dna = recipe.to_dna_code().expect("dna");

        let jpg = roundtrip_jpeg(&img, 75, false).expect("jpg");
        let jpg_tagged = embed_crust_dna(&jpg.bytes, CodecFormat::Jpeg, &dna);
        assert_eq!(
            extract_crust_dna_from_bytes(&jpg_tagged).as_deref(),
            Some(dna.as_str())
        );
        // Must still decode cleanly as a valid JPEG
        let decoded_jpg = decode_image_bytes(&jpg_tagged).expect("decode tagged jpeg");
        assert_eq!(decoded_jpg.dimensions(), img.dimensions());

        let png = roundtrip_png(&img).expect("png");
        let png_tagged = embed_crust_dna(&png.bytes, CodecFormat::Png, &dna);
        assert_eq!(
            extract_crust_dna_from_bytes(&png_tagged).as_deref(),
            Some(dna.as_str())
        );
        let decoded_png = decode_image_bytes(&png_tagged).expect("decode tagged png");
        assert_eq!(decoded_png.dimensions(), img.dimensions());
    }

    #[test]
    fn custom_dqt_crushes_luma_frequencies() {
        let img = crate::export::generate_sample_crust_image();
        let clean_bias = [0.0f32; 64];
        let mut heavy_bias = [0.0f32; 64];
        for b in &mut heavy_bias[4..] {
            *b = 1.0;
        }
        let t_clean = build_luma_dqt(80, &clean_bias);
        let t_heavy = build_luma_dqt(80, &heavy_bias);
        let f_clean = roundtrip_jpeg_with_custom_dqt(&img, &t_clean, 80, false).expect("clean");
        let f_heavy = roundtrip_jpeg_with_custom_dqt(&img, &t_heavy, 80, false).expect("heavy");
        assert_ne!(f_clean.bytes, f_heavy.bytes);
        assert!(f_heavy.bytes.len() < f_clean.bytes.len());
    }

    #[test]
    fn wet_dry_and_spotlight_region_preserves_exterior() {
        let base = RgbImage::from_pixel(64, 64, Rgb([20, 40, 60]));
        let proc_img = RgbImage::from_pixel(64, 64, Rgb([220, 140, 160]));
        let half = blend_wet_dry_and_region(&base, &proc_img, 50, None);
        assert_eq!(*half.get_pixel(10, 10), Rgb([120, 90, 110]));

        let boxed = blend_wet_dry_and_region(&base, &proc_img, 100, Some([0.25, 0.25, 0.5, 0.5]));
        // Outside box -> base pixel untouched
        assert_eq!(*boxed.get_pixel(2, 2), Rgb([20, 40, 60]));
        // Inside box -> processed pixel applied
        assert_eq!(*boxed.get_pixel(32, 32), Rgb([220, 140, 160]));
    }
}
