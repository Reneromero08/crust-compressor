use crust_core::{
    export_lifecycle_bundle, export_route_bundle, run_fry, run_lifecycle_with_progress,
    run_route_with_progress, ExportSummary, ForensicReport, FryLevel, FryResult, LifecycleRun,
    RouteRun, Surface,
};
use image::RgbImage;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;

pub enum WorkerRequest {
    RunLifecycle {
        image: RgbImage,
        surface: Surface,
        seed: u64,
    },
    RunRoute {
        image: RgbImage,
        profiles: Vec<String>,
        seed: u64,
    },
    RunFry {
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
        current: usize,
        total: usize,
        label: String,
    },
    Lifecycle(Result<LifecycleRun, String>),
    Route(Result<RouteRun, String>),
    Fry(Result<FryResult, String>),
    Export(Result<ExportSummary, String>),
}

pub struct WorkerHandle {
    pub tx: Sender<WorkerRequest>,
    pub rx: Receiver<WorkerResponse>,
    cancel_flag: Arc<AtomicBool>,
}

impl WorkerHandle {
    pub fn spawn(ctx: egui::Context) -> Self {
        let (req_tx, req_rx) = mpsc::channel::<WorkerRequest>();
        let (res_tx, res_rx) = mpsc::channel::<WorkerResponse>();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel_flag);

        thread::spawn(move || {
            while let Ok(req) = req_rx.recv() {
                let response = match req {
                    WorkerRequest::RunLifecycle {
                        image,
                        surface,
                        seed,
                    } => {
                        let res = run_lifecycle_with_progress(
                            &image,
                            surface,
                            seed,
                            &worker_cancel,
                            |current, total, label| {
                                let _ = res_tx.send(WorkerResponse::Progress {
                                    current,
                                    total,
                                    label: label.to_string(),
                                });
                                ctx.request_repaint();
                            },
                        )
                        .map_err(|e| format!("{:#}", e));
                        WorkerResponse::Lifecycle(res)
                    }
                    WorkerRequest::RunRoute {
                        image,
                        profiles,
                        seed,
                    } => {
                        let res = run_route_with_progress(
                            &image,
                            &profiles,
                            seed,
                            &worker_cancel,
                            |current, total, label| {
                                let _ = res_tx.send(WorkerResponse::Progress {
                                    current,
                                    total,
                                    label: label.to_string(),
                                });
                                ctx.request_repaint();
                            },
                        )
                        .map_err(|e| format!("{:#}", e));
                        WorkerResponse::Route(res)
                    }
                    WorkerRequest::RunFry { image, level, seed } => WorkerResponse::Fry(
                        run_fry(&image, level, seed).map_err(|e| format!("{:#}", e)),
                    ),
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
            cancel_flag,
        }
    }

    pub fn reset_cancel(&self) {
        self.cancel_flag.store(false, Ordering::Relaxed);
    }

    pub fn cancel(&self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
    }
}
