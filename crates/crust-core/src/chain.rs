use anyhow::{bail, Result};
use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::analyze::{analyze_image_with_ref, compute_ssimulacra2, ForensicReport};
#[cfg(feature = "caption")]
use crate::caption::{apply_caption_bake, AspectCrop, CaptionFont, CaptionSize, CaptionStyle};
#[cfg(feature = "caption")]
use crate::codec::roundtrip_png;
use crate::codec::{recompress_to_target_kb, EncodedFrame};
use crate::fry::{run_fry, FryLevel};
use crate::lifecycle::{run_lifecycle, Surface};
use crate::route::run_route;

pub const CHAIN_RECIPE_VERSION: u32 = 1;
const DNA_PREFIX: &str = "CRUST2-";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChainOp {
    Lifecycle {
        surface: Surface,
        seed: u64,
    },
    Route {
        profiles: Vec<String>,
        seed: u64,
    },
    Fry {
        level: FryLevel,
        seed: u64,
    },
    #[cfg(feature = "caption")]
    Caption {
        text: String,
        #[serde(default)]
        style: CaptionStyle,
        #[serde(default)]
        font: CaptionFont,
        #[serde(default)]
        size: CaptionSize,
        #[serde(default)]
        crop: AspectCrop,
    },
    TargetKb {
        target_kb: u32,
        #[serde(default)]
        progressive: bool,
    },
}

impl ChainOp {
    pub fn display_label(&self) -> String {
        match self {
            ChainOp::Lifecycle { surface, .. } => format!("Lifecycle ({})", surface.as_str()),
            ChainOp::Route { profiles, .. } => {
                if profiles.len() == 1 {
                    format!("Route ({})", profiles[0])
                } else {
                    format!("Route ({} hops)", profiles.len())
                }
            }
            ChainOp::Fry { level, .. } => format!("Fry ({})", level.as_str()),
            #[cfg(feature = "caption")]
            #[cfg(feature = "caption")]
            ChainOp::Caption { style, .. } => format!("Caption ({})", style.as_str()),
            ChainOp::TargetKb { target_kb, .. } => format!("Cap ({target_kb} KB)"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChainRecipe {
    pub version: u32,
    pub ops: Vec<ChainOp>,
}

impl ChainRecipe {
    pub fn new(ops: Vec<ChainOp>) -> Self {
        Self {
            version: CHAIN_RECIPE_VERSION,
            ops,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(raw: &str) -> Result<Self> {
        let recipe: Self = serde_json::from_str(raw)?;
        if recipe.version != CHAIN_RECIPE_VERSION {
            bail!("unsupported chain recipe version {}", recipe.version);
        }
        if recipe.ops.is_empty() {
            bail!("chain recipe contains no operations");
        }
        Ok(recipe)
    }

    /// Encode this recipe as a compact shareable `CRUST2-...` DNA code.
    pub fn to_dna_code(&self) -> Result<String> {
        let json = serde_json::to_vec(self)?;
        Ok(format!("{}{}", DNA_PREFIX, base64url_encode(&json)))
    }

    /// Decode a `CRUST2-...` DNA code back into a `ChainRecipe`.
    pub fn from_dna_code(code: &str) -> Result<Self> {
        let trimmed = code.trim();
        let payload = trimmed
            .strip_prefix(DNA_PREFIX)
            .ok_or_else(|| anyhow::anyhow!("DNA code must start with {DNA_PREFIX}"))?;
        let bytes = base64url_decode(payload)?;
        let raw = String::from_utf8(bytes)?;
        Self::from_json(&raw)
    }
}

#[derive(Debug, Clone)]
pub struct ChainStepOutput {
    pub label: String,
    pub op: ChainOp,
    pub frame: EncodedFrame,
    pub report: ForensicReport,
    pub cumulative_ssim2: Option<f64>,
}

/// Executes a sequence of `ChainOp` steps starting from `base_rgb`, returning
/// each intermediate step's encoded frame, forensic report, and cumulative
/// SSIMULACRA2 score against `base_rgb`.
pub fn run_chain(base_rgb: &RgbImage, ops: &[ChainOp]) -> Result<Vec<ChainStepOutput>> {
    if ops.is_empty() {
        bail!("chain contains no operations");
    }

    let mut current_rgb = base_rgb.clone();
    let mut outputs = Vec::with_capacity(ops.len());

    for op in ops {
        let (frame, report) = match op {
            ChainOp::Lifecycle { surface, seed } => {
                let run = run_lifecycle(&current_rgb, *surface, *seed)?;
                let final_stage = run.final_stage().clone();
                (final_stage.frame, final_stage.report)
            }
            ChainOp::Route { profiles, seed } => {
                let run = run_route(&current_rgb, profiles, *seed)?;
                let final_hop = run.final_hop().clone();
                (final_hop.frame, final_hop.report)
            }
            ChainOp::Fry { level, seed } => {
                let res = run_fry(&current_rgb, *level, *seed)?;
                (res.frame, res.report)
            }
            #[cfg(feature = "caption")]
            ChainOp::Caption {
                text,
                style,
                font,
                size,
                crop,
            } => {
                let baked = apply_caption_bake(&current_rgb, text, *style, *font, *size, *crop);
                let frame = roundtrip_png(&baked)?;
                let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, &current_rgb);
                (frame, report)
            }
            ChainOp::TargetKb {
                target_kb,
                progressive,
            } => {
                let frame = recompress_to_target_kb(&current_rgb, *target_kb, *progressive)?;
                let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, &current_rgb);
                (frame, report)
            }
        };

        let cumulative_ssim2 = compute_ssimulacra2(base_rgb, &frame.rgb);
        current_rgb = frame.rgb.clone();

        outputs.push(ChainStepOutput {
            label: op.display_label(),
            op: op.clone(),
            frame,
            report,
            cumulative_ssim2,
        });
    }

    Ok(outputs)
}

const B64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64_TABLE[((n >> 18) & 63) as usize] as char);
        out.push(B64_TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_TABLE[((n >> 6) & 63) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64_TABLE[(n & 63) as usize] as char);
        }
    }
    out
}

fn b64_val(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'-' => Some(62),
        b'_' => Some(63),
        _ => None,
    }
}

fn base64url_decode(input: &str) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace() && *b != b'=')
        .collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut i = 0;
    while i < bytes.len() {
        let rem = bytes.len() - i;
        if rem == 1 {
            bail!("invalid DNA base64 length");
        }
        let v0 = b64_val(bytes[i]).ok_or_else(|| anyhow::anyhow!("invalid DNA character"))?;
        let v1 = b64_val(bytes[i + 1]).ok_or_else(|| anyhow::anyhow!("invalid DNA character"))?;
        let v2 = if rem > 2 {
            b64_val(bytes[i + 2]).ok_or_else(|| anyhow::anyhow!("invalid DNA character"))?
        } else {
            0
        };
        let v3 = if rem > 3 {
            b64_val(bytes[i + 3]).ok_or_else(|| anyhow::anyhow!("invalid DNA character"))?
        } else {
            0
        };
        let n = (v0 << 18) | (v1 << 12) | (v2 << 6) | v3;
        out.push(((n >> 16) & 0xff) as u8);
        if rem > 2 {
            out.push(((n >> 8) & 0xff) as u8);
        }
        if rem > 3 {
            out.push((n & 0xff) as u8);
        }
        i += 4;
    }
    Ok(out)
}

#[cfg(test)]
mod dna_tests {
    use super::*;

    #[test]
    fn dna_code_roundtrip() {
        let recipe = ChainRecipe::new(vec![
            #[cfg(feature = "caption")]
            #[cfg(feature = "caption")]
            ChainOp::Caption {
                text: "BOTTOM TEXT".to_string(),
                style: CaptionStyle::ImpactOverlay,
                font: CaptionFont::Impact,
                size: CaptionSize::Large,
                crop: AspectCrop::Square1x1,
            },
            ChainOp::Fry {
                level: FryLevel::DeepFried,
                seed: 42,
            },
            ChainOp::TargetKb {
                target_kb: 25,
                progressive: false,
            },
        ]);
        let code = recipe.to_dna_code().expect("encode dna");
        assert!(code.starts_with("CRUST2-"));
        let decoded = ChainRecipe::from_dna_code(&code).expect("decode dna");
        assert_eq!(decoded, recipe);
    }
}
