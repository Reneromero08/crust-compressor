use anyhow::{bail, Result};
use image::RgbImage;
use serde::{Deserialize, Serialize};

use crate::analyze::{compute_ssimulacra2, ForensicReport};
use crate::codec::EncodedFrame;
use crate::fry::{run_fry, FryLevel};
use crate::lifecycle::{run_lifecycle, Surface};
use crate::route::run_route;

pub const CHAIN_RECIPE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChainOp {
    Lifecycle { surface: Surface, seed: u64 },
    Route { profiles: Vec<String>, seed: u64 },
    Fry { level: FryLevel, seed: u64 },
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
