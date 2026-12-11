use crate::codec::CodecFormat;
use crate::color::MatrixMismatch;
use crate::resample::ResampleFilter;
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const PLATFORMS_JSON: &str = include_str!("../../../assets/platforms.json");

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformCatalog {
    pub schema_version: u32,
    pub profiles: Vec<PlatformProfile>,
}

/// Serializable custom route preset for saving/loading hop chains as JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RoutePreset {
    pub name: String,
    pub hops: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformProfile {
    pub id: String,
    pub label: String,
    pub category: String,
    pub codec: CodecFormat,
    #[serde(default)]
    pub max_long_edge: Option<u32>,
    #[serde(default)]
    pub allow_upscale: bool,
    #[serde(default = "default_resample")]
    pub resample: ResampleFilter,
    pub quality: u8,
    /// Optional adaptive file-size budget in KiB; when set, the encoder binary-searches
    /// quality down from `quality` to `min_quality` to fit within this limit.
    #[serde(default)]
    pub target_max_kb: Option<u32>,
    /// Minimum quality floor used with `target_max_kb` (defaults to 20 when unset).
    #[serde(default)]
    pub min_quality: Option<u8>,
    /// When true, the hop carries the current RGB through a lossless PNG
    /// round-trip and skips all transforms, jitter, and lossy codecs.
    #[serde(default)]
    pub passthrough: bool,
    #[serde(default)]
    pub progressive: bool,
    #[serde(default)]
    pub icc_strip: bool,
    #[serde(default)]
    pub matrix_mismatch: Option<MatrixMismatch>,
    #[serde(default)]
    pub heavy_jitter: bool,
    #[serde(default)]
    pub dpr_scale: Option<f32>,
    #[serde(default)]
    pub letterbox_aspect: Option<[u32; 2]>,
    #[serde(default)]
    pub blur_sigma: Option<f32>,
    #[serde(default)]
    pub unsharp_radius: Option<f32>,
    #[serde(default)]
    pub unsharp_amount_pct: Option<f32>,
    #[serde(default)]
    pub unsharp_threshold: Option<u8>,
    #[serde(default)]
    pub saturation: Option<f32>,
    #[serde(default)]
    pub contrast: Option<f32>,
    #[serde(default)]
    pub corrupt_defects: Option<usize>,
    #[serde(default)]
    pub watermark_crop_px: Option<u32>,
    #[serde(default)]
    pub ycbcr_drift_passes: Option<u8>,
    #[serde(default)]
    pub notes: String,
}

fn default_resample() -> ResampleFilter {
    ResampleFilter::Lanczos
}

static CATALOG: OnceLock<PlatformCatalog> = OnceLock::new();

/// Return the embedded platform profiles catalog parsed from `assets/platforms.json`.
pub fn builtin_catalog() -> &'static PlatformCatalog {
    CATALOG.get_or_init(|| {
        serde_json::from_str(PLATFORMS_JSON).expect("embedded assets/platforms.json must be valid")
    })
}

/// Return all built-in platform profiles.
pub fn all_profiles() -> &'static [PlatformProfile] {
    &builtin_catalog().profiles
}

/// Look up a built-in platform profile by its ID (case-insensitive).
pub fn find_profile(id: &str) -> Result<&'static PlatformProfile> {
    let needle = id.trim().to_ascii_lowercase();
    all_profiles()
        .iter()
        .find(|p| p.id.to_ascii_lowercase() == needle)
        .ok_or_else(|| anyhow!("unknown platform profile '{}'", id))
}
