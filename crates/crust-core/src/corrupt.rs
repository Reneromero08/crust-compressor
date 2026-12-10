use image::{Rgb, RgbImage};
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

/// Simulate localized 8px-aligned macroblock decode errors directly on the pixel grid.
/// Avoids catastrophic raw entropy byte flips while producing authentic bad-mirror glitches.
pub fn corrupt_macroblocks(img: &RgbImage, seed: u64, count: usize) -> RgbImage {
    let (w, h) = img.dimensions();
    if count == 0 || w < 32 || h < 16 {
        return img.clone();
    }

    let mut rng = StdRng::seed_from_u64(seed);
    let mut out = img.clone();

    let max_bx = (w / 8).saturating_sub(1);
    let max_by = (h / 8).saturating_sub(1);
    if max_bx == 0 || max_by == 0 {
        return out;
    }

    for _ in 0..count {
        // 8px-aligned width in 24..=48 (step 8) and height in 8..=32 (step 8)
        let rw = (rng.gen_range(3..=6) * 8).min(w);
        let rh = (rng.gen_range(1..=4) * 8).min(h);

        let max_x_blocks = (w - rw) / 8;
        let max_y_blocks = (h - rh) / 8;
        let rx = rng.gen_range(0..=max_x_blocks) * 8;
        let ry = rng.gen_range(0..=max_y_blocks) * 8;

        // Choose a non-empty subset of the 3 defect modes
        let mode_bits: u8 = rng.gen_range(1..=7);
        let do_swap = (mode_bits & 1) != 0;
        let do_chroma = (mode_bits & 2) != 0;
        let do_tone = (mode_bits & 4) != 0;

        let snapshot = out.clone();

        // 1. Content swap from an offset of ±16..=40 px horizontally, ±8..=24 px vertically
        if do_swap {
            let dx_mag: i32 = rng.gen_range(16..=40);
            let dy_mag: i32 = rng.gen_range(8..=24);
            let dx = if rng.gen_bool(0.5) { dx_mag } else { -dx_mag };
            let dy = if rng.gen_bool(0.5) { dy_mag } else { -dy_mag };

            for py in 0..rh {
                for px in 0..rw {
                    let sx = (rx as i32 + px as i32 + dx).clamp(0, w as i32 - 1) as u32;
                    let sy = (ry as i32 + py as i32 + dy).clamp(0, h as i32 - 1) as u32;
                    out.put_pixel(rx + px, ry + py, *snapshot.get_pixel(sx, sy));
                }
            }
        }

        // 2. Chroma shift: shift R/B channels by ±3..=4 px horizontally and ±2 px vertically
        if do_chroma {
            let post_swap = out.clone();
            let cdx_mag: i32 = rng.gen_range(3..=4);
            let cdx = if rng.gen_bool(0.5) { cdx_mag } else { -cdx_mag };
            let cdy = if rng.gen_bool(0.5) { 2 } else { -2 };

            for py in 0..rh {
                for px in 0..rw {
                    let dst_x = rx + px;
                    let dst_y = ry + py;
                    let r_x = (dst_x as i32 + cdx).clamp(0, w as i32 - 1) as u32;
                    let r_y = (dst_y as i32 + cdy).clamp(0, h as i32 - 1) as u32;
                    let b_x = (dst_x as i32 - cdx).clamp(0, w as i32 - 1) as u32;
                    let b_y = (dst_y as i32 - cdy).clamp(0, h as i32 - 1) as u32;

                    let r = post_swap.get_pixel(r_x, r_y).0[0];
                    let g = post_swap.get_pixel(dst_x, dst_y).0[1];
                    let b = post_swap.get_pixel(b_x, b_y).0[2];
                    out.put_pixel(dst_x, dst_y, Rgb([r, g, b]));
                }
            }
        }

        // 3. Tone shift: brightness 0.78..=1.22, saturation 0.65..=1.35, subtle warm/cool/green cast
        if do_tone {
            let bright: f32 = rng.gen_range(0.78..=1.22);
            let sat: f32 = rng.gen_range(0.65..=1.35);
            let cast_choice: u8 = rng.gen_range(0..3);
            let cast: [f32; 3] = match cast_choice {
                0 => [9.0, 2.0, -7.0],  // warm
                1 => [-7.0, 1.0, 9.0],  // cool
                _ => [-5.0, 8.0, -4.0], // green
            };

            for py in 0..rh {
                for px in 0..rw {
                    let p = out.get_pixel(rx + px, ry + py).0;
                    let r = p[0] as f32;
                    let g = p[1] as f32;
                    let b = p[2] as f32;
                    let luma = 0.299 * r + 0.587 * g + 0.114 * b;

                    let nr = ((luma + (r - luma) * sat) * bright + cast[0])
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    let ng = ((luma + (g - luma) * sat) * bright + cast[1])
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    let nb = ((luma + (b - luma) * sat) * bright + cast[2])
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    out.put_pixel(rx + px, ry + py, Rgb([nr, ng, nb]));
                }
            }
        }
    }

    out
}
