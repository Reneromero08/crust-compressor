use crust_core::{
    analyze_image, compute_amplified_diff, compute_ela, compute_ssimulacra2, decode_image_bytes,
    export_route_bundle, resize_exact, roundtrip_avif, roundtrip_jpeg, roundtrip_webp, run_fry,
    run_fry_with_preview, run_lifecycle, run_lifecycle_with_preview, run_lifecycle_with_progress,
    run_route, run_route_with_preview, run_route_with_progress, CodecFormat, FryLevel,
    ResampleFilter, Surface,
};
use image::{DynamicImage, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};

/// Generate a synthetic 800x800 test image containing smooth gradients,
/// sharp geometric edges, and text-like high-frequency bars.
fn build_synthetic_test_image() -> RgbImage {
    let (w, h) = (800u32, 800u32);
    let mut img = RgbImage::new(w, h);

    for y in 0..h {
        for x in 0..w {
            let r = ((x as f32 / w as f32) * 220.0 + 20.0) as u8;
            let g = ((y as f32 / h as f32) * 200.0 + 30.0) as u8;
            let b = ((((w - x) as f32 / w as f32) * 180.0) + 40.0) as u8;
            img.put_pixel(x, y, Rgb([r, g, b]));
        }
    }

    for y in 100..300 {
        for x in 100..300 {
            img.put_pixel(x, y, Rgb([240, 30, 30]));
        }
    }
    for y in 140..260 {
        for x in 140..260 {
            img.put_pixel(x, y, Rgb([250, 250, 250]));
        }
    }

    for y in 420..520 {
        for x in 80..720 {
            let bar = ((x / 3) % 2 == 0) && ((y / 12) % 2 == 0);
            if bar {
                img.put_pixel(x, y, Rgb([15, 15, 20]));
            } else if (440..500).contains(&y) {
                img.put_pixel(x, y, Rgb([245, 245, 240]));
            }
        }
    }

    for i in 560..740 {
        for dy in 0..4 {
            img.put_pixel(i, i - 20 + dy, Rgb([20, 20, 20]));
        }
    }

    img
}

#[test]
fn lifecycle_natural_seed_7_forensics_and_determinism() {
    let src = build_synthetic_test_image();
    let src_bytes = crust_core::roundtrip_png(&src).unwrap().bytes;
    let src_report = analyze_image(&src_bytes, &src);

    let run_a = run_lifecycle(&src, Surface::Natural, 7).expect("natural lifecycle run A");
    let run_b = run_lifecycle(&src, Surface::Natural, 7).expect("natural lifecycle run B");

    assert_eq!(
        run_a.stages.len(),
        16,
        "Natural surface must produce 16 stages"
    );

    let final_a = run_a.final_stage();
    let final_b = run_b.final_stage();

    assert_eq!(final_a.frame.rgb.dimensions(), (420, 420));
    assert_eq!(
        final_a.frame.bytes, final_b.frame.bytes,
        "running twice with seed 7 must produce byte-identical final JPEG"
    );

    assert!(
        final_a.report.blockiness > 1.15,
        "expected blockiness > 1.15, got {:.3}",
        final_a.report.blockiness
    );
    assert!(
        final_a.report.laplacian_sharpness < src_report.laplacian_sharpness * 0.5,
        "expected laplacian_sharpness ({:.1}) to drop substantially from source ({:.1})",
        final_a.report.laplacian_sharpness,
        src_report.laplacian_sharpness
    );
    let ssim2 = final_a
        .report
        .ssimulacra2
        .expect("lifecycle stages must compute SSIMULACRA2");
    assert!(
        ssim2 < 75.0,
        "expected heavily degraded lifecycle SSIMULACRA2 < 75, got {:.2}",
        ssim2
    );
}

#[test]
fn lifecycle_medium_seed_7_dimensions() {
    let src = build_synthetic_test_image();
    let run = run_lifecycle(&src, Surface::Medium, 7).expect("medium lifecycle run");

    assert_eq!(
        run.stages.len(),
        13,
        "Medium surface runs stages 01-12 + 700px final hop"
    );
    assert_eq!(run.final_stage().frame.rgb.dimensions(), (700, 700));
}

#[test]
fn analyze_progressive_q65_header_forensics() {
    let src = build_synthetic_test_image();
    let frame = roundtrip_jpeg(&src, 65, true).expect("encode progressive q65 JPEG");
    let report = analyze_image(&frame.bytes, &frame.rgb);

    assert_eq!(report.progressive, Some(true));
    assert_eq!(
        report.encoder_fingerprint.as_deref(),
        Some("IJG / libjpeg (progressive)")
    );
    let q_luma = report.q_luma.expect("DQT table 0 must be parsed");
    assert!(
        (63..=67).contains(&q_luma),
        "expected q_luma in 63..=67, got {}",
        q_luma
    );
}

#[test]
fn jpeg_roundtrip_non_mcu_aligned_colour_is_preserved() {
    let src = build_synthetic_test_image();
    let resized = resize_exact(&src, 500, 500, ResampleFilter::Lanczos).unwrap();

    for (quality, progressive) in [(78u8, false), (65u8, true)] {
        let frame =
            roundtrip_jpeg(&resized, quality, progressive).expect("encode non-MCU-aligned JPEG");
        let mad: f64 = resized
            .as_raw()
            .iter()
            .zip(frame.rgb.as_raw().iter())
            .map(|(a, b)| a.abs_diff(*b) as f64)
            .sum::<f64>()
            / resized.as_raw().len() as f64;
        assert!(
            mad < 6.0,
            "JPEG round-trip corrupted colour at q{quality} progressive={progressive} \
             (mean abs diff {mad:.2})"
        );
    }
}

#[test]
fn passthrough_route_is_pixel_exact_and_lossless_png() {
    let src = build_synthetic_test_image();
    let route = run_route(
        &src,
        &["airdrop_passthrough", "whatsapp_document", "telegram_file"],
        7,
    )
    .expect("passthrough route");

    assert_eq!(route.hops.len(), 3);
    for hop in &route.hops {
        assert_eq!(hop.frame.format, CodecFormat::Png);
        assert_eq!(hop.frame.rgb.as_raw(), src.as_raw());
    }
}

#[test]
fn custom_route_with_webp_avif_dpr_letterbox_and_watermark_crop() {
    let src = build_synthetic_test_image();
    let small = resize_exact(&src, 320, 320, ResampleFilter::Lanczos).unwrap();
    let route = run_route(
        &small,
        &[
            "whatsapp_standard",
            "webp_cdn",
            "avif_cdn",
            "phone_screenshot_dpr3x",
            "ifunny_crop_repost",
        ],
        42,
    )
    .expect("custom route run");

    assert_eq!(route.hops.len(), 5);
    assert_eq!(route.hops[1].frame.format, CodecFormat::Webp);
    assert_eq!(route.hops[2].frame.format, CodecFormat::Avif);
    // 9:19 letterbox makes height > width on the 4th hop
    let (w4, h4) = route.hops[3].frame.rgb.dimensions();
    assert!(
        h4 > w4,
        "expected 9:19 letterboxed screenshot height > width, got {}x{}",
        w4,
        h4
    );
    assert!(route.final_hop().report.ssimulacra2.is_some());
}

#[test]
fn video_matrix_mismatch_route_profiles() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        256,
        256,
        ResampleFilter::Lanczos,
    )
    .unwrap();
    let route = run_route(&src, &["video_bt601_as_bt709", "video_bt709_as_bt601"], 11)
        .expect("matrix mismatch route");

    assert_eq!(route.hops.len(), 2);
    assert_eq!(route.hops[0].profile_id, "video_bt601_as_bt709");
    assert_eq!(route.hops[1].profile_id, "video_bt709_as_bt601");
    assert!(route.final_hop().report.ssimulacra2.is_some());
}

#[test]
fn encoder_fingerprinting_detects_photoshop_gdi_webp_and_avif() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        128,
        128,
        ResampleFilter::Lanczos,
    )
    .unwrap();

    // WebP & AVIF fingerprints
    let webp = roundtrip_webp(&src, 75).unwrap();
    assert_eq!(
        analyze_image(&webp.bytes, &webp.rgb)
            .encoder_fingerprint
            .as_deref(),
        Some("WebP (VP8/VP8L)")
    );
    let avif = roundtrip_avif(&src, 60).unwrap();
    assert_eq!(
        analyze_image(&avif.bytes, &avif.rgb)
            .encoder_fingerprint
            .as_deref(),
        Some("AVIF (AV1)")
    );

    // Synthetic minimal JPEG with APP0 JFIF 96x96 dpi + SOF0 baseline -> Windows GDI+ / MS Paint
    let gdi_jpeg: Vec<u8> = vec![
        0xFF, 0xD8, // SOI
        0xFF, 0xE0, 0x00, 0x10, // APP0 length 16
        b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x01, // units=1 (DPI)
        0x00, 0x60, 0x00, 0x60, // 96x96 DPI
        0x00, 0x00, // no thumb
        0xFF, 0xC0, 0x00, 0x0B, 0x08, 0x00, 0x80, 0x00, 0x80, 0x01, 0x01, 0x11, 0x00, // SOF0
        0xFF, 0xD9, // EOI
    ];
    assert_eq!(
        analyze_image(&gdi_jpeg, &src)
            .encoder_fingerprint
            .as_deref(),
        Some("Windows GDI+ / MS Paint (96dpi)")
    );

    // Synthetic minimal JPEG with APP13 "Photoshop 3.0\0" -> Adobe Photoshop (APP13)
    let mut ps_jpeg: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xED, 0x00, 0x10];
    ps_jpeg.extend_from_slice(b"Photoshop 3.0\0");
    ps_jpeg.extend_from_slice(&[0xFF, 0xD9]);
    assert_eq!(
        analyze_image(&ps_jpeg, &src).encoder_fingerprint.as_deref(),
        Some("Adobe Photoshop (APP13)")
    );
}

#[test]
fn cooperative_cancellation_aborts_lifecycle_and_route() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        256,
        256,
        ResampleFilter::Lanczos,
    )
    .unwrap();

    let cancel_life = AtomicBool::new(false);
    let mut seen_stages = 0usize;
    let res_life =
        run_lifecycle_with_progress(&src, Surface::Natural, 7, &cancel_life, |cur, _, _| {
            seen_stages = cur;
            if cur >= 2 {
                cancel_life.store(true, Ordering::Relaxed);
            }
        });
    assert!(res_life.is_err(), "lifecycle should abort when cancelled");
    assert_eq!(seen_stages, 2);

    let cancel_route = AtomicBool::new(true);
    let res_route = run_route_with_progress(
        &src,
        &["whatsapp_standard", "facebook_legacy"],
        7,
        &cancel_route,
        |_, _, _| {},
    );
    assert!(
        res_route.is_err(),
        "route should abort immediately when cancelled"
    );
}

#[test]
fn transparent_png_alpha_flattens_over_white_matte() {
    let mut rgba = RgbaImage::new(16, 16);
    for y in 0..16 {
        for x in 0..16 {
            if x < 8 {
                // Fully transparent black pixel — must flatten to white, not black
                rgba.put_pixel(x, y, Rgba([0, 0, 0, 0]));
            } else {
                // Semi-transparent red over white -> ~(255, 128, 128)
                rgba.put_pixel(x, y, Rgba([255, 0, 0, 128]));
            }
        }
    }
    let mut png_bytes = Vec::new();
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut Cursor::new(&mut png_bytes), ImageFormat::Png)
        .unwrap();

    let decoded = decode_image_bytes(&png_bytes).expect("decode transparent PNG");
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 255, 255]);
    let semi = decoded.get_pixel(12, 8).0;
    assert_eq!(semi[0], 255);
    assert!(
        (125..=129).contains(&semi[1]),
        "expected ~127, got {}",
        semi[1]
    );
    assert!(
        (125..=129).contains(&semi[2]),
        "expected ~127, got {}",
        semi[2]
    );
}

#[test]
fn heic_ftyp_returns_clear_error_instead_of_avif_parse_failure() {
    // Minimal ISO BMFF ftyp box with major brand `heic` and compatible brand `mif1`
    let heic_header: Vec<u8> = vec![
        0x00, 0x00, 0x00, 0x18, // box size 24
        b'f', b't', b'y', b'p', b'h', b'e', b'i', b'c', // major brand: heic
        0x00, 0x00, 0x00, 0x00, // minor version
        b'm', b'i', b'f', b'1', b'h', b'e', b'i', b'c', // compatible brands
    ];
    let err = decode_image_bytes(&heic_header).expect_err("HEIC must return clear error");
    let msg = format!("{:#}", err);
    assert!(
        msg.contains("HEIC/HEIF"),
        "expected clear HEIC/HEIF message, got: {}",
        msg
    );
}

#[test]
fn route_bundle_export_writes_all_expected_artifacts() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        200,
        200,
        ResampleFilter::Lanczos,
    )
    .unwrap();
    let src_bytes = crust_core::roundtrip_png(&src).unwrap().bytes;
    let src_report = analyze_image(&src_bytes, &src);
    let run = run_route(&src, &["whatsapp_standard", "webp_cdn"], 7).expect("route run");

    let out_dir = std::env::temp_dir().join("crust_route_bundle_test_v13");
    let _ = std::fs::remove_dir_all(&out_dir);
    let summary = export_route_bundle(&out_dir, &src_report, &run).expect("export route bundle");

    assert!(summary.timeline_dir.is_dir());
    assert!(summary.manifest_path.is_file());
    assert!(summary.contact_sheet_path.is_file());
    assert!(summary.decay_gif_path.is_file());
    assert!(summary.final_output_path.is_file());

    let _ = std::fs::remove_dir_all(&out_dir);
}

#[test]
fn pure_rust_avif_roundtrip_and_decode_bytes() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        192,
        192,
        ResampleFilter::Lanczos,
    )
    .unwrap();
    let frame = roundtrip_avif(&src, 60).expect("AVIF round-trip");
    assert_eq!(frame.format, CodecFormat::Avif);
    assert_eq!(frame.rgb.dimensions(), (192, 192));
    assert!(!frame.bytes.is_empty());

    let redecoded = decode_image_bytes(&frame.bytes).expect("decode_image_bytes must handle AVIF");
    assert_eq!(redecoded.dimensions(), (192, 192));
}

#[test]
fn period_adjusted_blockiness_detects_12px_stretched_grid() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        384,
        384,
        ResampleFilter::Lanczos,
    )
    .unwrap();
    let crunchy = roundtrip_jpeg(&src, 20, false).expect("encode q20 JPEG");
    // 1.5x Nearest-Neighbor upscale stretches 8x8 JPEG blocks onto a 12px grid
    let stretched = resize_exact(&crunchy.rgb, 576, 576, ResampleFilter::Nearest).unwrap();
    let report = analyze_image(&[], &stretched);

    assert_eq!(
        report.peak_block_period, 12,
        "expected peak blockiness period 12px after 1.5x Nearest upscale, got {}px (peak {:.2}, blk8 {:.2})",
        report.peak_block_period, report.peak_blockiness, report.blockiness
    );
    assert!(
        report.peak_blockiness > report.blockiness,
        "expected 12px peak blockiness ({:.2}) > 8px blockiness ({:.2})",
        report.peak_blockiness,
        report.blockiness
    );
}

#[test]
fn ssimulacra2_clean_vs_clean_is_near_100() {
    let src = resize_exact(
        &build_synthetic_test_image(),
        256,
        256,
        ResampleFilter::Lanczos,
    )
    .unwrap();
    let score = compute_ssimulacra2(&src, &src).expect("SSIMULACRA2 score");
    assert!(
        score > 99.0,
        "expected identical images SSIMULACRA2 > 99, got {:.2}",
        score
    );
}

#[test]
fn fry_presets_produce_real_jpeg_outputs() {
    let src = build_synthetic_test_image();
    for level in [FryLevel::Classic, FryLevel::DeepFried, FryLevel::LowRes] {
        let res = run_fry(&src, level, 99).expect("fry run");
        assert_eq!(res.frame.format, CodecFormat::Jpeg);
        assert!(res.report.q_luma.is_some());
        assert!(res.report.ssimulacra2.is_some());
    }
}

#[test]
fn preview_callbacks_emit_every_stage_hop_and_fry_pass() {
    let src = build_synthetic_test_image();
    let small = resize_exact(&src, 320, 320, ResampleFilter::Lanczos).unwrap();
    let cancel = AtomicBool::new(false);

    let mut natural_emits = 0usize;
    let natural = run_lifecycle_with_preview(
        &small,
        Surface::Natural,
        42,
        &cancel,
        |_, _, _| {},
        |idx, total, stage| {
            natural_emits += 1;
            assert_eq!(idx, natural_emits);
            assert_eq!(total, 16);
            assert!(!stage.frame.bytes.is_empty());
        },
    )
    .unwrap();
    assert_eq!(natural_emits, natural.stages.len());
    assert_eq!(natural_emits, 16);

    let mut medium_emits = 0usize;
    let medium = run_lifecycle_with_preview(
        &small,
        Surface::Medium,
        42,
        &cancel,
        |_, _, _| {},
        |idx, total, _| {
            medium_emits += 1;
            assert_eq!(idx, medium_emits);
            assert_eq!(total, 13);
        },
    )
    .unwrap();
    assert_eq!(medium_emits, medium.stages.len());
    assert_eq!(medium_emits, 13);

    let mut hop_emits = 0usize;
    let route = run_route_with_preview(
        &small,
        &["whatsapp_standard", "airdrop_passthrough", "discord_proxy"],
        42,
        &cancel,
        |_, _, _| {},
        |idx, total, hop| {
            hop_emits += 1;
            assert_eq!(idx, hop_emits);
            assert_eq!(total, 3);
            assert!(!hop.frame.bytes.is_empty());
        },
    )
    .unwrap();
    assert_eq!(hop_emits, route.hops.len());
    assert_eq!(hop_emits, 3);

    for (level, expected) in [
        (FryLevel::Classic, 4usize),
        (FryLevel::DeepFried, 5),
        (FryLevel::LowRes, 4),
    ] {
        let mut passes = 0usize;
        let _ = run_fry_with_preview(
            &small,
            level,
            42,
            &cancel,
            |_, _, _| {},
            |idx, total, pass| {
                passes += 1;
                assert_eq!(idx, passes);
                assert_eq!(total, expected);
                assert!(!pass.frame.bytes.is_empty());
            },
        )
        .unwrap();
        assert_eq!(passes, expected);
    }
}

#[test]
fn preview_cancel_stops_mid_fry_run() {
    let src = build_synthetic_test_image();
    let small = resize_exact(&src, 320, 320, ResampleFilter::Lanczos).unwrap();
    let cancel = AtomicBool::new(false);
    let mut seen = 0usize;

    let res = run_fry_with_preview(
        &small,
        FryLevel::DeepFried,
        7,
        &cancel,
        |_, _, _| {},
        |idx, _, _| {
            seen += 1;
            if idx == 2 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    );
    assert!(res.is_err());
    assert_eq!(seen, 2);
}

#[test]
fn adaptive_target_kb_enforces_signal_and_mms_budgets() {
    // High-entropy 1600x1200 image forces q95 / q75 well above 420 KB / 300 KB.
    let mut noisy = RgbImage::new(1600, 1200);
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    for p in noisy.pixels_mut() {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        *p = Rgb([
            (state & 0xFF) as u8,
            ((state >> 8) & 0xFF) as u8,
            ((state >> 16) & 0xFF) as u8,
        ]);
    }

    let sig = run_route(&noisy, &["signal_standard"], 42).unwrap();
    let sig_hop = sig.final_hop();
    assert!(
        sig_hop.frame.bytes.len() <= 420 * 1024 || sig_hop.frame.quality == 50,
        "signal_standard got {} bytes at q{}",
        sig_hop.frame.bytes.len(),
        sig_hop.frame.quality
    );
    assert!(
        sig_hop.frame.quality < 95,
        "signal_standard should step down from q95 on noisy 1600x1200 input, got q{}",
        sig_hop.frame.quality
    );

    let mms = run_route(&noisy, &["mms_carrier"], 42).unwrap();
    let mms_hop = mms.final_hop();
    assert!(
        mms_hop.frame.bytes.len() <= 300 * 1024 || mms_hop.frame.quality == 20,
        "mms_carrier got {} bytes at q{}",
        mms_hop.frame.bytes.len(),
        mms_hop.frame.quality
    );
    assert!(
        mms_hop.frame.quality < 75,
        "mms_carrier should step down from q75 on noisy 1600x1200 input, got q{}",
        mms_hop.frame.quality
    );
}

#[test]
fn amplified_diff_and_ela_detect_compression_error() {
    let src = build_synthetic_test_image();
    let small = resize_exact(&src, 320, 240, ResampleFilter::Lanczos).unwrap();

    // Identical images yield an all-zero diff map.
    let zero_diff = compute_amplified_diff(&small, &small, 8.0);
    assert!(zero_diff.as_raw().iter().all(|&v| v == 0));

    // Compressed vs clean yields non-zero amplified diff, including across mismatched dimensions.
    let compressed = roundtrip_jpeg(&small, 25, false).unwrap();
    let diff = compute_amplified_diff(&small, &compressed.rgb, 8.0);
    assert!(diff.as_raw().iter().any(|&v| v > 20));

    let resized_diff = compute_amplified_diff(&src, &compressed.rgb, 8.0);
    assert_eq!(resized_diff.dimensions(), compressed.rgb.dimensions());
    assert!(resized_diff.as_raw().iter().any(|&v| v > 20));

    // ELA on a compressed image produces non-zero residual error map with matching dimensions.
    let ela = compute_ela(&compressed.rgb, 90, 15.0).unwrap();
    assert_eq!(ela.dimensions(), compressed.rgb.dimensions());
    assert!(ela.as_raw().iter().any(|&v| v > 15));
}

#[test]
fn chain_recipe_execution_and_json_roundtrip() {
    use crust_core::{run_chain, ChainOp, ChainRecipe, CHAIN_RECIPE_VERSION};

    let base = build_synthetic_test_image();
    let recipe = ChainRecipe::new(vec![
        ChainOp::Route {
            profiles: vec!["whatsapp_standard".into(), "facebook_legacy".into()],
            seed: 19,
        },
        ChainOp::Fry {
            level: FryLevel::Classic,
            seed: 23,
        },
    ]);

    let json = recipe.to_json_pretty().unwrap();
    let parsed = ChainRecipe::from_json(&json).unwrap();
    assert_eq!(parsed.version, CHAIN_RECIPE_VERSION);
    assert_eq!(parsed, recipe);

    let steps = run_chain(&base, &parsed.ops).unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].label, "Route (2 hops)");
    assert_eq!(steps[1].label, "Fry (classic)");
    assert!(steps[1].cumulative_ssim2.is_some());
    assert!(steps[1].frame.bytes.len() > 100);
}

#[test]
fn chain_bundle_export_writes_all_expected_artifacts() {
    use crust_core::{
        analyze_image, export_chain_bundle, roundtrip_jpeg, run_chain, ChainOp, ChainRecipe,
    };

    let base = build_synthetic_test_image();
    let encoded_src = roundtrip_jpeg(&base, 95, false).unwrap();
    let src_report = analyze_image(&encoded_src.bytes, &base);

    let ops = vec![
        ChainOp::Route {
            profiles: vec!["whatsapp_standard".into()],
            seed: 7,
        },
        ChainOp::Fry {
            level: FryLevel::Classic,
            seed: 11,
        },
    ];
    let steps = run_chain(&base, &ops).unwrap();

    let out_dir =
        std::env::temp_dir().join(format!("crust_chain_bundle_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out_dir);

    let summary = export_chain_bundle(&out_dir, &src_report, &steps).unwrap();
    assert!(summary.timeline_dir.is_dir());
    assert!(summary.manifest_path.is_file());
    assert!(summary.contact_sheet_path.is_file());
    assert!(summary.decay_gif_path.is_file());
    assert!(summary.final_output_path.is_file());

    let recipe_raw = std::fs::read_to_string(out_dir.join("recipe.json")).unwrap();
    let parsed_recipe = ChainRecipe::from_json(&recipe_raw).unwrap();
    assert_eq!(parsed_recipe.ops, ops);

    let timeline_count = std::fs::read_dir(&summary.timeline_dir).unwrap().count();
    assert_eq!(timeline_count, 2);

    let _ = std::fs::remove_dir_all(&out_dir);
}
