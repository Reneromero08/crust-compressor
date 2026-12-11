# crust-compressor

[CI](https://github.com/Reneromero08/crust-compressor/actions/workflows/ci.yml)
[Releases](https://github.com/Reneromero08/crust-compressor/releases)
[License: MIT](LICENSE)

Cross-platform (Linux, macOS, Windows) **event-driven internet image lifecycle simulator**, **composable platform route engine**, **deep-fry studio**, and **forensic image profiler** written in Rust.

Unlike filter apps that fake compression artifacts with overlays, every stage in `crust` performs a **real encode → decode round-trip** (JPEG 4:2:0 baseline/progressive, lossy VP8 WebP, pure-Rust AV1/AVIF, or PNG), combined with authentic resampling kernels, 1 px DCT grid slips, Display-P3 ICC stripping, BT.601 ↔ BT.709 matrix mismatches, mobile DPR scaling, and localized 8 px macroblock corruption.

<img width="1920" height="1080" alt="Screenshot From 2026-12-11 16-28-48" src="https://github.com/user-attachments/assets/d689fa6f-405a-478c-8c77-e2fac2737d81" />

> Want to see how every codec, platform profile, lifecycle stage, and forensic metric works under the hood? Read **[COMPRESSIONS.md](COMPRESSIONS.md)**.

---

## Features

### Real-Codec Processing Engine (`crust-core`)
- **Multi-codec round-trips:** Real encode → decode cycles for JPEG 4:2:0 (baseline & progressive with IJG quantization tables), lossy VP8 WebP (`libwebp-sys`), pure-Rust AV1/AVIF (`ravif` + `avif-decode`), and lossless PNG.
- **Clean input normalization:** Automatic EXIF orientation baking on decode, alpha-over-white matte compositing for transparent PNG/WebP/AVIF/clipboard images, and clear detection of unsupported HEIC/HEIF files.
- **2006–2024 Internet Lifecycle Simulator:** Exact 16-stage historical decay pipeline (`Natural` 420 px Google cache surface or `Medium` 700 px q35 surface) with deterministic `StdRng` seeds.
- **Composable Platform Route Engine:** Chain any sequence of 32 built-in platform profiles from `assets/platforms.json` (WhatsApp, Facebook, X/Twitter, Instagram, Telegram, Signal, WeChat, Discord, Carrier MMS, Reddit, Snapchat, TikTok, Imgur, WordPress, WebP & AVIF CDNs, 1.5× / 3× DPR phone screenshots, 20 px watermark crops, YCbCr moldy-green drift, BT.601 ↔ BT.709 video matrix mismatches, and lossless passthrough/document routes). These are the implemented routes; the broader research matrix and known gaps are listed in the coverage table in `COMPRESSIONS.md`.
- **Deep-Fry Presets:** Multi-generation `classic`, `deepfried`, and `lowres` pipelines.
- **Bundle Exporter:** Export `timeline/`, `manifest.json`, `contact_sheet.jpg`, `decay.gif`, and final frame for both **Lifecycle** and **Custom Route** runs.

### Forensic Analyzer (`crust analyze` & Studio Telemetry)
- Dimensions, file size, `bpp`, and `B/px`
- Direct JPEG marker parsing (`SOF0`/`SOF2`, `DQT`, `APP0` JFIF density, `APP13` Photoshop IRB) for `qY/qC` estimation and scan mode (`base` / `prog`)
- **Encoder fingerprinting:** Identifies Adobe Photoshop (`APP13`), Google `jpegli` (3 DQT tables), Windows GDI+ / MS Paint (96 dpi baseline), IJG / `libjpeg`, WebP, AVIF, and PNG
- **Laplacian sharpness** variance
- **8 px & period-adjusted (6–16 px) peak blockiness** to detect stretched macroblock grids after rescaling
- **SSIMULACRA2** perceptual quality scoring against the original source

### Native Desktop Studio (`crust-app`)
- Dark-mode `eframe`/`egui` interface with non-blocking background worker thread, live stage progress bar, and **Cancel** button
- **Live previews** after every lifecycle stage, route hop and fry pass, coalesced so the UI paints the newest frame
- **Non-destructive chain:** append Lifecycle/Route/Fry operations to the same image, with **Undo/Redo** (`Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z`), a chain breadcrumb, and **Compare Previous / Original**
- Drag-and-drop file loading, **Paste** (`Ctrl/Cmd+V`), **Copy Final** (`Ctrl/Cmd+C`), and **Clear** controls
- Interactive **Split Compare** wipe, **Pixel Peep** (nearest-neighbor zoom), pan/zoom canvas, and toggleable **8×8 DCT Grid** overlay
- **Lifecycle** & **Route Hop** scrubbers with `←` / `→` keyboard stepping
- Save & load custom routes as shareable `.json` presets

---

## Installation

### Releases
Download the latest archive for Linux (`x86_64`), macOS (`arm64` / `x86_64`), or Windows (`x86_64`) from the [GitHub Releases](https://github.com/Reneromero08/crust-compressor/releases) page. Tagged releases are built by the GitHub Actions release workflow; if no archive is published yet, build from source below. Each archive contains both `crust` (CLI) and `crust-app` (desktop GUI).

### Build from Source

Requires Rust (**1.98+**, tested with 1.100.1) and **`nasm`** (for `rav1d` AV1 decoding assembly on x86_64):

- **Ubuntu / Debian:** `sudo apt-get install nasm libxkbcommon-dev libx11-dev libgl1-mesa-dev libwayland-dev pkg-config`
- **Linux / Wayland:** the desktop app defaults to XWayland so Nautilus file drag-and-drop works (winit 0.30 has no native Wayland DnD). Set `CRUST_WAYLAND=1` to force native Wayland; use **Open** or **Paste** there.
- **macOS:** `brew install nasm`
- **Windows:** `choco install nasm`

```bash
git clone https://github.com/Reneromero08/crust-compressor.git
cd crust-compressor

# Build release binaries (crust + crust-app)
cargo build --release --workspace

# Launch the desktop studio
cargo run --release -p crust-app
```

> **Linux file dialogs:** `crust-app` uses `xdg-desktop-portal` by default to avoid GTK3 build dependencies. If your desktop environment does not provide a portal, build with `cargo build --release -p crust-app --features gtk3` (requires `libgtk-3-dev`).

---

## CLI Usage (`crust`)

`life`, `route`, `fry`, and `chain` accept either a **single image**, **multiple files**, or a **directory** (batch mode).

```bash
# 1. Run the 2006-2024 lifecycle simulator and export a full bundle
crust life input.png --out ./out_bundle --surface natural --seed 7

# 2. Run a custom platform route (single file output)
crust route input.png \
  --via whatsapp_standard,video_bt601_as_bt709,avif_cdn,phone_screenshot_dpr3x \
  --seed 7 --out routed.jpg

# 3. Run a custom route from a JSON preset and export a full bundle
crust route input.png --preset custom_route.json --bundle --out ./route_bundle

# 4. Batch deep-fry an entire folder of images
crust fry ./memes_in --level deepfried --out ./memes_out

# 5. Replay a Chain Recipe JSON saved from crust-app (single file, batch dir, or --bundle)
crust chain ./memes_in --recipe chain_recipe.json --out ./chained_out
crust chain input.png --recipe chain_recipe.json --bundle --out ./chain_bundle

# 6. Export amplified pixel difference and Error Level Analysis (ELA) maps
crust diff input.png routed.jpg --gain 8.0 --out diff.png
crust ela routed.jpg --quality 90 --gain 15.0 --out ela.png

# 7. Inspect forensic metrics & encoder fingerprints (table or --json, optional --ref)
crust analyze --ref input.png input.png routed.jpg
crust analyze --json --ref input.png routed.jpg

# 8. List all built-in platform profiles (table or --json)
crust profiles
```

---

## Desktop Studio Shortcuts

| Shortcut / Control | Action |
| --- | --- |
| Drag & drop file | Load image onto canvas |
| `Ctrl+V` / `Cmd+V` | Paste image from clipboard |
| `Ctrl+C` / `Cmd+C` | Copy current output image to clipboard |
| `←` / `→` | Step Lifecycle stage or Route hop scrubber |
| Mouse wheel / drag | Zoom & pan canvas |

---

## Workspace Layout

```text
crust-compressor/
├── assets/platforms.json       # Embedded platform profile catalog (schema v3)
├── crates/
│   ├── crust-core/             # Pure processing, codecs, forensics, and bundle export
│   ├── crust-cli/              # `crust` command-line binary
│   └── crust-app/              # `crust-app` native egui/eframe desktop studio
├── tests/forensic_regression.rs
├── .github/workflows/          # Cross-platform CI & tagged release builds
├── COMPRESSIONS.md             # Deep dive into every codec, profile, and artifact mechanism
├── CHANGELOG.md
└── LICENSE
```

## Development & Testing

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --release -- --nocapture
```

See [CHANGELOG.md](CHANGELOG.md) for the complete version history. Licensed under the [MIT License](LICENSE).
