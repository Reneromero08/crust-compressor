use crust_core::{decode_image_bytes, CodecFormat, EncodedFrame, ForensicReport};
pub use crust_core::{ChainOp as OpKind, ChainRecipe};
use image::RgbImage;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareTarget {
    Original,
    Previous,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPreset {
    pub name: String,
    pub ops: Vec<OpKind>,
}

impl SavedPreset {
    pub fn built_in_presets() -> Vec<Self> {
        vec![
            Self {
                name: "2008 Forum Relic".to_string(),
                ops: vec![OpKind::Route {
                    profiles: vec!["mms_carrier".into(), "facebook_legacy".into()],
                    seed: 200801,
                }],
            },
            Self {
                name: "Aunt's Facebook Repost".to_string(),
                ops: vec![
                    OpKind::Route {
                        profiles: vec!["facebook_legacy".into(), "facebook_legacy".into()],
                        seed: 201407,
                    },
                    OpKind::Fry {
                        level: crust_core::FryLevel::Classic,
                        seed: 201407,
                    },
                ],
            },
            Self {
                name: "Android Group Chat".to_string(),
                ops: vec![OpKind::Route {
                    profiles: vec![
                        "mms_carrier".into(),
                        "whatsapp_standard".into(),
                        "mms_carrier".into(),
                    ],
                    seed: 201903,
                }],
            },
            Self {
                name: "2025 Waxy CDN Crust".to_string(),
                ops: vec![OpKind::Route {
                    profiles: vec![
                        "avif_cdn".into(),
                        "discord_proxy".into(),
                        "whatsapp_standard".into(),
                    ],
                    seed: 202501,
                }],
            },
            Self {
                name: "Nuclear Deep-Fry".to_string(),
                ops: vec![
                    #[cfg(feature = "caption")]
                    OpKind::Caption {
                        text: "BOTTOM TEXT".to_string(),
                        style: crust_core::CaptionStyle::ImpactOverlay,
                        font: crust_core::CaptionFont::Impact,
                        size: crust_core::CaptionSize::Large,
                        crop: crust_core::AspectCrop::Original,
                    },
                    OpKind::Fry {
                        level: crust_core::FryLevel::DeepFried,
                        seed: 666420,
                    },
                    OpKind::Fry {
                        level: crust_core::FryLevel::LowRes,
                        seed: 666421,
                    },
                ],
            },
        ]
    }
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

#[derive(Debug, Clone)]
pub struct HistoryOp {
    pub label: String,
    pub kind: OpKind,
    pub enabled: bool,
    pub output: CompactFrame,
    pub report: ForensicReport,
    /// Optional cumulative SSIMULACRA2 against the original base image.
    pub cumulative_ssim2: Option<f64>,
    /// Marginal SSIMULACRA2 delta caused by this step.
    pub delta_ssim2: Option<f64>,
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

    pub fn push(&mut self, mut op: HistoryOp) {
        self.ops.truncate(self.cursor);
        let prev_ssim = self
            .ops
            .last()
            .and_then(|p| p.cumulative_ssim2.or(p.report.ssimulacra2))
            .unwrap_or(100.0);
        let cur_ssim = op.cumulative_ssim2.or(op.report.ssimulacra2);
        if op.delta_ssim2.is_none() {
            op.delta_ssim2 = cur_ssim.map(|c| c - prev_ssim);
        }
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

    /// Toggle bypass on step at 0-based index `idx`.
    pub fn toggle_bypass(&mut self, idx: usize) -> bool {
        if let Some(op) = self.ops.get_mut(idx) {
            op.enabled = !op.enabled;
            true
        } else {
            false
        }
    }

    /// Move step at 0-based index `idx` up one slot.
    pub fn move_up(&mut self, idx: usize) -> bool {
        if idx > 0 && idx < self.ops.len() {
            self.ops.swap(idx - 1, idx);
            if self.cursor == idx + 1 {
                self.cursor = idx;
            } else if self.cursor == idx {
                self.cursor = idx + 1;
            }
            true
        } else {
            false
        }
    }

    /// Move step at 0-based index `idx` down one slot.
    pub fn move_down(&mut self, idx: usize) -> bool {
        if idx + 1 < self.ops.len() {
            self.ops.swap(idx, idx + 1);
            if self.cursor == idx + 1 {
                self.cursor = idx + 2;
            } else if self.cursor == idx + 2 {
                self.cursor = idx + 1;
            }
            true
        } else {
            false
        }
    }

    /// Remove step at 0-based index `idx`.
    pub fn remove(&mut self, idx: usize) -> bool {
        if idx < self.ops.len() {
            self.ops.remove(idx);
            if self.cursor > self.ops.len() {
                self.cursor = self.ops.len();
            } else if self.cursor == idx + 1 {
                self.cursor = idx;
            }
            true
        } else {
            false
        }
    }

    /// Returns `(kind, enabled)` for every step in the chain.
    pub fn chain_specs(&self) -> Vec<(OpKind, bool)> {
        self.ops
            .iter()
            .map(|op| (op.kind.clone(), op.enabled))
            .collect()
    }

    pub fn to_chain_recipe(&self) -> ChainRecipe {
        ChainRecipe::new(
            self.applied()
                .iter()
                .filter(|op| op.enabled)
                .map(|op| op.kind.clone())
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crust_core::{analyze_image, roundtrip_jpeg, FryLevel, CHAIN_RECIPE_VERSION};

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
            enabled: true,
            output: CompactFrame::from_encoded(&frame),
            report,
            cumulative_ssim2: None,
            delta_ssim2: None,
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
    fn daw_chain_bypass_reorder_and_remove() {
        let mut stack = OpStack::default();
        stack.push(dummy_op("step1"));
        stack.push(dummy_op("step2"));
        stack.push(dummy_op("step3"));
        assert_eq!(stack.cursor(), 3);

        assert!(stack.toggle_bypass(1));
        assert!(!stack.all()[1].enabled);
        assert_eq!(stack.to_chain_recipe().ops.len(), 2);

        assert!(stack.move_up(2));
        assert_eq!(stack.all()[1].label, "step3");
        assert_eq!(stack.all()[2].label, "step2");
        assert_eq!(stack.cursor(), 2);

        assert!(stack.move_down(1));
        assert_eq!(stack.all()[2].label, "step3");
        assert_eq!(stack.cursor(), 3);

        assert!(stack.remove(1));
        assert_eq!(stack.len(), 2);
        assert_eq!(stack.all()[0].label, "step1");
        assert_eq!(stack.all()[1].label, "step3");
        assert_eq!(stack.cursor(), 2);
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
            enabled: true,
            output: CompactFrame::from_encoded(&fry.frame),
            report: fry.report,
            cumulative_ssim2: None,
            delta_ssim2: None,
        });
        stack.push(HistoryOp {
            label: "Route (avif_cdn)".into(),
            kind: OpKind::Route {
                profiles: vec!["avif_cdn".into()],
                seed: 7,
            },
            enabled: true,
            output: CompactFrame::from_encoded(&avif_hop.frame),
            report: avif_hop.report.clone(),
            cumulative_ssim2: None,
            delta_ssim2: None,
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
            enabled: true,
            output: CompactFrame::from_encoded(&frame),
            report,
            cumulative_ssim2: None,
            delta_ssim2: None,
        });

        let recipe = stack.to_chain_recipe();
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
