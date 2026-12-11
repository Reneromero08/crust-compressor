# Changelog

All notable changes to `crust-compressor` are documented in this file.

## [2.3.6] - 2026-12-11

### Changed
- Redesigned the 8×8 Luma DQT module:
  - 112×112 matrix paired with a flush 112px telemetry column, including the
    header, bold 14pt Mean/hover readout, and bottom-anchored DC/AC axis legend.
  - Full-width three-segment Blocky | Blur | Reset action bar aligned to the
    matrix and inspector edges.
  - Higher contrast between untouched base cells and painted custom cells.
  - Layout remains 100% static across idle, hover, drag, and reset.

---

## [2.3.5] - 2026-12-11

### Fixed
- Right Forensic Inspector is now fully static, with no vertical shift:
  - 02 PAYLOAD always renders the fixed five-row Orig | Curr table, showing
    "—" in Curr before edits.
  - 01 PERCEPTUAL reserves a fixed 15px Step/Cumul sub-line slot.
  - 03 ENCODER & DQT locks the three readout lines inside a fixed 46px
    truncated slot, so hovering or dragging never shifts Blocky / Blur /
    Reset DQT.

---

## [2.3.4] - 2026-12-11

### Fixed
- DQT inspector no longer jumps on hover: the readout is locked to three fixed-height
  lines, and Reset DQT stays present (disabled when clean), so the DQT presets and
  section 04 no longer shift.
- Wet Mix and Spotlight Region Box dragging now use the same 45ms-throttled fast
  preview as DQT, with full forensic telemetry evaluated on pointer release.
- Trash now clears the image immediately; Undo restores the image and its compression
  chain in one step.
- Removed duplicate Copy DNA Code and Clear Image entries from the Export menu.

---

## [2.3.3] - 2026-12-11

### Added
- Unified DNA v menu in the top bar: Copy CRUST2 DNA, Paste CRUST2 DNA, and
  Steal Crust from Image.
- Vector Undo / Redo / Clear (trash) icon buttons matching the Hints icon.
- Playable DQT brush improvements: 3×3 frequency brush, Blocky / Blur / Reset DQT
  presets, and throttled live preview with full telemetry on mouse release.

### Fixed
- Ctrl+V / Paste now detects `CRUST2-...` DNA codes on the clipboard and applies
  the recipe to the loaded image, including after undoing to the original.

### Changed
- Top bar decluttered into logo / Open / Paste / Sample, Undo / Redo / Clear,
  and DNA / Copy / Save / Export / Hints / Help / Inspector groups.

---

## [2.3.2] - 2026-12-11

### Added
- Top-bar logo lockup: transparent HiDPI emblem + wordmark replacing the plain
  `crust` text, with matching SVG/PNG icon and logo assets.
- Cross-image Undo/Redo: opening, pasting, dropping, sampling, or clearing snapshots
  the previous image session (image, OpStack, scrub state, DQT bias, wet/dry mix,
  region mask, and DNA) for up to 6 sessions.

### Changed
- Sample now loads immediately without a confirmation modal; Undo restores the
  previous image.

---

## [2.3.1] - 2026-12-11

### Added
- Brand asset set: geometric 8×8 SVG app icon, vector logo, and 64/256/512px PNG icons.
- Crisp vector play/stop and info icons for the scrubber and hint controls.

### Changed
- App icon now loads the packaged 64×64 PNG mark.
- Theme polish and icon rendering updates.

---

## [2.3.0] - 2026-12-11

### Added
- Embedded `CRUST2` DNA metadata on Save, Forensic Proof PNG, and Byte-Sniper exports,
  with auto-detection and one-click Load DNA on opened/dropped/pasted exports.
- Playable 8×8 Luma DQT matrix: click/drag to paint quantization divisors, Shift/right-click
  to erase, and Reset to restore the Q50 baseline.
- Wet/Dry Mix (10–100%) for blending the active step with the previous step.
- Spotlight region mask with a draggable/resizable canvas rectangle.
- Play/Pause live decay playback (`Space`) on the bottom scrubber.
- Pin Reference A for comparing/diffing two chains.
- Steal This Crust: extract embedded DNA or reverse-engineer a forensic chain preset.
- Export Split-Wipe GIF and Byte-Sniper presets (Discord ≤8 MB, Carrier MMS ≤300 KB,
  Micro-Crust ≤20 KB).
- Clickable CRUST2 top-bar DNA chip.

### Changed
- Window title reports `crust v2.3`.

---

## [2.2.0] - 2026-12-11

### Added
- Optional `caption` feature for the experimental meme caption baker; enable with
  `--features caption`. Disabled by default.
- Clipboard file-path paste and command-line image loading.
- Sample test-chart generator in the export module.

### Fixed
- Wayland drag-and-drop guidance in the empty canvas state (XWayland note).

### Changed
- Caption code is feature-gated so default builds stay lean.

---

## [2.1.0] - 2026-12-11

### Added
- Chain step scrubber for jumping directly to any operation in the chain.
- Top-bar Clear action.
- Refreshed Export menu with caret and grouped top-bar separators.

### Changed
- UI polish for the v2.0 studio shell.

---

## [2.0.0] - 2026-12-11

### Added
- **Meme caption baker (initial):** caption styles, IBM Plex font/size options, aspect
  crops, baked caption text, and a sample-image generator in `crust-core`.
- **Forensic proof and channel views:** `render_forensic_proof`, `ChannelView`, and
  expanded export/analyze support.
- **Studio UI overhaul:** new canvas, panels, theme, history/worker wiring, and export
  actions.

### Changed
- Workspace version 2.0.0; add `ab_glyph` for caption text rendering.

---

## [1.7.0] - 2026-12-11

### Added
- **Minimalist Swiss UI:** single sans-serif (`IBM Plex Sans`), flat dark surface hierarchy,
  0px corner radii, 8px grid, shared `y = 72px` datum line, responsive `920×600` layout
  with pinned rail footer, flat Swiss scrubber, active chain auto-scroll, and flat split
  comparison badges.
- **Amplified Diff & ELA forensic inspection:** `compute_amplified_diff` and `compute_ela`
  in `crust-core`, `Diff` (`8×`) and `ELA` (`Q90`, `15×`) viewport toggles in `crust-app`,
  and `Export Diff PNG` / `Export ELA PNG` in the Export menu.
- **Shared Chain Recipes & Chain Bundles:** `ChainOp`, `ChainRecipe`, `run_chain`, and
  `export_chain_bundle` in `crust-core` (writing `timeline/`, `recipe.json`,
  `manifest.json`, `contact_sheet.jpg`, `decay.gif`, and `chain_final.<ext>`), wired to
  `Save Chain` / `Load Chain` and `Export Chain Bundle` in `crust-app`.
- **CLI parity:** `crust chain` (single-file, batch directory, and `--bundle`),
  `crust diff`, `crust ela`, and `crust analyze --json`.
- **Adaptive target-KB encoding:** binary-search quality targeting (`target_max_kb` /
  `min_quality`) in `crust-core` for `signal_standard` (≤420 KB) and `mms_carrier`
  (≤300 KB).
- **Automated randomized UI verification:** `scripts/verify_ui.py` capturing randomized
  1280×820, compact 920×600, enlarged 80×60 crunchy Pixel Peep, and dedicated Diff/ELA
  screenshots.

### Fixed
- Compact `920×600` Route rail body overflow and hop row / scrubber thumb clipping.
- Small-image canvas fit scaling so low-resolution images enlarge cleanly in Pixel Peep
  mode.
- Passthrough route label no longer displays `q0`.

---

## [1.6.0] - 2026-12-11

### Added
- **Live previews:** lifecycle, route and fry runs now emit each completed stage/hop/pass
  through a per-job preview slot, so the viewer updates as compression happens instead of
  waiting for the whole run.
- **Non-destructive operation stack:** fry → route → fry chains append to an `OpStack`
  with cursor-based Undo/Redo (`Ctrl/Cmd+Z`, `Ctrl/Cmd+Shift+Z` or `Ctrl/Cmd+Y`),
  redo-tail truncation, and a chain breadcrumb.
- **Compare Previous / Original:** the split compare can use the previous stack step as
  the baseline, with matching telemetry labels and an optional cumulative SSIMULACRA2
  row.
- **Per-job cancellation:** each run owns its `Arc<AtomicBool>` and job ID; Cancel reverts
  the transient preview and stale frames from canceled jobs are ignored.
- **AVIF-safe history:** stack entries store encoded bytes and decode through
  `crust_core::decode_image_bytes`, covering JPEG, PNG, WebP and AVIF.
- **Tests:** preview emission counts, mid-run fry cancellation, preview coalescing,
  stale-job rejection, undo/redo truncation, and AVIF chain undo/redo.

### Changed
- `run_lifecycle_with_preview`, `run_route_with_preview` and `run_fry_with_preview` join
  the existing progress wrappers; the old functions remain for CLI and tests.
- Fry now supports cancellation and per-pass output; the worker no longer uses a shared
  cancel flag.
- Export Bundle uses the active operation's input report; Save Final writes the current
  stack step.

---

## [1.5.0] - 2026-12-10

### Added
- **Lossless passthrough/document routes:** `airdrop_passthrough`,
  `imessage_wifi_passthrough`, `whatsapp_document`, `telegram_file`,
  `signal_document`, and `email_attachment`. A new `PlatformProfile::passthrough`
  field short-circuits transforms, jitter and lossy codecs; the hop carries the
  current RGB through a lossless PNG round-trip.
- **High-value platform profiles:** `reddit_feed`, `snapchat_snap`,
  `tiktok_photo`, `imgur_repost`, and `wordpress_media`. The built-in catalog is
  now 32 profiles.
- **CI and release workflows:** `.github/workflows/ci.yml` (Linux, macOS and Windows
  with NASM installed on each) and `.github/workflows/release.yml` (tagged builds
  including `macos-15-intel` for the x86_64 macOS target, with archive upload).

### Changed
- README and `COMPRESSIONS.md` now reflect the 32-profile catalog, the passthrough
  path, and the updated implemented-vs-researched coverage table.

### Tests
- `passthrough_route_is_pixel_exact_and_lossless_png` asserts that passthrough hops
  produce PNG frames pixel-identical to their input.

### Notes
- Passthrough preservation is pixel-lossless PNG, not original-container-byte
  preservation: the route engine receives decoded RGB, so source JPEG bytes and
  metadata are already gone before the hop runs.

---

## [1.4.0] - 2026-12-10

### Added
- **Clear Image:** a Clear button next to Reset Zoom, with a blocking "Clear image?"
  confirmation modal. Cancel, Esc, or clicking the backdrop aborts; confirming wipes the
  source image, lifecycle/route runs, current frame, textures, scrubbers and telemetry.
- **Divider cursor:** hovering the Split Compare divider shows a horizontal-resize cursor.

### Fixed
- **Split Compare drag panned the image:** drag mode is now latched on press. Starting
  within 26 px of the divider adjusts only the split ratio for the entire drag, including
  at the edges or when the pointer slips off the line. Starting anywhere else still pans.

---

## [1.3.1] - 2026-12-10

### Fixed
- **JPEG Round-Trip Colour Corruption:** `jpeg-encoder`'s optimized-Huffman path
  emits one scan per component instead of a single interleaved scan. The
  `image`/zune-jpeg decoder used by `roundtrip_jpeg` read only the first scan, so
  3-component images turned into green stripes after the second generation. The
  encoder now emits interleaved scans, keeping every exported JPEG readable by all
  decoders.

### Tests
- Added `jpeg_roundtrip_non_mcu_aligned_colour_is_preserved`: 500×500 (non-MCU-aligned)
  baseline q78 and progressive q65 round-trips must stay within mean RGB error 6.

---

## [1.3.0] - 2026-12-10

### Added
- **Route Bundle Export (Core, CLI & GUI):** Added `export_route_bundle` in `crust-core` writing `timeline/`, `manifest.json`, `contact_sheet.jpg`, `decay.gif`, and `route_final.<ext>`. Wired into `crust route --bundle` and the desktop studio's **Export Bundle…** button in Custom Route mode.
- **Copy Final to Clipboard (`Ctrl/Cmd+C`):** Added a **Copy Final** button and `Ctrl/Cmd+C` shortcut in `crust-app` to copy the current degraded frame directly to the system clipboard.
- **Batch CLI Mode:** `crust life`, `crust route`, and `crust fry` now accept multiple input files or directories and automatically fan out outputs into `--out`.
- **Desktop App Icon & `LICENSE`:** Added a programmatic 64×64 8×8-DCT window icon for `crust-app`, added an MIT `LICENSE` file (included in release archives), and added `cargo fmt --all -- --check` to `.github/workflows/ci.yml`.

### Fixed
- **Transparent Image Alpha Compositing:** `decode_image_bytes` (PNG/WebP/GIF/AVIF RGBA) and clipboard paste now alpha-composite transparent pixels over a white matte instead of dropping alpha raw (preventing black backgrounds or RGB fringe artifacts on transparent stickers/PNGs).
- **Windows Release Console Window:** Added `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` to `crust-app` so release builds on Windows launch cleanly without a background terminal window.
- **AVIF vs. HEIC `ftyp` Brand Detection:** Tightened ISO BMFF `ftyp` parsing in `codec.rs` to inspect major + compatible brands for `avif`/`avis`/`MA1B`/`MA1A`, returning a clear error message for unsupported iPhone HEIC/HEIF (`heic`/`mif1`) files instead of misrouting them to the AVIF decoder.

### Tests
- Added integration tests for transparent PNG alpha flattening over white matte, HEIC `ftyp` error handling, and `export_route_bundle` artifact verification.

---

## [1.2.0] - 2026-12-10

### Added
- **EXIF Orientation Auto-Bake:** `decode_image_bytes` now reads EXIF orientation tags via `ImageDecoder::orientation()` and bakes upright rotation/flips before entering any pipeline (matching real-world phone upload behavior where platforms strip EXIF after rotating).
- **BT.601 ↔ BT.709 Color-Matrix Mismatch:** Implemented `MatrixMismatch` (`Bt601AsBt709`, `Bt709AsBt601`) and `apply_matrix_mismatch` in `crust-core::color`, plus `video_bt601_as_bt709` and `video_bt709_as_bt601` platform profiles in `assets/platforms.json` (schema v3).
- **JPEG / Codec Encoder Fingerprinting:** Extended `parse_jpeg_headers` to inspect `APP0` JFIF density/units, `APP13` Photoshop IRB markers, and `DQT` table-ID bitmasks. `ForensicReport::encoder_fingerprint` identifies Adobe Photoshop (`APP13`), Google `jpegli` (3 DQT tables), Windows GDI+ / MS Paint (96×96 DPI baseline), IJG / `libjpeg` (baseline/progressive), WebP, AVIF, and PNG — displayed in both `crust analyze` (`ENCODER` column) and the desktop GUI telemetry panel.
- **Per-Stage Progress & Cooperative Cancellation:** Added `run_lifecycle_with_progress` and `run_route_with_progress` with `AtomicBool` cancellation hooks, live `egui::ProgressBar`, and a **Cancel** button in the desktop studio.
- **Clipboard Paste & Keyboard Scrubbing:** Added `arboard` clipboard image paste (**Paste** button + `Ctrl/Cmd+V`) and `←` / `→` arrow-key stepping for the Lifecycle and Route scrubbers.
- **Optional GTK3 Fallback:** Exposed `gtk3 = ["rfd/gtk3"]` feature on `crust-app` for Linux environments without `xdg-desktop-portal`.

### Fixed
- **macOS Intel Release Runner:** Updated `.github/workflows/release.yml` to build `x86_64-apple-darwin` on `macos-15-intel` instead of `macos-latest` (ARM64) so `nasm` / `rav1d` x86_64 assembly builds natively without cross-compilation failures, and included `CHANGELOG.md` in release archives.

### Tests
- Added unit and integration tests for BT.601↔BT.709 matrix mismatch math, matrix-mismatch route hops, encoder fingerprinting (Photoshop APP13, Windows GDI+ 96dpi, IJG progressive, WebP, AVIF), and cooperative cancellation.

---

## [1.1.0] - 2026-12-10

### Added
- **Pure-Rust AVIF Round-Trip:** Added real AV1/AVIF encode→decode (`ravif` + `avif-decode` with `rav1d`), `CodecFormat::Avif`, `roundtrip_avif`, and `avif_cdn` platform profile.
- **Mobile DPR Viewport Scaling & Letterboxing:** Added `apply_dpr_scale` (`1.5×` / `3×` fractional resampling) and `apply_letterbox_aspect` (`9:19` black-bar phone viewport framing), plus `phone_screenshot_dpr3x` profile.
- **Period-Adjusted Blockiness (6–16 px):** Extended `ForensicReport` with `peak_blockiness` and `peak_block_period` to detect stretched JPEG macroblock grids after Nearest/Bilinear rescaling.
- **SSIMULACRA2 Perceptual Scoring:** Integrated `ssimulacra2` in `crust-core::analyze`, `crust analyze --ref`, and the desktop telemetry sidebar.
- **Route Hop Scrubber & JSON Presets:** Added interactive hop-by-hop scrubbing in `crust-app` Custom Route mode, **Save JSON…** / **Load JSON…** route presets, and `crust route --preset <file.json>`.
- **GitHub Actions CI & Releases:** Added `.github/workflows/ci.yml` (Linux/macOS/Windows clippy + test + build) and `.github/workflows/release.yml` (tagged multi-platform release binaries).

### Fixed
- Resolved `rfd` Linux `zbus` async runtime feature requirement (`xdg-portal` + `async-std` + `common-controls-v6`).
- Eliminated all `cargo clippy --workspace --all-targets -- -D warnings` diagnostics.

---

## [1.0.0] - 2026-12-10

### Added
- Initial Rust workspace (`crust-core`, `crust-cli`, `crust-app`) implementing the full `crust-compressor` specification:
  - Real JPEG 4:2:0 (baseline & progressive), lossy VP8 WebP (`libwebp-sys`), and PNG encode→decode round-trips.
  - Exact 16-stage 2006–2024 internet lifecycle simulator (`Natural` 420 px / `Medium` 700 px q35) with seeded tolerance jitter, 1 px DCT grid slip, Display-P3 → sRGB ICC-strip matrix, localized 8 px macroblock corruption, and opt-in YCbCr floor-truncation drift.
  - Composable platform route engine backed by `assets/platforms.json` and 3 multi-generation deep-fry presets (`classic`, `deepfried`, `lowres`).
  - Forensic analyzer (JPEG DQT/SOF header parsing, `bpp`, `B/px`, Laplacian sharpness, 8 px blockiness).
  - Full bundle exporter (`timeline/`, `manifest.json`, `contact_sheet.jpg`, `decay.gif`, `meme_lifecycle_final.jpg`).
  - `crust` CLI and native dark-mode `eframe`/`egui` studio with split compare wipe, nearest-neighbor Pixel Peep zoom, and 8×8 DCT grid overlay.
