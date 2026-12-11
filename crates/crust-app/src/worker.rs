use crust_core::{
    export_lifecycle_bundle, export_route_bundle, run_fry_with_preview, run_lifecycle_with_preview,
    run_route_with_preview, ExportSummary, ForensicReport, FryLevel, FryResult, LifecycleRun,
    RouteRun, Surface,
};
use image::RgbImage;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone)]
pub struct PreviewFrame {
    pub job_id: u64,
    pub current: usize,
    pub total: usize,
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
}

pub enum WorkerResponse {
    Progress {
        job_id: u64,
        current: usize,
        total: usize,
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
