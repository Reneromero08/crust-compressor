# Compression & Degradation Reference

This document explains every codec, built-in platform profile, lifecycle stage, deep-fry preset, non-codec degradation mechanism, and forensic metric implemented in **crust-compressor**.

---

## 1. Real Codec Round-Trips

Every stage in `crust` encodes pixels into a real compressed bitstream and immediately decodes them back to RGB. Nothing is faked with blur/noise shaders.

| Codec | Implementation | Subsampling / Mode | Characteristic Artifacts |
| --- | --- | --- | --- |
| **JPEG (`jpg`)** | `jpeg-encoder` (IJG quantization tables, optimized Huffman) | 4:2:0 chroma subsampling; **baseline** (`SOF0`) or **progressive** (`SOF2`) | 8×8 DCT block boundaries, mosquito ringing around sharp text/edges, chroma bleed on saturated reds/blues |
| **WebP (`webp`)** | `webp` (`libwebp-sys` lossy VP8) | 4:2:0 lossy VP8 intra-frame | Waxy/painterly smoothing on fine textures; causes **cross-codec bloat** and extra ringing when later re-encoded to JPEG |
| **AVIF (`avif`)** | `ravif` + `avif-decode` (`rav1d` AV1) | Pure-Rust AV1 intra-frame (speed 8) | CDEF (Constrained Directional Enhancement Filter) plastic smoothing and flat-gradient banding |
| **PNG (`png`)** | `image` lossless PNG | Lossless 24-bit RGB | Preserves upstream artifacts intact (used for intermediate screenshot captures and clipboard normalization) |

### Input Normalization
Before entering any pipeline, `decode_image_bytes` applies two real-world platform behaviors:
1. **EXIF Orientation Auto-Bake:** Reads embedded EXIF orientation tags and physically rotates/flips pixels upright, matching how social platforms strip EXIF after rotating smartphone photos.
2. **Alpha-over-White Matte Compositing:** Flattens transparent PNG/WebP/GIF/AVIF/clipboard images over a solid white `[255, 255, 255]` matte rather than dropping alpha raw (preventing black backgrounds or hidden RGB fringe).

---

## 2. Built-In Platform Profiles (`assets/platforms.json`)

Custom routes (`crust route --via ...` or the **Route** tab in `crust-app`) chain any combination of these 21 profiles.

### Messaging Platforms

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Scan | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `whatsapp_standard` | WhatsApp Standard | JPEG | 1600 px | Lanczos | 52 | Baseline | Display-P3 ICC strip, heavy jitter |
| `whatsapp_hd` | WhatsApp HD (iPhone) | JPEG | 5120 px | Lanczos | 75 | Baseline | Display-P3 ICC strip |
| `whatsapp_android_hd` | WhatsApp HD (Android) | JPEG | 3120 px | Bilinear | 62 | Baseline | Display-P3 ICC strip |
| `telegram_photo` | Telegram Photo (HD 2560px) | JPEG | 2560 px | Lanczos | 82 | Baseline | Standard 4:2:0 re-encode |
| `signal_standard` | Signal Standard | JPEG | 1600 px | Lanczos | 68 | Baseline | Adaptive ~420 KB target class |
| `discord_proxy` | Discord Inline Proxy | JPEG | 4096 px | Lanczos | 80 | Baseline | Lilliput / `libjpeg-turbo` q80 class |
| `discord_data_saver` | Discord Mobile Data Saver | JPEG | 640 px | Bilinear | 55 | Baseline | Cellular 360p-class downscale |
| `mms_carrier` | Carrier MMS | JPEG | 1200 px | Bilinear | 40 | Baseline | Display-P3 ICC strip, heavy jitter (70–90% detail loss) |

### Social Feeds

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Scan | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `facebook_legacy` | Facebook Legacy (IJG q65) | JPEG | 2048 px | Lanczos | 65 | Progressive | Measured classic Facebook progressive re-encode |
| `twitter_reencode` | Twitter / X Re-encode | JPEG | 4096 px | Lanczos | 85 | Progressive | High-QF progressive transcode |
| `instagram_feed` | Instagram Feed | JPEG | 1080 px | Lanczos | 72 | Baseline | Subtle feed pop (`saturation: 1.12`, `contrast: 1.05`) |
| `wechat_moments` | WeChat Moments | JPEG | 1440 px | Bilinear | 58 | Baseline | Display-P3 ICC strip |

### Modern Image CDNs

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Scan | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `webp_cdn` | WebP CDN (Substack / Reddit) | WebP | 1600 px | Lanczos | 75 | — | Lossy VP8 smoothing + cross-codec mismatch |
| `avif_cdn` | AVIF CDN (Cloudflare Polish / WP 6.5+) | AVIF | 1600 px | Lanczos | 64 | — | Pure-Rust AV1 CDEF plastic smoothing |

### Device Captures & Repost Crops

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- |
| `phone_screenshot` | Phone Screenshot (1.5x DPR) | JPEG | 620 px (upscale allowed) | Bilinear | 80 | `1.5×` DPR stretch, Gaussian blur `σ=0.5`, unsharp mask (`r=1.0`, `60%`, `thr=3`), heavy jitter |
| `phone_screenshot_dpr3x` | Phone Screenshot (3x Retina + 9:19 Letterbox) | JPEG | 960 px (upscale allowed) | Bilinear | 78 | `9:19` vertical black-bar letterboxing, `3.0×` DPR stretch, blur `σ=0.45`, unsharp (`r=0.9`, `55%`, `thr=3`), heavy jitter |
| `ifunny_crop_repost` | Watermark Crop (20px Non-Mod-8) | JPEG | 1080 px | Bilinear | 64 | Trims bottom 20 px (`20 mod 8 = 4`), misaligning the entire 8×8 DCT grid on re-encode |

### Legacy Glitches & Color-Space Errors

| Profile ID | Label | Codec | Quality | Extra Effects |
| --- | --- | --- | --- | --- |
| `bad_mirror` | Bad Mirror (Macroblock Glitch) | JPEG | 60 | 3 localized 8 px-aligned macroblock corruption defects |
| `moldy_ycbcr_drift` | Moldy YCbCr Floor-Truncation Drift | JPEG | 62 | 4 passes of biased integer floor-truncation YCbCr rounding (authentic moldy-green cast) |
| `video_bt601_as_bt709` | Video Matrix Mismatch (BT.601 → BT.709) | JPEG | 70 | SD BT.601 luma/chroma decoded with HD BT.709 matrix (orange-shifted reds, darkened greens) |
| `video_bt709_as_bt601` | Video Matrix Mismatch (BT.709 → BT.601) | JPEG | 70 | HD BT.709 video capture decoded as BT.601 (darkened reds, sickly yellow-green shift) |

---

## 3. The 2006–2024 Internet Lifecycle (`crust life`)

Simulates a single image surviving 18 years of reposts across image hosts, forums, social networks, screenshots, and web caches. Every stage applies seeded tolerance jitter (`±2` QF, 1 px DCT grid slip, subtle sensor/re-encode grain) before its JPEG round-trip.

| Stage | Date | Platform | Geometry & Resample | Nominal QF | Scan | Special Events |
| --- | --- | --- | --- | --- | --- | --- |
| 01 | 2006-11-14 | ImageShack | Cap 520 px (Lanczos) | 82 | Baseline | — |
| 02 | 2008-03-02 | Photobucket | Cap 500 px (Lanczos) | 78 | Baseline | — |
| 03 | 2009-08-21 | 4chan | Keep | 78 | Baseline | — |
| 04 | 2010-04-09 | Forum repost | Keep | 76 | Baseline | — |
| 05 | 2010-08-17 | HD reupload | Upscale 750 px (Bicubic) | 74 | Baseline | Stretches earlier 8×8 blocks |
| 06 | 2011-06-15 | Facebook 2011 | Cap 640 px (Lanczos) | 60 | Baseline | — |
| 07 | 2012-12-08 | Tumblr 2012 | Cap 500 px (Lanczos) | 78 | Baseline | — |
| 08 | 2013-03-22 | 9GAG 2013 | Keep | 58 | Baseline | — |
| 09 | 2014-09-30 | Imgur 2014 | Keep | 80 | Baseline | — |
| 10 | 2016-02-11 | WhatsApp 2016 | Keep | 52 | Baseline | Display-P3 ICC strip + heavy jitter |
| 11 | 2018-07-19 | Twitter 2018 | Keep | 85 | Progressive | Baseline → Progressive switch |
| 12 | 2019-11-05 | Facebook group 2019 | Keep | 65 | Progressive | — |
| 13* | 2019-12-02 | Bad mirror 2019 | Keep | 60 | Baseline | 3 localized macroblock defects |
| 14* | 2020-05-03 | Instagram 2020 | Cap 1080 px (Lanczos) | 72 | Baseline | `sat 1.12`, `contrast 1.05` |
| 15* | 2022-01-27 | Screenshot 2022 | Blur 0.5 → Unsharp → 620 px (Bilinear) | 80 | Baseline | Heavy jitter + sharpening halos |
| 16* | 2024-11-30 | Google cache 2024 | 320 px Bilinear → 2 defects → Blur 0.3 → 420 px Bilinear | 50 | Baseline | Final **Natural** surface (420 px) |

\* **Surface Modes:**
- **`Natural` (16 stages):** Runs stages 01–16, ending in the 420 px Google cache thumbnail.
- **`Medium` (13 stages):** Runs stages 01–12, then forks into a single final hop: `500 → 700 px` Lanczos upscale at nominal **q35** baseline.

---

## 4. Deep-Fry Presets (`crust fry`)

Multi-generation intentional destruction presets using nearest-neighbor/bilinear scaling, aggressive saturation/contrast boosts, noise injection, and low-QF JPEG loops:

| Preset | Target Width | Resample & Loop Character |
| --- | --- | --- |
| `classic` | 1080 px | Nearest-neighbor crunch + high-contrast multi-pass JPEG re-encoding |
| `deepfried` | 1000 px | Extreme saturation/contrast, high-frequency noise injection, repeated low-QF JPEG cycles |
| `lowres` | 900 px | Heavy downscale + q20 JPEG crunch + upscale back to 900 px for chunky macroblocks |

---

## 5. Non-Codec Degradation Mechanics

- **Tolerance Jitter & 1 px DCT Grid Slip:** Re-encoding the exact same pixel grid with the same quantization table is nearly idempotent in JPEG. Real reposts shift slightly because of crops, padding, or client transforms. `crust` introduces a seeded 1 px spatial slip and `±2` quality variance so every generation genuinely re-quantizes misaligned 8×8 blocks.
- **Non-Mod-8 Watermark Crop (20 px):** Trimming a 20 px attribution bar (`20 mod 8 = 4`) shifts every subsequent row by half a macroblock, maximizing inter-block DCT error.
- **Display-P3 → sRGB ICC Stripping:** Applies the exact linear Display-P3-to-sRGB chromaticity matrix (`[[0.8225, 0.1775, 0], [0.0332, 0.9668, 0], [0.0171, 0.0724, 0.9105]]`), desaturating vivid reds (`(255,0,0) → ~(234,51,35)`) and greens (`(0,255,0) → ~(117,251,76)`) just like mobile apps that strip embedded P3 ICC profiles.
- **BT.601 ↔ BT.709 Matrix Mismatch:** Simulates video-frame captures or transcoders that encode YCbCr with one broadcast standard and decode with the other:
  - `BT.601 → BT.709`: pushes reds toward orange (`~(255,25,0)`) and darkens greens (`~(0,216,0)`).
  - `BT.709 → BT.601`: darkens reds (`~(233,0,2)`) and pushes greens toward sickly yellow-green (`~(20,255,8)`).
- **YCbCr Floor-Truncation Drift ("Moldy Green"):** Legacy integer encoders that truncate instead of rounding during `RGB → YCbCr → RGB` accumulate a `-0.5` bias per pass, pulling neutrals toward dark green over repeated generations.
- **Mobile DPR Scaling & 9:19 Letterboxing:** Simulates viewing an image on a high-DPI phone screen (`1.5×` or `3.0×` fractional viewport scaling, optional `9:19` vertical black bars) before taking a screenshot and re-uploading.
- **Localized 8 px Macroblock Corruption:** Corrupts discrete 8×8-aligned blocks (color channel swaps, DC/AC glitches, shifted strips) without destroying the whole frame, mimicking partial bit-rot or bad mirror caches.

---

## 6. Forensic Telemetry & Encoder Fingerprinting

`crust analyze` (and the studio's right-hand Forensic Telemetry panel) measures:

| Metric | Meaning |
| --- | --- |
| **Dims / Size** | Pixel dimensions and encoded byte size in KB |
| **bpp / B/px** | Bits per pixel (`bytes × 8 / pixels`) and bytes per pixel — drops steeply under heavy compression |
| **qY / qC** | Estimated IJG luma (`DQT 0`) and chroma (`DQT 1`) quality factors parsed directly from JPEG `0xFFDB` markers |
| **Scan** | `base` (`SOF0` `0xFFC0`) vs. `prog` (`SOF2` `0xFFC2`) |
| **Laplacian** | Variance of the 3×3 Laplacian edge operator — measures micro-contrast and sharpness loss |
| **Block (8px)** | Ratio of pixel gradient energy on 8 px boundaries vs. interior pixels (`> 1.35` indicates visible JPEG blocking) |
| **Peak Block** | Scans periods `6..=16 px` (`val@Npx`) to catch **rescaled** JPEG blocks (e.g., a 1.5× upscale moves 8 px blocks onto a 12 px grid) |
| **SSIMULACRA2** | Modern perceptual quality score vs. original (`100` = identical, `< 70` = noticeable degradation, `< 40` = heavily degraded) |
| **Encoder Fingerprint** | Identifies `Adobe Photoshop (APP13)`, `Google jpegli (3 DQT)`, `Windows GDI+ / MS Paint (96dpi)`, `IJG / libjpeg (baseline/progressive)`, `WebP (VP8/VP8L)`, `AVIF (AV1)`, or `PNG (lossless)` |
