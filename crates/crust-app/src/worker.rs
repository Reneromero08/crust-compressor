use crate::history::{HistoryOp, OpKind};
use crust_core::{
    analyze_image_with_ref, export_chain_bundle, export_lifecycle_bundle, export_route_bundle,
    recompress_to_target_kb, run_fry_with_preview, run_lifecycle_with_preview,
    run_route_with_preview, ChainStepOutput, EncodedFrame, ExportSummary, ForensicReport, FryLevel,
    FryResult, LifecycleRun, RouteRun, Surface,
};
#[cfg(feature = "caption")]
use crust_core::{
    apply_caption_bake, roundtrip_png, AspectCrop, CaptionFont, CaptionSize, CaptionStyle,
};
use image::RgbImage;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Instant;

#[derive(Clone)]
pub struct PreviewFrame {
    pub job_id: u64,
    pub current: usize,
    pub total: usize,
    pub elapsed_ms: u64,
    pub label: String,
    pub rgb: Arc<RgbImage>,
    pub report: ForensicReport,
}

pub type PreviewSlot = Arc<Mutex<Option<PreviewFrame>>>;

pub fn publish_preview(slot: &PreviewSlot, frame: PreviewFrame) {
    if let Ok(mut guard) = slot.lock() {
        *guard = Some(frame);
    }
}

/// Takes the latest queued preview only if it belongs to `active_job_id`.
/// Stale frames from canceled or older jobs are discarded.
pub fn accept_preview(active_job_id: Option<u64>, slot: &PreviewSlot) -> Option<PreviewFrame> {
    let latest = slot.lock().ok().and_then(|mut guard| guard.take())?;
    if active_job_id == Some(latest.job_id) {
        Some(latest)
    } else {
        None
    }
}

pub struct ChainStepResult {
    pub label: String,
    pub kind: OpKind,
    pub frame: EncodedFrame,
    pub report: ForensicReport,
}

pub enum WorkerRequest {
    RunLifecycle {
        job_id: u64,
        cancel: Arc<AtomicBool>,
        preview_slot: PreviewSlot,
        image: RgbImage,
        surface: Surface,
        seed: u64,
    },
    RunRoute {
        job_id: u64,
        cancel: Arc<AtomicBool>,
        preview_slot: PreviewSlot,
        image: RgbImage,
        profiles: Vec<String>,
        seed: u64,
    },
    RunFry {
        job_id: u64,
        cancel: Arc<AtomicBool>,
        preview_slot: PreviewSlot,
        image: RgbImage,
        level: FryLevel,
        seed: u64,
    },
    #[cfg(feature = "caption")]
    RunCaption {
        job_id: u64,
        image: RgbImage,
        text: String,
        style: CaptionStyle,
        font: CaptionFont,
        size: CaptionSize,
        crop: AspectCrop,
    },
    RunChain {
        job_id: u64,
        cancel: Arc<AtomicBool>,
        preview_slot: PreviewSlot,
        image: RgbImage,
        ops: Vec<OpKind>,
    },
    ExportLifecycleBundle {
        out_dir: PathBuf,
        source_report: ForensicReport,
        run: LifecycleRun,
    },
    ExportRouteBundle {
        out_dir: PathBuf,
        source_report: ForensicReport,
        run: RouteRun,
    },
    ExportChainBundle {
        out_dir: PathBuf,
        source_report: ForensicReport,
        ops: Vec<HistoryOp>,
    },
}

pub enum WorkerResponse {
    Progress {
        job_id: u64,
        current: usize,
        total: usize,
        elapsed_ms: u64,
        label: String,
    },
    Lifecycle {
        job_id: u64,
        result: Result<LifecycleRun, String>,
    },
    Route {
        job_id: u64,
        result: Result<RouteRun, String>,
    },
    Fry {
        job_id: u64,
        result: Result<FryResult, String>,
    },
    #[cfg(feature = "caption")]
    Caption {
        job_id: u64,
        result: Result<ChainStepResult, String>,
    },
    Chain {
        job_id: u64,
        result: Result<Vec<ChainStepResult>, String>,
    },
    Export(Result<ExportSummary, String>),
}

pub struct WorkerHandle {
    pub tx: Sender<WorkerRequest>,
    pub rx: Receiver<WorkerResponse>,
}

impl WorkerHandle {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<WorkerRequest>();
        let (res_tx, res_rx) = mpsc::channel::<WorkerResponse>();

        thread::spawn(move || {
            while let Ok(req) = req_rx.recv() {
                let started = Instant::now();
                let response = match req {
                    WorkerRequest::RunLifecycle {
                        job_id,
                        cancel,
                        preview_slot,
                        image,
                        surface,
                        seed,
                    } => {
                        let res = run_lifecycle_with_preview(
                            &image,
                            surface,
                            seed,
                            &cancel,
                            |current, total, label| {
                                let _ = res_tx.send(WorkerResponse::Progress {
                                    job_id,
                                    current,
                                    total,
                                    elapsed_ms: started.elapsed().as_millis() as u64,
                                    label: label.to_string(),
                                });
                                ctx.request_repaint();
                            },
                            |current, total, stage| {
                                publish_preview(
                                    &preview_slot,
                                    PreviewFrame {
                                        job_id,
                                        current,
                                        total,
                                        elapsed_ms: started.elapsed().as_millis() as u64,
                                        label: format!("{} ({})", stage.platform, stage.date),
                                        rgb: Arc::new(stage.frame.rgb.clone()),
                                        report: stage.report.clone(),
                                    },
                                );
                                ctx.request_repaint();
                            },
                        )
                        .map_err(|e| format!("{:#}", e));
                        WorkerResponse::Lifecycle {
                            job_id,
                            result: res,
                        }
                    }
                    WorkerRequest::RunRoute {
                        job_id,
                        cancel,
                        preview_slot,
                        image,
                        profiles,
                        seed,
                    } => {
                        let res = run_route_with_preview(
                            &image,
                            &profiles,
                            seed,
                            &cancel,
                            |current, total, label| {
                                let _ = res_tx.send(WorkerResponse::Progress {
                                    job_id,
                                    current,
                                    total,
                                    elapsed_ms: started.elapsed().as_millis() as u64,
                                    label: label.to_string(),
                                });
                                ctx.request_repaint();
                            },
                            |current, total, hop| {
                                publish_preview(
                                    &preview_slot,
                                    PreviewFrame {
                                        job_id,
                                        current,
                                        total,
                                        elapsed_ms: started.elapsed().as_millis() as u64,
                                        label: hop.label.clone(),
                                        rgb: Arc::new(hop.frame.rgb.clone()),
                                        report: hop.report.clone(),
                                    },
                                );
                                ctx.request_repaint();
                            },
                        )
                        .map_err(|e| format!("{:#}", e));
                        WorkerResponse::Route {
                            job_id,
                            result: res,
                        }
                    }
                    WorkerRequest::RunFry {
                        job_id,
                        cancel,
                        preview_slot,
                        image,
                        level,
                        seed,
                    } => {
                        let res = run_fry_with_preview(
                            &image,
                            level,
                            seed,
                            &cancel,
                            |current, total, label| {
                                let _ = res_tx.send(WorkerResponse::Progress {
                                    job_id,
                                    current,
                                    total,
                                    elapsed_ms: started.elapsed().as_millis() as u64,
                                    label: label.to_string(),
                                });
                                ctx.request_repaint();
                            },
                            |current, total, pass| {
                                publish_preview(
                                    &preview_slot,
                                    PreviewFrame {
                                        job_id,
                                        current,
                                        total,
                                        elapsed_ms: started.elapsed().as_millis() as u64,
                                        label: pass.label.clone(),
                                        rgb: Arc::new(pass.frame.rgb.clone()),
                                        report: pass.report.clone(),
                                    },
                                );
                                ctx.request_repaint();
                            },
                        )
                        .map_err(|e| format!("{:#}", e));
                        WorkerResponse::Fry {
                            job_id,
                            result: res,
                        }
                    }
                    #[cfg(feature = "caption")]
                    WorkerRequest::RunCaption {
                        job_id,
                        image,
                        text,
                        style,
                        font,
                        size,
                        crop,
                    } => {
                        let res = (|| -> anyhow::Result<ChainStepResult> {
                            let baked = apply_caption_bake(&image, &text, style, font, size, crop);
                            let frame = roundtrip_png(&baked)?;
                            let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, &image);
                            let kind = OpKind::Caption {
                                text,
                                style,
                                font,
                                size,
                                crop,
                            };
                            Ok(ChainStepResult {
                                label: kind.display_label(),
                                kind,
                                frame,
                                report,
                            })
                        })()
                        .map_err(|e| format!("{:#}", e));
                        WorkerResponse::Caption {
                            job_id,
                            result: res,
                        }
                    }
                    WorkerRequest::RunChain {
                        job_id,
                        cancel,
                        preview_slot,
                        image,
                        ops,
                    } => {
                        let res = run_chain_ops(
                            &image,
                            &ops,
                            job_id,
                            started,
                            &cancel,
                            &preview_slot,
                            &res_tx,
                            &ctx,
                        );
                        WorkerResponse::Chain {
                            job_id,
                            result: res,
                        }
                    }
                    WorkerRequest::ExportLifecycleBundle {
                        out_dir,
                        source_report,
                        run,
                    } => WorkerResponse::Export(
                        export_lifecycle_bundle(&out_dir, &source_report, &run)
                            .map_err(|e| format!("{:#}", e)),
                    ),
                    WorkerRequest::ExportRouteBundle {
                        out_dir,
                        source_report,
                        run,
                    } => WorkerResponse::Export(
                        export_route_bundle(&out_dir, &source_report, &run)
                            .map_err(|e| format!("{:#}", e)),
                    ),
                    WorkerRequest::ExportChainBundle {
                        out_dir,
                        source_report,
                        ops,
                    } => {
                        let res = (|| -> anyhow::Result<ExportSummary> {
                            let mut steps = Vec::with_capacity(ops.len());
                            for op in ops {
                                let rgb = op.output.decode_rgb()?;
                                steps.push(ChainStepOutput {
                                    label: op.label,
                                    op: op.kind,
                                    frame: EncodedFrame {
                                        bytes: op.output.bytes,
                                        rgb,
                                        format: op.output.format,
                                        quality: op.output.quality,
                                        progressive: op.output.progressive,
                                    },
                                    report: op.report,
                                    cumulative_ssim2: op.cumulative_ssim2,
                                });
                            }
                            export_chain_bundle(&out_dir, &source_report, &steps)
                        })();
                        WorkerResponse::Export(res.map_err(|e| format!("{:#}", e)))
                    }
                };

                if res_tx.send(response).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });

        Self {
            tx: req_tx,
            rx: res_rx,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_chain_ops(
    initial: &RgbImage,
    ops: &[OpKind],
    job_id: u64,
    started: Instant,
    cancel: &Arc<AtomicBool>,
    preview_slot: &PreviewSlot,
    res_tx: &Sender<WorkerResponse>,
    ctx: &egui::Context,
) -> Result<Vec<ChainStepResult>, String> {
    let mut current = initial.clone();
    let mut out = Vec::with_capacity(ops.len());
    let total_ops = ops.len();

    for (idx, op) in ops.iter().enumerate() {
        let step_num = idx + 1;
        match op {
            OpKind::Lifecycle { surface, seed } => {
                let run = run_lifecycle_with_preview(
                    &current,
                    *surface,
                    *seed,
                    cancel,
                    |cur, tot, label| {
                        let _ = res_tx.send(WorkerResponse::Progress {
                            job_id,
                            current: cur,
                            total: tot,
                            elapsed_ms: started.elapsed().as_millis() as u64,
                            label: format!("Step {step_num}/{total_ops} · {label}"),
                        });
                        ctx.request_repaint();
                    },
                    |cur, tot, stage| {
                        publish_preview(
                            preview_slot,
                            PreviewFrame {
                                job_id,
                                current: cur,
                                total: tot,
                                elapsed_ms: started.elapsed().as_millis() as u64,
                                label: format!(
                                    "Step {step_num}/{total_ops} · {} ({})",
                                    stage.platform, stage.date
                                ),
                                rgb: Arc::new(stage.frame.rgb.clone()),
                                report: stage.report.clone(),
                            },
                        );
                        ctx.request_repaint();
                    },
                )
                .map_err(|e| format!("{:#}", e))?;
                let fin = run.final_stage();
                current = fin.frame.rgb.clone();
                out.push(ChainStepResult {
                    label: op.display_label(),
                    kind: op.clone(),
                    frame: fin.frame.clone(),
                    report: fin.report.clone(),
                });
            }
            OpKind::Route { profiles, seed } => {
                let run = run_route_with_preview(
                    &current,
                    profiles,
                    *seed,
                    cancel,
                    |cur, tot, label| {
                        let _ = res_tx.send(WorkerResponse::Progress {
                            job_id,
                            current: cur,
                            total: tot,
                            elapsed_ms: started.elapsed().as_millis() as u64,
                            label: format!("Step {step_num}/{total_ops} · {label}"),
                        });
                        ctx.request_repaint();
                    },
                    |cur, tot, hop| {
                        publish_preview(
                            preview_slot,
                            PreviewFrame {
                                job_id,
                                current: cur,
                                total: tot,
                                elapsed_ms: started.elapsed().as_millis() as u64,
                                label: format!("Step {step_num}/{total_ops} · {}", hop.label),
                                rgb: Arc::new(hop.frame.rgb.clone()),
                                report: hop.report.clone(),
                            },
                        );
                        ctx.request_repaint();
                    },
                )
                .map_err(|e| format!("{:#}", e))?;
                let fin = run.final_hop();
                current = fin.frame.rgb.clone();
                out.push(ChainStepResult {
                    label: op.display_label(),
                    kind: op.clone(),
                    frame: fin.frame.clone(),
                    report: fin.report.clone(),
                });
            }
            OpKind::Fry { level, seed } => {
                let res = run_fry_with_preview(
                    &current,
                    *level,
                    *seed,
                    cancel,
                    |cur, tot, label| {
                        let _ = res_tx.send(WorkerResponse::Progress {
                            job_id,
                            current: cur,
                            total: tot,
                            elapsed_ms: started.elapsed().as_millis() as u64,
                            label: format!("Step {step_num}/{total_ops} · {label}"),
                        });
                        ctx.request_repaint();
                    },
                    |cur, tot, pass| {
                        publish_preview(
                            preview_slot,
                            PreviewFrame {
                                job_id,
                                current: cur,
                                total: tot,
                                elapsed_ms: started.elapsed().as_millis() as u64,
                                label: format!("Step {step_num}/{total_ops} · {}", pass.label),
                                rgb: Arc::new(pass.frame.rgb.clone()),
                                report: pass.report.clone(),
                            },
                        );
                        ctx.request_repaint();
                    },
                )
                .map_err(|e| format!("{:#}", e))?;
                current = res.frame.rgb.clone();
                out.push(ChainStepResult {
                    label: op.display_label(),
                    kind: op.clone(),
                    frame: res.frame,
                    report: res.report,
                });
            }
            #[cfg(feature = "caption")]
            OpKind::Caption {
                text,
                style,
                font,
                size,
                crop,
            } => {
                let baked = apply_caption_bake(&current, text, *style, *font, *size, *crop);
                let frame = roundtrip_png(&baked).map_err(|e| format!("{:#}", e))?;
                let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, &current);
                publish_preview(
                    preview_slot,
                    PreviewFrame {
                        job_id,
                        current: step_num,
                        total: total_ops,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        label: format!("Step {step_num}/{total_ops} · {}", op.display_label()),
                        rgb: Arc::new(frame.rgb.clone()),
                        report: report.clone(),
                    },
                );
                ctx.request_repaint();
                current = frame.rgb.clone();
                out.push(ChainStepResult {
                    label: op.display_label(),
                    kind: op.clone(),
                    frame,
                    report,
                });
            }
            OpKind::TargetKb {
                target_kb,
                progressive,
            } => {
                let frame = recompress_to_target_kb(&current, *target_kb, *progressive)
                    .map_err(|e| format!("{:#}", e))?;
                let report = analyze_image_with_ref(&frame.bytes, &frame.rgb, &current);
                publish_preview(
                    preview_slot,
                    PreviewFrame {
                        job_id,
                        current: step_num,
                        total: total_ops,
                        elapsed_ms: started.elapsed().as_millis() as u64,
                        label: format!("Step {step_num}/{total_ops} · {}", op.display_label()),
                        rgb: Arc::new(frame.rgb.clone()),
                        report: report.clone(),
                    },
                );
                ctx.request_repaint();
                current = frame.rgb.clone();
                out.push(ChainStepResult {
                    label: op.display_label(),
                    kind: op.clone(),
                    frame,
                    report,
                });
            }
        }
    }

    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crust_core::{analyze_image, roundtrip_jpeg};

    fn real_preview(job_id: u64, idx: usize, total: usize) -> PreviewFrame {
        let img = RgbImage::from_pixel(16, 16, image::Rgb([(idx % 255) as u8, 80, 160]));
        let enc = roundtrip_jpeg(&img, 75, false).expect("jpeg roundtrip");
        let report = analyze_image(&enc.bytes, &enc.rgb);
        PreviewFrame {
            job_id,
            current: idx,
            total,
            elapsed_ms: (idx as u64) * 12,
            label: format!("step {idx}/{total}"),
            rgb: Arc::new(enc.rgb),
            report,
        }
    }

    #[test]
    fn rapid_previews_coalesce_to_latest_single_frame() {
        let slot: PreviewSlot = Arc::new(Mutex::new(None));
        for i in 1..=50 {
            publish_preview(&slot, real_preview(1, i, 50));
        }

        let accepted = accept_preview(Some(1), &slot).expect("latest preview");
        assert_eq!(accepted.current, 50);
        assert_eq!(accepted.label, "step 50/50");
        assert!(accepted.report.file_bytes > 0);
        assert!(accept_preview(Some(1), &slot).is_none());
    }

    #[test]
    fn canceled_job_previews_are_rejected_by_accept_preview() {
        let slot: PreviewSlot = Arc::new(Mutex::new(None));
        publish_preview(&slot, real_preview(1, 1, 4));
        publish_preview(&slot, real_preview(1, 2, 4));

        assert!(accept_preview(None, &slot).is_none());

        publish_preview(&slot, real_preview(1, 3, 4));
        assert!(accept_preview(Some(2), &slot).is_none());
    }
}
