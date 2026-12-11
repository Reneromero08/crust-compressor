# Compression & Degradation Reference

This document explains every codec, implemented platform profile, lifecycle stage, deep-fry
preset, non-codec degradation mechanism, and forensic metric in **crust-compressor**. It
also lists what is not implemented, so the simulator is not mistaken for a complete model
of the internet.

Quality values are approximations. JPEG `quality` is an IJG-scale factor; WebP and AVIF
use their own encoder scales and cannot be compared numerically to JPEG QF.

---

## 1. Real Codec Round-Trips

Codec damage is real: every lifecycle stage, route hop, and fry pass encodes pixels into a
compressed bitstream and immediately decodes them back to RGB. Intentional non-codec
effects (blur, unsharp masking, grain, colour transforms) are explicit and listed in §5.

| Codec | Implementation | Subsampling / Mode | Characteristic Artifacts |
| --- | --- | --- | --- |
| **JPEG (`jpg`)** | `jpeg-encoder` (standard IJG quantization tables, **interleaved Huffman scans**) | 4:2:0 chroma subsampling; **baseline** (`SOF0`) or **progressive** (`SOF2`) | 8×8 DCT block boundaries, mosquito ringing around sharp text/edges, chroma bleed on saturated reds/blues |
| **WebP (`webp`)** | `webp` (`libwebp-sys` lossy VP8) | 4:2:0 lossy VP8 intra-frame | Waxy/painterly smoothing on fine textures; cross-codec bloat and extra ringing when later re-encoded to JPEG |
| **AVIF (`avif`)** | `ravif` + `avif-decode` (`rav1d` AV1) | Pure-Rust AV1 intra-frame (speed 8) | CDEF (Constrained Directional Enhancement Filter) plastic smoothing and flat-gradient banding |
| **PNG (`png`)** | `image` lossless PNG | Lossless 24-bit RGB | Preserves upstream artifacts intact; used for clipboard normalization and test fixtures. Lifecycle and route screenshot profiles output JPEG, not PNG |

### 1.1 JPEG interleaved-scan compatibility

`jpeg-encoder`'s optimized-Huffman mode emits **one scan per component** instead of one
interleaved scan. Some decoders (including the `image`/`zune-jpeg path used by
`roundtrip_jpeg`) decode only the first scan, so only luminance survives and the image
turns green after the second generation. This shipped in v1.3.0 and was fixed in v1.3.1 by
disabling optimized Huffman tables and keeping interleaved scans. A regression test
(`jpeg_roundtrip_non_mcu_aligned_colour_is_preserved`) covers 500×500 baseline q78 and
progressive q65. Do not re-enable optimized tables without swapping the round-trip decoder
to one that reads all scans.

### 1.2 Input normalization

Before entering any pipeline, `decode_image_bytes` applies two real-world behaviours:

1. **EXIF orientation auto-bake:** reads embedded orientation tags and physically
   rotates/flips pixels upright, matching platforms that strip EXIF after rotating.
2. **Alpha-over-white matte:** flattens transparent PNG/WebP/GIF/AVIF/clipboard pixels over
   a solid white `[255, 255, 255]` matte instead of dropping alpha raw.

HEIC/HEIF input is detected and rejected with a clear error; convert to JPEG/PNG/WebP/AVIF
first.

---

## 2. Built-In Platform Profiles (`assets/platforms.json`)

Custom routes (`crust route --via ...` or the **Route** tab) chain any combination of the
32 implemented profiles. These are a curated subset of the wider platform research matrix;
see §2.2 for what is missing.

### Messaging platforms

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Scan | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `whatsapp_standard` | WhatsApp Standard | JPEG | 1600 px | Lanczos | 52 | Baseline | Display-P3 ICC strip, heavy jitter |
| `whatsapp_hd` | WhatsApp HD (iPhone) | JPEG | 5120 px | Lanczos | 75 | Baseline | Display-P3 ICC strip |
| `whatsapp_android_hd` | WhatsApp HD (Android) | JPEG | 3120 px | Bilinear | 62 | Baseline | Display-P3 ICC strip |
| `telegram_photo` | Telegram Photo (HD 2560px) | JPEG | 2560 px | Lanczos | 82 | Baseline | Standard 4:2:0 re-encode |
| `signal_standard` | Signal Standard | JPEG | 1600 px | Lanczos | 95→50 | Baseline | Adaptive target-KB binary search (`target_max_kb: 420`, `min_quality: 50`) |
| `discord_proxy` | Discord Inline Proxy | JPEG | 4096 px (approx.) | Lanczos | 80 | Baseline | Lilliput / `libjpeg-turbo` q80 class |
| `discord_data_saver` | Discord Mobile Data Saver | JPEG | 640 px | Bilinear | 55 | Baseline | Cellular-class downscale |
| `mms_carrier` | Carrier MMS | JPEG | 1200 px | Bilinear | 75→20 | Baseline | Adaptive target-KB (`target_max_kb: 300`, `min_quality: 20`), Display-P3 ICC strip, heavy jitter |

### Passthrough / document routes

| Profile ID | Label | Behaviour |
| --- | --- | --- |
| `airdrop_passthrough` | AirDrop (Passthrough) | No resize, transforms, jitter, or lossy codec |
| `imessage_wifi_passthrough` | iMessage Wi-Fi (Passthrough) | Original-quality Apple-to-Apple path |
| `whatsapp_document` | WhatsApp Document | Document/file mode bypasses photo compression |
| `telegram_file` | Telegram Send as File | File mode bypasses photo recompression |
| `signal_document` | Signal Send as Document | Document mode bypasses photo processing |
| `email_attachment` | Email Attachment (Passthrough) | Attachment path; no recompression |

Passthrough hops short-circuit to a **lossless PNG round-trip** and skip every transform,
jitter and lossy codec. The route engine receives decoded RGB, so the original container
bytes and metadata are not preserved; the current pixel buffer is preserved exactly.

### Social feeds

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Scan | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `facebook_legacy` | Facebook Legacy (IJG q65) | JPEG | 2048 px | Lanczos | 65 | Progressive | Measured classic Facebook progressive re-encode; modern Spectrum/MozJPEG feed output can differ |
| `twitter_reencode` | Twitter / X Re-encode | JPEG | 4096 px | Lanczos | 85 | Progressive | Re-encode path only; Twitter's ≤5 MB / ≤4096 px JPEG passthrough is not modeled |
| `instagram_feed` | Instagram Feed | JPEG | 1080 px | Lanczos | 72 | Baseline | **No upscale**; subtle feed pop (`saturation: 1.12`, `contrast: 1.05`) |
| `wechat_moments` | WeChat Moments | JPEG | 1440 px | Bilinear | 58 | Baseline | Display-P3 ICC strip; research range is ~53–75 QF |
| `reddit_feed` | Reddit Feed | JPEG | — (20 MB cap) | Lanczos | 82 | Baseline | ~q80–85, EXIF stripped, WebP serving |
| `snapchat_snap` | Snapchat | JPEG | 1920 px | Bilinear | 60 | Baseline | 1080×1920 target; brightness adjustment not modeled |
| `tiktok_photo` | TikTok Photo | JPEG | 1080 px | Bilinear | 75 | Baseline | 1080-wide target; GPS/device metadata stripped |

### Modern image CDNs

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- |
| `webp_cdn` | WebP CDN (generic) | WebP | 1600 px | Lanczos | 75 (WebP) | Lossy VP8 smoothing + cross-codec mismatch; not Substack/Reddit-specific |
| `avif_cdn` | AVIF CDN (generic) | AVIF | 1600 px | Lanczos | 64 (AVIF) | Pure-Rust AV1 CDEF plastic smoothing; not Cloudflare/WordPress-specific |

### Hosts & CMS

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Scan | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `imgur_repost` | Imgur Repost | JPEG | — | Lanczos | 75 | Baseline | Above-threshold Imgur recompression; originals under threshold not modeled |
| `wordpress_media` | WordPress Media | JPEG | 2560 px | Lanczos | 82 | Baseline | WordPress default q82 and 2560 px `-scaled` threshold |

### Device captures & repost crops

| Profile ID | Label | Codec | Max Edge | Resample | Quality | Extra Effects |
| --- | --- | --- | --- | --- | --- | --- |
| `phone_screenshot` | Phone Screenshot (1.5× DPR) | JPEG | 620 px (upscale allowed) | Bilinear | 80 | `1.5×` DPR stretch, Gaussian blur `σ=0.5`, unsharp mask (`r=1.0`, `60%`, `thr=3`), heavy jitter |
| `phone_screenshot_dpr3x` | Phone Screenshot (3× Retina + 9:19 Letterbox) | JPEG | 960 px (upscale allowed) | Bilinear | 78 | `9:19` letterboxing, `3.0×` DPR stretch, blur `σ=0.45`, unsharp (`r=0.9`, `55%`, `thr=3`), heavy jitter |
| `ifunny_crop_repost` | Watermark Crop (20 px Non-Mod-8) | JPEG | 1080 px | Bilinear | 64 | Trims bottom 20 px (`20 mod 8 = 4`), shifting the 8×8 DCT grid on re-encode |

### Legacy glitches & colour-space errors

| Profile ID | Label | Codec | Quality | Extra Effects |
| --- | --- | --- | --- | --- |
| `bad_mirror` | Bad Mirror (Macroblock Glitch) | JPEG | 60 | 3 localized 8 px-aligned macroblock corruption defects |
| `moldy_ycbcr_drift` | Moldy YCbCr Floor-Truncation Drift | JPEG | 62 | 4 passes of biased YCbCr floor-truncation rounding |
| `video_bt601_as_bt709` | Video Matrix Mismatch (BT.601 → BT.709) | JPEG | 70 | SD BT.601 luma/chroma decoded with HD BT.709 matrix |
| `video_bt709_as_bt601` | Video Matrix Mismatch (BT.709 → BT.601) | JPEG | 70 | HD BT.709 capture decoded as BT.601 |

### 2.1 Profile schema and hop execution order

`schema_version` is 3. Each profile in `assets/platforms.json` supports:

- identity: `id`, `label`, `category`, `notes`
- codec: `codec` (`jpeg` / `webp` / `avif` / `png`), `quality`, `target_max_kb`, `min_quality`, `progressive`, `passthrough`
- geometry: `max_long_edge`, `allow_upscale`, `resample` (`lanczos` / `bicubic` / `bilinear` / `nearest`)
- colour: `icc_strip`, `matrix_mismatch` (`bt601_as_bt709` / `bt709_as_bt601`), `ycbcr_drift_passes`, `saturation`, `contrast`
- capture: `dpr_scale`, `letterbox_aspect`, `blur_sigma`, `unsharp_radius`, `unsharp_amount_pct`, `unsharp_threshold`
- damage: `heavy_jitter`, `corrupt_defects`, `watermark_crop_px`

`passthrough: true` makes the hop skip steps 1–12 below and perform a lossless PNG
round-trip. `quality` is ignored for PNG.

Every hop applies its operations in this fixed order, then jitters and round-trips:

1. bottom watermark crop
2. letterbox
3. DPR scale
4. Gaussian blur
5. unsharp mask
6. long-edge resize cap
7. Display-P3 ICC strip
8. BT.601/709 matrix mismatch
9. YCbCr floor-truncation drift
10. saturation/contrast
11. macroblock corruption
12. tolerance jitter
13. codec encode → decode

This order matters: for example, blur/unsharp happen before the resize cap, and ICC/matrix
changes happen after geometry. `quality` is passed to the selected codec; JPEG uses IJG
quality, WebP/AVIF use their encoder scales.

### 2.2 Implemented vs researched coverage

Implemented: the 32 profiles above — passthrough/document (6), WhatsApp (3 modes), Telegram
photo, Signal standard, Discord (2 modes), MMS, Facebook legacy, Twitter re-encode, Instagram
feed, WeChat, Reddit, Snapchat, TikTok, Imgur, WordPress, generic WebP/AVIF CDNs, phone
screenshot (1.5×/3×), watermark crop, bad mirror, moldy YCbCr, and BT.601/709 mismatches.
Lifecycle stages additionally emulate ImageShack, Photobucket, 4chan, Tumblr, 9GAG, Imgur,
and Google cache as fixed stages, not selectable route profiles.

Not implemented yet:

| Category | Missing routes |
| --- | --- |
| Lossless / passthrough | Twitter JPEG passthrough, Flickr originals, Wayback captures |
| Messaging | iMessage MMS, Signal HD, Facebook Messenger, LINE, Viber, KakaoTalk |
| Social | LinkedIn, Pinterest, Tumblr, 9GAG, YouTube thumbnails |
| Hosts | ImageShack, Photobucket, TinyPic, Flickr |
| Web / CMS / CDN | Shopify, Cloudflare Polish, Medium, Substack, Google Images |
| Cloud / email | Google Photos Storage Saver, iCloud Shared Albums, Gmail/Outlook inline image resampling |
| OS / format | HEIC/HEIF conversion, HDR gain maps, animated GIF→MP4/WebP |

These are documented candidates, not claims. Adding one requires a profile; passthrough
routes already short-circuit through the lossless PNG path in `route.rs`.

---

## 3. The 2006–2024 Internet Lifecycle (`crust life`)

Simulates a single image surviving 18 years of reposts across image hosts, forums, social
networks, screenshots, and web caches. Every stage applies seeded tolerance jitter before
its JPEG round-trip: ±0.8% per-channel gain, ±1.2% exposure, Gaussian grain, a **15% chance**
of a 1 px DCT-grid slip, **±3 QF**, and a 12% chance of a progressive save on baseline
stages.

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
| 11 | 2018-07-19 | Twitter 2018 | Keep | 85 | Progressive | Baseline → progressive switch |
| 12 | 2019-11-05 | Facebook group 2019 | Keep | 65 | Progressive | — |
| 13* | 2019-12-02 | Bad mirror 2019 | Keep | 60 | Baseline | 3 localized macroblock defects |
| 14* | 2020-05-03 | Instagram 2020 | Cap 1080 px (Lanczos) | 72 | Baseline | `sat 1.12`, `contrast 1.05` |
| 15* | 2022-01-27 | Screenshot 2022 | Blur 0.5 → unsharp → 620 px (Bilinear) | 80 | Baseline | Heavy jitter + sharpening halos |
| 16* | 2024-11-30 | Google cache 2024 | 320 px Bilinear → 2 defects → blur 0.3 → 420 px Bilinear | 50 | Baseline | Final **Natural** surface (420 px) |

\* **Surface modes:**
- **`Natural` (16 stages):** runs stages 01–16, ending in the 420 px Google cache thumbnail.
- **`Medium` (13 stages):** runs stages 01–12, then a single final hop: 500 → 700 px
  Lanczos upscale at nominal q35 baseline.

---

## 4. Deep-Fry Presets (`crust fry`)

Every arrow is a real JPEG encode → decode round-trip. The exact chains in
`crates/crust-core/src/fry.rs` are:

| Preset | Pass 1 | Pass 2 | Pass 3 | Pass 4 | Final |
| --- | --- | --- | --- | --- | --- |
| `classic` (1080 px) | 560 px Lanczos → q26 | 430 px Lanczos + unsharp `0.8/70/thr2` → q22 | 470 px Bilinear (upscale) + unsharp `0.7/60/thr2` → q19 | — | 1080 px **Nearest** → q80 |
| `deepfried` (1000 px) | 480 px Lanczos → q22 | 360 px Lanczos + noise σ10 + unsharp `1.0/80/thr3` → q18 | 340 px Bilinear + unsharp `1.0/90/thr3` → q15 | 380 px Bilinear (upscale) + unsharp `0.8/70/thr2` → q16 | 1000 px **Nearest** → q78 |
| `lowres` (900 px) | 380 px Lanczos → q24 | 300 px Lanczos + unsharp `0.9/70/thr2` → q18 | 900 px **Nearest** → q30 | 900 px → q20 (final) | — |

Unsharp values are radius / amount % / threshold. The nearest-neighbour blowups freeze the
already-baked JPEG grid into chunky pixels; they do not add new detail.

---

## 5. Non-Codec Degradation Mechanics

- **Tolerance jitter & 1 px DCT-grid slip:** each stage applies per-channel gain drift
  (±0.8%), exposure wobble (±1.2%), Gaussian grain (`σ = 0.4 + 0.13 × stage`, plus 0–2 on
  heavy stages), a 15% chance of a 1 px crop-and-restore slip, ±3 quality variance, and a
  12% progressive flip. Every generation re-encodes; the slip only sometimes misaligns the
  grid, which is why repeated saves are not perfectly idempotent.
- **Non-mod-8 watermark crop (20 px):** trimming a 20 px attribution bar (`20 mod 8 = 4`)
  shifts every subsequent row by half a macroblock, increasing inter-block DCT error.
- **Display-P3 → sRGB ICC stripping:** applies the linear Display-P3-to-sRGB chromaticity
  matrix (`[[0.8225, 0.1775, 0], [0.0332, 0.9668, 0], [0.0171, 0.0724, 0.9105]]`),
  desaturating vivid reds (`(255,0,0) → ~(234,51,35)`) and greens
  (`(0,255,0) → ~(117,251,76)`), matching apps that strip embedded P3 profiles.
- **BT.601 ↔ BT.709 matrix mismatch:** simulates video-frame captures or transcoders that
  encode YCbCr with one standard and decode with the other. `BT.601 → BT.709` pushes reds
  toward orange and darkens greens; `BT.709 → BT.601` darkens reds and pushes greens toward
  yellow-green.
- **YCbCr floor-truncation drift (“moldy green”):** four passes of biased integer
  floor-truncation during `RGB → YCbCr → RGB`, pulling neutrals toward dark green.
- **Mobile DPR scaling & 9:19 letterboxing:** simulates viewing on a high-DPI phone screen
  (`1.5×` or `3.0×` fractional scaling, optional vertical black bars) before a screenshot
  is re-uploaded.
- **Localized 8 px macroblock corruption:** corrupts 8×8-aligned blocks (content swaps,
  chroma shifts, tone shifts) without destroying the whole frame, mimicking partial bit-rot
  or bad mirror caches.

---

## 6. Forensic Telemetry & Encoder Fingerprinting

`crust analyze` and the studio's right-hand **Forensic Telemetry** panel measure:

| Metric | Meaning |
| --- | --- |
| **Dims / Size** | Pixel dimensions and encoded byte size in KB |
| **bpp / B/px** | Bits per pixel (`bytes × 8 / pixels`) and bytes per pixel |
| **qY / qC** | Estimated IJG luma (`DQT 0`) and chroma (`DQT 1`) quality factors parsed from JPEG `0xFFDB` markers |
| **Scan** | `base` (`SOF0` `0xFFC0`) vs. `prog` (`SOF2` `0xFFC2`) |
| **Laplacian** | Variance of the 3×3 Laplacian edge operator — micro-contrast/sharpness |
| **Block (8px)** | Ratio of gradient energy on 8 px boundaries vs. interior pixels (`> 1.35` suggests visible JPEG blocking) |
| **Peak Block** | Scans periods `6..=16 px` (`val@Npx`) to catch rescaled JPEG blocks (e.g. 1.5× upscale moves 8 px blocks onto 12 px) |
| **SSIMULACRA2** | Perceptual score vs. original (`100` = identical; `<70` noticeable; `<40` heavily degraded) |
| **Encoder Fingerprint** | `Adobe Photoshop (APP13)`, `Google jpegli (3 DQT)`, `Windows GDI+ / MS Paint (96 dpi)`, `IJG / libjpeg (baseline/progressive)`, `WebP (VP8/VP8L)`, `AVIF (AV1)`, or `PNG (lossless)` |

### 6.1 Metric caveats

- `qY/qC` are **best-fit IJG estimates** from the DQT tables. Custom platform tables or
  non-IJG encoders may not map cleanly to a quality number; treat these as forensic hints,
  not ground truth.
- JPEG `quality` is IJG-scale. WebP and AVIF quality values are codec-native and not
  numerically comparable to JPEG QF.
- `bpp` is content-dependent: a flat meme and a detailed portrait at the same quality have
  very different values. Compare like content and like dimensions.
- Laplacian sharpness is content-dependent; use it to compare the same image across stages,
  not across unrelated images.
- Blockiness `> 1.35` is a rule of thumb. Rescaled images need the period-adjusted
  `peak_blockiness` because the 8 px grid may sit on 6–16 px periods.
- SSIMULACRA2 is relative to the supplied reference. Scores can go negative on extreme
  degradation; that is a valid output, not an error.
- Platform quality factors in this document are approximations from third-party
  measurements and can change by client, app version, network, and image content.
