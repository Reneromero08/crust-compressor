use crust_core::{
    decode_image_bytes, CodecFormat, EncodedFrame, ForensicReport, FryLevel, Surface,
};
use image::RgbImage;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareTarget {
    Original,
    Previous,
}

#[derive(Debug, Clone)]
pub struct CompactFrame {
    pub bytes: Vec<u8>,
    pub format: CodecFormat,
    pub quality: u8,
    pub progressive: bool,
}

impl CompactFrame {
    pub fn from_encoded(frame: &EncodedFrame) -> Self {
        Self {
            bytes: frame.bytes.clone(),
            format: frame.format,
            quality: frame.quality,
            progressive: frame.progressive,
        }
    }

    /// Decodes JPEG, PNG, WebP, and AVIF through crust-core's format dispatcher.
    pub fn decode_rgb(&self) -> anyhow::Result<RgbImage> {
        decode_image_bytes(&self.bytes)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum OpKind {
    Lifecycle { surface: Surface, seed: u64 },
    Route { profiles: Vec<String>, seed: u64 },
    Fry { level: FryLevel, seed: u64 },
}

#[derive(Debug, Clone)]
pub struct HistoryOp {
    pub label: String,
    pub kind: OpKind,
    pub output: CompactFrame,
    pub report: ForensicReport,
    /// Optional cumulative SSIMULACRA2 against the original base image.
    pub cumulative_ssim2: Option<f64>,
}

#[derive(Debug, Default, Clone)]
pub struct OpStack {
    ops: Vec<HistoryOp>,
    /// 0 = base/original image; k = ops[0..k] applied.
    cursor: usize,
}

impl OpStack {
    pub fn clear(&mut self) {
        self.ops.clear();
        self.cursor = 0;
    }

    pub fn push(&mut self, op: HistoryOp) {
        self.ops.truncate(self.cursor);
        self.ops.push(op);
        self.cursor = self.ops.len();
    }

    pub fn can_undo(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_redo(&self) -> bool {
        self.cursor < self.ops.len()
    }

    pub fn undo(&mut self) -> bool {
        if self.can_undo() {
            self.cursor -= 1;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.can_redo() {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn len(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    /// Every op in the stack, including redoable ops past the cursor.
    pub fn all(&self) -> &[HistoryOp] {
        &self.ops
    }

    /// Operations currently applied up to `cursor`.
    pub fn applied(&self) -> &[HistoryOp] {
        &self.ops[..self.cursor]
    }

    pub fn current(&self) -> Option<&HistoryOp> {
        self.cursor.checked_sub(1).and_then(|i| self.ops.get(i))
    }

    /// The op immediately before `current()`. `None` means the previous state is
    /// the base/original image.
    pub fn previous(&self) -> Option<&HistoryOp> {
        self.cursor.checked_sub(2).and_then(|i| self.ops.get(i))
    }
}

pub const CHAIN_RECIPE_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChainRecipe {
    pub version: u32,
    pub ops: Vec<OpKind>,
}

impl ChainRecipe {
    pub fn from_stack(stack: &OpStack) -> Self {
        Self {
            version: CHAIN_RECIPE_VERSION,
            ops: stack.applied().iter().map(|op| op.kind.clone()).collect(),
        }
    }

    pub fn to_json_pretty(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(raw: &str) -> anyhow::Result<Self> {
        let recipe: Self = serde_json::from_str(raw)?;
        if recipe.version != CHAIN_RECIPE_VERSION {
            anyhow::bail!("unsupported chain recipe version {}", recipe.version);
        }
        if recipe.ops.is_empty() {
            anyhow::bail!("chain recipe contains no operations");
        }
        Ok(recipe)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crust_core::{analyze_image, roundtrip_jpeg};

    fn dummy_op(label: &str) -> HistoryOp {
        let img = image::RgbImage::from_pixel(16, 16, image::Rgb([120, 80, 40]));
        let frame = roundtrip_jpeg(&img, 75, false).unwrap();
        let report = analyze_image(&frame.bytes, &frame.rgb);
        HistoryOp {
            label: label.to_string(),
            kind: OpKind::Fry {
                level: FryLevel::Classic,
                seed: 1,
            },
            output: CompactFrame::from_encoded(&frame),
            report,
            cumulative_ssim2: None,
        }
    }

    #[test]
    fn undo_redo_and_truncate_on_new_op() {
        let mut stack = OpStack::default();
        assert!(!stack.can_undo() && !stack.can_redo());

        stack.push(dummy_op("fry"));
        stack.push(dummy_op("route"));
        assert_eq!(stack.cursor(), 2);
        assert_eq!(stack.current().unwrap().label, "route");
        assert_eq!(stack.previous().unwrap().label, "fry");

        assert!(stack.undo());
        assert_eq!(stack.cursor(), 1);
        assert_eq!(stack.current().unwrap().label, "fry");
        assert!(stack.previous().is_none());
        assert!(stack.can_redo());

        stack.push(dummy_op("lifecycle"));
        assert_eq!(stack.len(), 2);
        assert_eq!(stack.cursor(), 2);
        assert!(!stack.can_redo());
        assert_eq!(stack.current().unwrap().label, "lifecycle");
    }

    #[test]
    fn avif_chain_undo_redo_decodes_cleanly() {
        let base = image::RgbImage::from_pixel(64, 64, image::Rgb([90, 140, 210]));
        let fry = crust_core::run_fry(&base, FryLevel::Classic, 7).unwrap();
        let avif_route = crust_core::run_route(&fry.frame.rgb, &["avif_cdn"], 7).unwrap();
        let avif_hop = avif_route.final_hop();
        assert_eq!(avif_hop.frame.format, CodecFormat::Avif);

        let mut stack = OpStack::default();
        stack.push(HistoryOp {
            label: "Fry (classic)".into(),
            kind: OpKind::Fry {
                level: FryLevel::Classic,
                seed: 7,
            },
            output: CompactFrame::from_encoded(&fry.frame),
            report: fry.report,
            cumulative_ssim2: None,
        });
        stack.push(HistoryOp {
            label: "Route (avif_cdn)".into(),
            kind: OpKind::Route {
                profiles: vec!["avif_cdn".into()],
                seed: 7,
            },
            output: CompactFrame::from_encoded(&avif_hop.frame),
            report: avif_hop.report.clone(),
            cumulative_ssim2: None,
        });

        assert!(stack.undo());
        assert_eq!(stack.current().unwrap().output.format, CodecFormat::Jpeg);
        assert!(stack.current().unwrap().output.decode_rgb().is_ok());

        assert!(stack.redo());
        let decoded = stack.current().unwrap().output.decode_rgb().unwrap();
        assert_eq!(decoded.dimensions(), avif_hop.frame.rgb.dimensions());
    }

    #[test]
    fn chain_recipe_roundtrip_json() {
        let mut stack = OpStack::default();
        stack.push(dummy_op("Fry (classic)"));
        let img = image::RgbImage::from_pixel(16, 16, image::Rgb([60, 120, 180]));
        let frame = roundtrip_jpeg(&img, 70, false).unwrap();
        let report = analyze_image(&frame.bytes, &frame.rgb);
        stack.push(HistoryOp {
            label: "Route (2 hops)".into(),
            kind: OpKind::Route {
                profiles: vec!["whatsapp_standard".into(), "avif_cdn".into()],
                seed: 42,
            },
            output: CompactFrame::from_encoded(&frame),
            report,
            cumulative_ssim2: None,
        });

        let recipe = ChainRecipe::from_stack(&stack);
        assert_eq!(recipe.version, CHAIN_RECIPE_VERSION);
        assert_eq!(recipe.ops.len(), 2);

        let json = recipe.to_json_pretty().unwrap();
        let parsed = ChainRecipe::from_json(&json).unwrap();
        assert_eq!(parsed.ops.len(), 2);
        assert!(matches!(
            parsed.ops[0],
            OpKind::Fry {
                level: FryLevel::Classic,
                seed: 1
            }
        ));
        assert!(matches!(parsed.ops[1], OpKind::Route { seed: 42, .. }));

        assert!(ChainRecipe::from_json(r#"{"version": 99, "ops": []}"#).is_err());
        assert!(ChainRecipe::from_json(r#"{"version": 1, "ops": []}"#).is_err());
    }
}
