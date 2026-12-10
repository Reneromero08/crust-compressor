# crust-compressor (v1.3.0)

Cross-platform (Linux, macOS, Windows) event-driven internet image lifecycle simulator, composable platform route engine, forensic profiler, and desktop studio in Rust.

## Workspace Layout

- `crates/crust-core` — Pure processing & forensic engine (zero UI dependencies):
  - Real encode→decode round-trips for **JPEG 4:2:0** (baseline & progressive), **lossy VP8 WebP**, **pure-Rust AV1/AVIF** (`ravif` + `avif-decode`), and **PNG**, with automatic **EXIF orientation baking** and **alpha-over-white matte compositing** on decode.
  - SIMD resampling (`fast_image_resize`), mobile **DPR viewport scaling** (`1.5×` / `3×`) + **9:19 phone letterboxing**, and **non-mod-8 watermark cropping** (20 px).
  - Seeded tolerance jitter with 1 px DCT grid slip, exact Display-P3 → sRGB ICC-strip chromaticity matrix, **BT.601 ↔ BT.709 color-matrix mismatch**, opt-in YCbCr floor-truncation moldy-green drift, and 8 px-aligned macroblock corruption.
  - 16-stage 2006–2024 lifecycle (`natural` / `medium`), composable custom routes (`assets/platforms.json`), deep-fry presets (`classic`, `deepfried`, `lowres`), and cooperative progress/cancellation hooks.
  - Forensic analyzer: JPEG DQT/SOF/APP0/APP13 header parser, **encoder fingerprinting** (Photoshop APP13, Google `jpegli` 3-DQT, Windows GDI+ 96 dpi, IJG, WebP, AVIF, PNG), `bpp` & `B/px`, Laplacian sharpness, **8 px & period-adjusted (6–16 px) peak blockiness**, and **SSIMULACRA2** perceptual scoring.
  - Bundle exporters for both **Lifecycle** and **Custom Route** runs (`timeline/`, `manifest.json`, `contact_sheet.jpg`, `decay.gif`, final output).
- `crates/crust-cli` — `crust` CLI binary (`life`, `route [--preset] [--bundle]`, `fry`, `analyze [--ref]`, `profiles [--json]`) with batch file/directory support.
- `crates/crust-app` — Native `eframe`/`egui` dark-mode studio with background worker thread, live progress bar + **Cancel**, drag-and-drop & **clipboard Paste / Copy Final** (`Ctrl/Cmd+V` & `Ctrl/Cmd+C`), split compare wipe, nearest-neighbor Pixel Peep zoom, 8×8 DCT grid overlay, Lifecycle & Route hop scrubbers (`←` / `→` arrow keys), JSON route preset save/load, Lifecycle & Route bundle export, and live forensic telemetry.
- `.github/workflows/` — Cross-platform CI (`ci.yml`, including `cargo fmt --check`, `clippy -D warnings`, and tests) and tagged release builder (`release.yml`) for Linux, macOS (arm64 & `macos-15-intel` x86_64), and Windows.

## Quick Start

```bash
# Run all unit & forensic regression tests
cargo test --workspace

# Build release binaries
cargo build --release --workspace

# Launch the desktop GUI (optional `--features gtk3` on Linux without xdg-desktop-portal)
cargo run --release -p crust-app

# Run the CLI (single file or batch directory)
cargo run --release -p crust-cli -- --help
cargo run --release -p crust-cli -- life input.png --out ./out_bundle --surface natural --seed 7
cargo run --release -p crust-cli -- route input.png --via whatsapp_standard,video_bt601_as_bt709,avif_cdn,phone_screenshot_dpr3x --bundle --out ./route_bundle
cargo run --release -p crust-cli -- fry ./memes_dir --level deepfried --out ./fried_dir
cargo run --release -p crust-cli -- analyze --ref input.png routed.jpg
cargo run --release -p crust-cli -- profiles
```

See [CHANGELOG.md](CHANGELOG.md) for the full release history. Licensed under [MIT](LICENSE).
