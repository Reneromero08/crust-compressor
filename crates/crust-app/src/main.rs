#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas;
mod history;
mod panels;
mod theme;
mod worker;

use canvas::{CanvasState, InspectMode};
use crust_core::{
    analyze_image, composite_rgba_pixel, compute_amplified_diff, compute_ela, compute_ssimulacra2,
    decode_image_bytes, roundtrip_png, EncodedFrame, ForensicReport, FryLevel, LifecycleRun,
    RoutePreset, RouteRun, Surface,
};
use eframe::egui;
use history::{ChainRecipe, CompactFrame, CompareTarget, HistoryOp, OpKind, OpStack};
use image::RgbImage;
use panels::{draw_left_sidebar, draw_right_telemetry, AppMode, SidebarAction, SidebarParams};
use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use theme::{
    BG_PANEL, DANGER, FS, HEADER_H, INSPECTOR_BREAKPOINT, INSPECTOR_W, LINE, RAIL_W,
    RAIL_W_COMPACT, STATUS_H, TEXT, TEXT_DIM, TOP_BAR_COMPACT_BREAKPOINT, TOP_BAR_H,
};
use worker::{accept_preview, PreviewSlot, WorkerHandle, WorkerRequest, WorkerResponse};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopAction {
    None,
    Open,
    Paste,
    Undo,
    Redo,
    Copy,
    SaveFinal,
    ExportBundle,
    ExportChainBundle,
    ExportDiffPng,
    ExportElaPng,
    ToggleInspector,
    ResetView,
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewAction {
    None,
    ToggleSplit,
    ComparePrevious,
    CompareOriginal,
    TogglePeep,
    ToggleGrid,
    ToggleDiff,
    ToggleEla,
    ResetZoom,
}

fn short_status(message: &str) -> String {
    const MAX: usize = 80;
    let flat = message.replace(['\n', '\r'], " ");
    if flat.chars().count() <= MAX {
        flat
    } else {
        let mut short: String = flat.chars().take(MAX - 3).collect();
        short.push_str("...");
        short
    }
}

fn rgb_to_texture(
    ctx: &egui::Context,
    name: &str,
    img: &RgbImage,
    nearest: bool,
) -> egui::TextureHandle {
    let size = [img.width() as usize, img.height() as usize];
    let color_image = egui::ColorImage::from_rgb(size, img.as_raw());
    let options = if nearest {
        egui::TextureOptions::NEAREST
    } else {
        egui::TextureOptions::LINEAR
    };
    ctx.load_texture(name, color_image, options)
}

/// Generate a crisp 64x64 RGBA window icon with an 8x8 DCT grid and warm amber "C" emblem.
fn build_app_icon() -> egui::IconData {
    let size = 64u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];

    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            let on_border = x < 3 || x >= size - 3 || y < 3 || y >= size - 3;
            let on_grid = x % 8 == 0 || y % 8 == 0;

            // Blocky "C" shape in 8x8 macroblock coordinates
            let bx = x / 8;
            let by = y / 8;
            let in_c = matches!(
                (bx, by),
                (2, 1)
                    | (3, 1)
                    | (4, 1)
                    | (5, 1)
                    | (1, 2)
                    | (1, 3)
                    | (1, 4)
                    | (1, 5)
                    | (2, 6)
                    | (3, 6)
                    | (4, 6)
                    | (5, 6)
            );

            let (r, g, b) = if on_border {
                (235, 155, 45)
            } else if in_c {
                if on_grid {
                    (205, 125, 30)
                } else {
                    (250, 185, 75)
                }
            } else if on_grid {
                (38, 42, 52)
            } else {
                (20, 22, 28)
            };

            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = 255;
        }
    }

    egui::IconData {
        rgba,
        width: size,
        height: size,
    }
}

struct CrustApp {
    worker: WorkerHandle,
    mode: AppMode,
    surface: Surface,
    seed: u64,
    route_hops: Vec<String>,
    selected_profile_idx: usize,
    fry_level: FryLevel,

    original_img: Option<RgbImage>,
    original_report: Option<ForensicReport>,
    original_tex: Option<egui::TextureHandle>,

    history: OpStack,
    compare_target: CompareTarget,
    compare_rgb: Option<RgbImage>,
    compare_tex: Option<egui::TextureHandle>,
    compare_report: Option<ForensicReport>,
    inspect_tex: Option<egui::TextureHandle>,
    last_compare_target: CompareTarget,
    next_job_id: u64,
    active_job_id: Option<u64>,
    active_cancel: Option<Arc<AtomicBool>>,
    active_preview: Option<PreviewSlot>,
    pending_seed: u64,

    lifecycle_run: Option<LifecycleRun>,
    scrub_stage: usize,

    route_run: Option<RouteRun>,
    route_scrub_hop: usize,

    current_frame: Option<EncodedFrame>,
    current_report: Option<ForensicReport>,
    processed_tex: Option<egui::TextureHandle>,

    canvas: CanvasState,
    confirm_clear: bool,
    last_pixel_peep: bool,
    show_inspector: bool,
    last_screen_width: f32,
    ui_screenshot_path: Option<PathBuf>,
    ui_screenshot_requested: bool,
    ui_screenshot_after_run: bool,
    ui_exit_after_screenshot: bool,
    ui_demo: Option<AppMode>,
    ui_demo_started: bool,
    ui_frames: u32,
    ui_ready_frames: u32,
    busy: bool,
    progress: Option<(usize, usize, String)>,
    status_message: String,
}

impl CrustApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::apply(&cc.egui_ctx);
        let worker = WorkerHandle::spawn(cc.egui_ctx.clone());
        let mut app = Self {
            worker,
            mode: AppMode::Lifecycle,
            surface: Surface::Natural,
            seed: 7,
            route_hops: vec![
                "whatsapp_standard".to_string(),
                "facebook_legacy".to_string(),
                "phone_screenshot".to_string(),
            ],
            selected_profile_idx: 0,
            fry_level: FryLevel::Classic,
            original_img: None,
            original_report: None,
            original_tex: None,
            history: OpStack::default(),
            compare_target: CompareTarget::Previous,
            compare_rgb: None,
            compare_tex: None,
            compare_report: None,
            inspect_tex: None,
            last_compare_target: CompareTarget::Previous,
            next_job_id: 1,
            active_job_id: None,
            active_cancel: None,
            active_preview: None,
            pending_seed: 7,
            lifecycle_run: None,
            scrub_stage: 0,
            route_run: None,
            route_scrub_hop: 0,
            current_frame: None,
            current_report: None,
            processed_tex: None,
            canvas: CanvasState::default(),
            confirm_clear: false,
            last_pixel_peep: false,
            show_inspector: true,
            last_screen_width: 0.0,
            ui_screenshot_path: std::env::var_os("CRUST_UI_SCREENSHOT").map(PathBuf::from),
            ui_screenshot_requested: false,
            ui_screenshot_after_run: std::env::var_os("CRUST_UI_SCREENSHOT_AFTER_RUN").is_some(),
            ui_exit_after_screenshot: std::env::var_os("CRUST_UI_EXIT_AFTER_SCREENSHOT").is_some(),
            ui_demo: std::env::var("CRUST_UI_DEMO")
                .ok()
                .map(|value| match value.as_str() {
                    "lifecycle" => AppMode::Lifecycle,
                    "route" => AppMode::CustomRoute,
                    _ => AppMode::DeepFry,
                }),
            ui_demo_started: false,
            ui_frames: 0,
            ui_ready_frames: 0,
            busy: false,
            progress: None,
            status_message: "Ready".to_string(),
        };
        if env_flag("CRUST_UI_PIXEL_PEEP").unwrap_or(false) {
            app.canvas.pixel_peep = true;
            app.last_pixel_peep = true;
        }
        if let Some(path) = std::env::var_os("CRUST_UI_IMAGE").map(PathBuf::from) {
            app.load_image_from_path(&cc.egui_ctx, path);
        }
        if let Ok(seed) = std::env::var("CRUST_UI_SEED") {
            if let Ok(seed) = seed.parse::<u64>() {
                app.seed = seed;
                app.pending_seed = seed;
            }
        }
        if let Ok(surface) = std::env::var("CRUST_UI_SURFACE") {
            app.surface = match surface.as_str() {
                "medium" => Surface::Medium,
                _ => Surface::Natural,
            };
        }
        if let Ok(level) = std::env::var("CRUST_UI_FRY_LEVEL") {
            app.fry_level = match level.as_str() {
                "deepfried" | "deep" => FryLevel::DeepFried,
                "lowres" | "low" => FryLevel::LowRes,
                _ => FryLevel::Classic,
            };
        }
        if let Ok(route) = std::env::var("CRUST_UI_ROUTE") {
            let known: Vec<String> = crust_core::all_profiles()
                .iter()
                .map(|profile| profile.id.clone())
                .collect();
            let hops: Vec<String> = route
                .split(',')
                .map(str::trim)
                .filter(|id| known.iter().any(|known| known == id))
                .map(str::to_string)
                .collect();
            if !hops.is_empty() {
                app.route_hops = hops;
            }
        }
        if let Ok(zoom) = std::env::var("CRUST_UI_ZOOM") {
            if let Ok(zoom) = zoom.parse::<f32>() {
                app.canvas.zoom = zoom.clamp(0.15, 16.0);
            }
        }
        if let Some(split) = env_flag("CRUST_UI_SPLIT") {
            app.canvas.split_compare = split;
        }
        if let Some(grid) = env_flag("CRUST_UI_GRID") {
            app.canvas.show_dct_grid = grid;
        }
        if let Ok(compare) = std::env::var("CRUST_UI_COMPARE") {
            app.compare_target = match compare.as_str() {
                "original" => CompareTarget::Original,
                _ => CompareTarget::Previous,
            };
            app.last_compare_target = app.compare_target;
        }
        if let Ok(inspect) = std::env::var("CRUST_UI_INSPECT") {
            app.canvas.inspect_mode = match inspect.as_str() {
                "diff" => InspectMode::Diff,
                "ela" => InspectMode::Ela,
                _ => InspectMode::Normal,
            };
        }
        app
    }

    fn active_input_rgb(&self) -> Option<RgbImage> {
        if let Some(op) = self.history.current() {
            op.output.decode_rgb().ok()
        } else {
            self.original_img.clone()
        }
    }

    fn begin_job(&mut self) -> (u64, Arc<AtomicBool>, PreviewSlot) {
        let job_id = self.next_job_id;
        self.next_job_id += 1;
        self.pending_seed = self.seed;
        // While a job is live-previewing, its input is the current stack top.
        // Freeze that as the Previous baseline now, because the new op is not
        // pushed onto the history until the terminal response.
        if matches!(self.compare_target, CompareTarget::Previous)
            && self.history.current().is_some()
        {
            self.compare_tex = self
                .processed_tex
                .clone()
                .or_else(|| self.original_tex.clone());
            self.compare_report = self
                .current_report
                .clone()
                .or_else(|| self.original_report.clone());
        }
        let cancel = Arc::new(AtomicBool::new(false));
        let preview_slot: PreviewSlot = Arc::new(Mutex::new(None));
        self.active_job_id = Some(job_id);
        self.active_cancel = Some(Arc::clone(&cancel));
        self.active_preview = Some(Arc::clone(&preview_slot));
        self.busy = true;
        (job_id, cancel, preview_slot)
    }

    fn cancel_active_job(&mut self, ctx: &egui::Context) {
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.active_cancel = None;
        self.active_job_id = None;
        self.active_preview = None;
        self.busy = false;
        self.progress = None;
        self.status_message = "Cancelled — reverted to previous step".to_string();
        self.sync_view_to_cursor(ctx);
    }

    fn sync_view_to_cursor(&mut self, ctx: &egui::Context) {
        if let Some(op) = self.history.current() {
            match op.output.decode_rgb() {
                Ok(rgb) => {
                    self.current_frame = Some(EncodedFrame {
                        rgb: rgb.clone(),
                        bytes: op.output.bytes.clone(),
                        format: op.output.format,
                        quality: op.output.quality,
                        progressive: op.output.progressive,
                    });
                    self.current_report = Some(op.report.clone());
                    self.processed_tex = Some(rgb_to_texture(
                        ctx,
                        "processed",
                        &rgb,
                        self.canvas.pixel_peep,
                    ));
                }
                Err(e) => {
                    self.current_frame = None;
                    self.processed_tex = None;
                    self.status_message = format!("History decode failed: {e}");
                }
            }
        } else {
            self.current_frame = None;
            self.current_report = self.original_report.clone();
            self.processed_tex = None;
        }

        let use_previous = matches!(self.compare_target, CompareTarget::Previous)
            && self.history.previous().is_some();
        if use_previous {
            if let Some(prev) = self.history.previous() {
                match prev.output.decode_rgb() {
                    Ok(rgb) => {
                        self.compare_tex =
                            Some(rgb_to_texture(ctx, "compare", &rgb, self.canvas.pixel_peep));
                        self.compare_rgb = Some(rgb);
                        self.compare_report = Some(prev.report.clone());
                        self.rebuild_inspect_texture(ctx);
                        return;
                    }
                    Err(e) => {
                        self.status_message = format!("Compare decode failed: {e}");
                    }
                }
            }
        }
        self.compare_rgb = self.original_img.clone();
        self.compare_tex = self.original_tex.clone();
        self.compare_report = self.original_report.clone();
        self.rebuild_inspect_texture(ctx);
    }

    fn rebuild_inspect_texture(&mut self, ctx: &egui::Context) {
        const DIFF_GAIN: f32 = 8.0;
        const ELA_QUALITY: u8 = 90;
        const ELA_GAIN: f32 = 15.0;
        match self.canvas.inspect_mode {
            InspectMode::Normal => {
                self.inspect_tex = None;
            }
            InspectMode::Diff => {
                let base = self.compare_rgb.as_ref().or(self.original_img.as_ref());
                let cur = self.current_frame.as_ref().map(|f| &f.rgb);
                self.inspect_tex = match (base, cur) {
                    (Some(b), Some(c)) => {
                        let diff = compute_amplified_diff(b, c, DIFF_GAIN);
                        Some(rgb_to_texture(
                            ctx,
                            "inspect",
                            &diff,
                            self.canvas.pixel_peep,
                        ))
                    }
                    _ => None,
                };
            }
            InspectMode::Ela => {
                let target = self
                    .current_frame
                    .as_ref()
                    .map(|f| &f.rgb)
                    .or(self.original_img.as_ref());
                self.inspect_tex = target.and_then(|img| {
                    compute_ela(img, ELA_QUALITY, ELA_GAIN)
                        .ok()
                        .map(|ela| rgb_to_texture(ctx, "inspect", &ela, self.canvas.pixel_peep))
                });
            }
        }
    }

    fn undo_history(&mut self, ctx: &egui::Context) {
        if self.busy || !self.history.undo() {
            return;
        }
        self.lifecycle_run = None;
        self.route_run = None;
        self.scrub_stage = 0;
        self.route_scrub_hop = 0;
        self.sync_view_to_cursor(ctx);
        self.status_message = "Undo".to_string();
    }

    fn redo_history(&mut self, ctx: &egui::Context) {
        if self.busy || !self.history.redo() {
            return;
        }
        self.lifecycle_run = None;
        self.route_run = None;
        self.scrub_stage = 0;
        self.route_scrub_hop = 0;
        self.sync_view_to_cursor(ctx);
        self.status_message = "Redo".to_string();
    }

    fn save_final(&mut self) {
        let Some(frame) = &self.current_frame else {
            return;
        };
        let ext = frame.format.extension();
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("crust_output.{}", ext))
            .save_file()
        {
            match fs::write(&path, &frame.bytes) {
                Ok(_) => {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
                    self.status_message = format!("Saved {}", name);
                }
                Err(e) => self.status_message = format!("Save failed: {}", e),
            }
        }
    }

    fn export_chain_bundle(&mut self) {
        if self.busy || self.history.cursor() == 0 {
            return;
        }
        let Some(src_report) = self.original_report.clone() else {
            return;
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        let ops = self.history.applied().to_vec();
        self.busy = true;
        self.progress = None;
        self.status_message = "Exporting chain bundle…".to_string();
        let _ = self.worker.tx.send(WorkerRequest::ExportChainBundle {
            out_dir: dir,
            source_report: src_report,
            ops,
        });
    }

    fn export_diff_png(&mut self) {
        const DIFF_GAIN: f32 = 8.0;
        let Some(current) = self.current_frame.as_ref().map(|f| &f.rgb) else {
            return;
        };
        let baseline = self
            .compare_rgb
            .as_ref()
            .or(self.original_img.as_ref())
            .unwrap_or(current);
        let diff = compute_amplified_diff(baseline, current, DIFF_GAIN);
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("crust_diff_8x.png")
            .add_filter("PNG image", &["png"])
            .save_file()
        {
            match diff.save(&path) {
                Ok(()) => {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
                    self.status_message = format!("Saved Diff PNG {}", name);
                }
                Err(e) => {
                    self.status_message = format!("Failed to save Diff PNG: {}", e);
                }
            }
        }
    }

    fn export_ela_png(&mut self) {
        const ELA_QUALITY: u8 = 90;
        const ELA_GAIN: f32 = 15.0;
        let Some(current) = self
            .current_frame
            .as_ref()
            .map(|f| &f.rgb)
            .or(self.original_img.as_ref())
        else {
            return;
        };
        let ela = match compute_ela(current, ELA_QUALITY, ELA_GAIN) {
            Ok(img) => img,
            Err(e) => {
                self.status_message = format!("Failed to compute ELA: {}", e);
                return;
            }
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("crust_ela_q90.png")
            .add_filter("PNG image", &["png"])
            .save_file()
        {
            match ela.save(&path) {
                Ok(()) => {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
                    self.status_message = format!("Saved ELA PNG {}", name);
                }
                Err(e) => {
                    self.status_message = format!("Failed to save ELA PNG: {}", e);
                }
            }
        }
    }

    fn export_bundle(&mut self) {
        let top_kind = self.history.current().map(|op| &op.kind);
        let can_lifecycle = matches!(top_kind, Some(OpKind::Lifecycle { .. }))
            && self.lifecycle_run.is_some()
            && !self.busy;
        let can_route = matches!(top_kind, Some(OpKind::Route { .. }))
            && self.route_run.is_some()
            && !self.busy;
        if !can_lifecycle && !can_route {
            return;
        }
        let source_report = self
            .history
            .previous()
            .map(|op| op.report.clone())
            .or_else(|| self.original_report.clone());
        let Some(src_report) = source_report else {
            return;
        };
        let Some(dir) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        self.busy = true;
        self.progress = None;
        self.status_message = "Exporting bundle…".to_string();
        if can_lifecycle {
            if let Some(run) = self.lifecycle_run.clone() {
                let _ = self.worker.tx.send(WorkerRequest::ExportLifecycleBundle {
                    out_dir: dir,
                    source_report: src_report,
                    run,
                });
            }
        } else if let Some(run) = self.route_run.clone() {
            let _ = self.worker.tx.send(WorkerRequest::ExportRouteBundle {
                out_dir: dir,
                source_report: src_report,
                run,
            });
        }
    }

    fn jump_to_cursor(&mut self, target: usize, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let target = target.min(self.history.len());
        while self.history.cursor() > target {
            self.history.undo();
        }
        while self.history.cursor() < target {
            self.history.redo();
        }
        self.lifecycle_run = None;
        self.route_run = None;
        self.scrub_stage = 0;
        self.route_scrub_hop = 0;
        self.sync_view_to_cursor(ctx);
        self.status_message = format!("Step {}/{}", self.history.cursor(), self.history.len());
    }

    fn set_loaded_image(
        &mut self,
        ctx: &egui::Context,
        img: RgbImage,
        bytes: Vec<u8>,
        label: String,
    ) {
        let report = analyze_image(&bytes, &img);
        let tex = rgb_to_texture(ctx, "original", &img, self.canvas.pixel_peep);
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.original_img = Some(img);
        self.original_report = Some(report);
        self.original_tex = Some(tex);
        self.history.clear();
        self.compare_rgb = None;
        self.compare_tex = None;
        self.compare_report = None;
        self.inspect_tex = None;
        self.active_job_id = None;
        self.active_cancel = None;
        self.active_preview = None;
        self.busy = false;
        self.progress = None;
        self.lifecycle_run = None;
        self.scrub_stage = 0;
        self.route_run = None;
        self.route_scrub_hop = 0;
        self.current_frame = None;
        self.current_report = None;
        self.processed_tex = None;
        self.canvas.reset_view();
        self.confirm_clear = false;
        self.status_message = label;
    }

    fn clear_image(&mut self, ctx: &egui::Context) {
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.original_img = None;
        self.original_report = None;
        self.original_tex = None;
        self.history.clear();
        self.compare_rgb = None;
        self.compare_tex = None;
        self.compare_report = None;
        self.inspect_tex = None;
        self.active_job_id = None;
        self.active_cancel = None;
        self.active_preview = None;
        self.lifecycle_run = None;
        self.scrub_stage = 0;
        self.route_run = None;
        self.route_scrub_hop = 0;
        self.current_frame = None;
        self.current_report = None;
        self.processed_tex = None;
        self.canvas.reset_view();
        self.busy = false;
        self.progress = None;
        self.status_message = "Image cleared".to_string();
        ctx.request_repaint();
    }

    fn load_image_from_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let res = fs::read(&path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| {
                let img = decode_image_bytes(&bytes).map_err(|e| format!("{:#}", e))?;
                Ok((img, bytes))
            });

        match res {
            Ok((img, bytes)) => {
                let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("image");
                self.set_loaded_image(ctx, img, bytes, format!("Loaded {}", name));
            }
            Err(err) => {
                self.status_message = format!("Failed to load image: {}", err);
            }
        }
    }

    fn load_image_from_clipboard(&mut self, ctx: &egui::Context) {
        let res: Result<(RgbImage, Vec<u8>), String> = arboard::Clipboard::new()
            .map_err(|e| e.to_string())
            .and_then(|mut cb| cb.get_image().map_err(|e| e.to_string()))
            .and_then(|img_data| {
                let w = img_data.width as u32;
                let h = img_data.height as u32;
                let mut rgb = RgbImage::new(w, h);
                for (i, chunk) in img_data.bytes.as_chunks::<4>().0.iter().enumerate() {
                    let x = (i as u32) % w;
                    let y = (i as u32) / w;
                    if y < h {
                        rgb.put_pixel(
                            x,
                            y,
                            composite_rgba_pixel(
                                chunk[0],
                                chunk[1],
                                chunk[2],
                                chunk[3],
                                [255, 255, 255],
                            ),
                        );
                    }
                }
                let frame = roundtrip_png(&rgb).map_err(|e| format!("{:#}", e))?;
                Ok((frame.rgb, frame.bytes))
            });

        match res {
            Ok((img, bytes)) => {
                let label = format!(
                    "Pasted {}×{} image from clipboard",
                    img.width(),
                    img.height()
                );
                self.set_loaded_image(ctx, img, bytes, label);
            }
            Err(err) => {
                self.status_message = format!("Clipboard paste failed: {}", err);
            }
        }
    }

    fn copy_final_to_clipboard(&mut self) {
        let Some(frame) = &self.current_frame else {
            return;
        };
        let (w, h) = frame.rgb.dimensions();
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for px in frame.rgb.pixels() {
            rgba.extend_from_slice(&[px[0], px[1], px[2], 255]);
        }
        let img_data = arboard::ImageData {
            width: w as usize,
            height: h as usize,
            bytes: Cow::Owned(rgba),
        };
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_image(img_data)) {
            Ok(_) => {
                self.status_message = format!("Copied {}×{} image to clipboard", w, h);
            }
            Err(err) => {
                self.status_message = format!("Clipboard copy failed: {}", err);
            }
        }
    }

    fn refresh_textures(&mut self, ctx: &egui::Context) {
        if let Some(orig) = &self.original_img {
            self.original_tex = Some(rgb_to_texture(
                ctx,
                "original",
                orig,
                self.canvas.pixel_peep,
            ));
        }
        self.sync_view_to_cursor(ctx);
    }

    fn apply_lifecycle_scrub(&mut self, ctx: &egui::Context) {
        if self.scrub_stage == 0 {
            self.current_frame = None;
            self.current_report = None;
            self.processed_tex = None;
            return;
        }
        if let Some(run) = &self.lifecycle_run {
            if let Some(stage) = run.stages.get(self.scrub_stage - 1) {
                self.current_frame = Some(stage.frame.clone());
                self.current_report = Some(stage.report.clone());
                self.processed_tex = Some(rgb_to_texture(
                    ctx,
                    "processed",
                    &stage.frame.rgb,
                    self.canvas.pixel_peep,
                ));
                self.rebuild_inspect_texture(ctx);
            }
        }
    }

    fn apply_route_scrub(&mut self, ctx: &egui::Context) {
        if self.route_scrub_hop == 0 {
            self.current_frame = None;
            self.current_report = None;
            self.processed_tex = None;
            return;
        }
        if let Some(run) = &self.route_run {
            if let Some(hop) = run.hops.get(self.route_scrub_hop - 1) {
                self.current_frame = Some(hop.frame.clone());
                self.current_report = Some(hop.report.clone());
                self.processed_tex = Some(rgb_to_texture(
                    ctx,
                    "processed",
                    &hop.frame.rgb,
                    self.canvas.pixel_peep,
                ));
                self.rebuild_inspect_texture(ctx);
            }
        }
    }

    fn auto_inspector(&mut self, ctx: &egui::Context) {
        let width = ctx.screen_rect().width();
        if width < INSPECTOR_BREAKPOINT {
            if self.last_screen_width == 0.0 || self.last_screen_width >= INSPECTOR_BREAKPOINT {
                self.show_inspector = false;
            }
        } else if self.last_screen_width > 0.0 && self.last_screen_width < INSPECTOR_BREAKPOINT {
            self.show_inspector = true;
        }
        self.last_screen_width = width;
    }

    fn start_ui_demo(&mut self) {
        if self.ui_demo_started {
            return;
        }
        let Some(demo_mode) = self.ui_demo else {
            return;
        };
        if self.original_img.is_none() {
            return;
        }
        self.ui_demo_started = true;
        self.mode = demo_mode;
        if let Some(split) = env_flag("CRUST_UI_SPLIT") {
            self.canvas.split_compare = split;
        }
        let Some(img) = self.active_input_rgb() else {
            return;
        };
        let (job_id, cancel, preview_slot) = self.begin_job();
        match demo_mode {
            AppMode::Lifecycle => {
                self.progress = Some((0, self.surface.stage_count(), "Starting…".to_string()));
                self.status_message = "Running 2006–2024 lifecycle…".to_string();
                let _ = self.worker.tx.send(WorkerRequest::RunLifecycle {
                    job_id,
                    cancel,
                    preview_slot,
                    image: img,
                    surface: self.surface,
                    seed: self.seed,
                });
            }
            AppMode::CustomRoute => {
                let total = self.route_hops.len();
                self.progress = Some((0, total, "Starting…".to_string()));
                self.status_message = "Running custom platform route…".to_string();
                let _ = self.worker.tx.send(WorkerRequest::RunRoute {
                    job_id,
                    cancel,
                    preview_slot,
                    image: img,
                    profiles: self.route_hops.clone(),
                    seed: self.seed,
                });
            }
            AppMode::DeepFry => {
                let total = self.fry_level.pass_count();
                self.progress = Some((0, total, "Starting…".to_string()));
                self.status_message = "Deep-frying image…".to_string();
                let _ = self.worker.tx.send(WorkerRequest::RunFry {
                    job_id,
                    cancel,
                    preview_slot,
                    image: img,
                    level: self.fry_level,
                    seed: self.seed,
                });
            }
        }
    }

    fn open_image_dialog(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["jpg", "jpeg", "png", "webp", "avif", "gif"])
            .pick_file()
        {
            self.load_image_from_path(ctx, path);
        }
    }

    fn handle_keyboard_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }

        let (
            paste_pressed,
            copy_pressed,
            undo_pressed,
            redo_pressed,
            inspector_pressed,
            left_pressed,
            right_pressed,
        ) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(egui::Key::V),
                i.modifiers.command && i.key_pressed(egui::Key::C),
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                i.modifiers.command
                    && ((i.modifiers.shift && i.key_pressed(egui::Key::Z))
                        || i.key_pressed(egui::Key::Y)),
                !i.modifiers.command && i.key_pressed(egui::Key::I),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
            )
        });

        if paste_pressed {
            self.load_image_from_clipboard(ctx);
        }
        if copy_pressed && self.current_frame.is_some() && !self.busy {
            self.copy_final_to_clipboard();
        }
        if undo_pressed && !self.busy {
            self.undo_history(ctx);
        }
        if redo_pressed && !self.busy {
            self.redo_history(ctx);
        }
        if inspector_pressed {
            self.show_inspector = !self.show_inspector;
        }

        match self.mode {
            AppMode::Lifecycle => {
                if let Some(run) = &self.lifecycle_run {
                    let max_stage = run.stages.len();
                    if left_pressed && self.scrub_stage > 0 {
                        self.scrub_stage -= 1;
                        self.apply_lifecycle_scrub(ctx);
                    } else if right_pressed && self.scrub_stage < max_stage {
                        self.scrub_stage += 1;
                        self.apply_lifecycle_scrub(ctx);
                    }
                }
            }
            AppMode::CustomRoute => {
                if let Some(run) = &self.route_run {
                    let max_hop = run.hops.len();
                    if left_pressed && self.route_scrub_hop > 0 {
                        self.route_scrub_hop -= 1;
                        self.apply_route_scrub(ctx);
                    } else if right_pressed && self.route_scrub_hop < max_hop {
                        self.route_scrub_hop += 1;
                        self.apply_route_scrub(ctx);
                    }
                }
            }
            AppMode::DeepFry => {}
        }
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.worker.rx.try_recv() {
            match msg {
                WorkerResponse::Progress {
                    job_id,
                    current,
                    total,
                    label,
                } => {
                    if self.active_job_id == Some(job_id) {
                        self.progress = Some((current, total, label));
                    }
                }
                WorkerResponse::Lifecycle { job_id, result } => {
                    if self.active_job_id != Some(job_id) {
                        continue;
                    }
                    self.busy = false;
                    self.progress = None;
                    self.active_job_id = None;
                    self.active_cancel = None;
                    self.active_preview = None;
                    match result {
                        Ok(run) => {
                            let final_stage = run.final_stage();
                            let cumulative = if self.history.cursor() >= 1 {
                                self.original_img.as_ref().and_then(|orig| {
                                    compute_ssimulacra2(orig, &final_stage.frame.rgb)
                                })
                            } else {
                                None
                            };
                            self.history.push(HistoryOp {
                                label: format!("Lifecycle ({})", run.surface.as_str()),
                                kind: OpKind::Lifecycle {
                                    surface: run.surface,
                                    seed: run.seed,
                                },
                                output: CompactFrame::from_encoded(&final_stage.frame),
                                report: final_stage.report.clone(),
                                cumulative_ssim2: cumulative,
                            });
                            self.scrub_stage = run.stages.len();
                            self.lifecycle_run = Some(run);
                            self.route_run = None;
                            self.status_message =
                                format!("Lifecycle complete ({} stages)", self.scrub_stage);
                            self.sync_view_to_cursor(ctx);
                        }
                        Err(e) => {
                            self.status_message = if e.contains("cancelled") {
                                "Lifecycle cancelled — reverted to previous step".to_string()
                            } else {
                                format!("Lifecycle error: {}", e)
                            };
                            self.sync_view_to_cursor(ctx);
                        }
                    }
                }
                WorkerResponse::Route { job_id, result } => {
                    if self.active_job_id != Some(job_id) {
                        continue;
                    }
                    self.busy = false;
                    self.progress = None;
                    self.active_job_id = None;
                    self.active_cancel = None;
                    self.active_preview = None;
                    match result {
                        Ok(run) => {
                            let final_hop = run.final_hop();
                            let cumulative = if self.history.cursor() >= 1 {
                                self.original_img.as_ref().and_then(|orig| {
                                    compute_ssimulacra2(orig, &final_hop.frame.rgb)
                                })
                            } else {
                                None
                            };
                            self.history.push(HistoryOp {
                                label: format!("Route ({} hops)", run.hops.len()),
                                kind: OpKind::Route {
                                    profiles: run
                                        .hops
                                        .iter()
                                        .map(|hop| hop.profile_id.clone())
                                        .collect(),
                                    seed: run.seed,
                                },
                                output: CompactFrame::from_encoded(&final_hop.frame),
                                report: final_hop.report.clone(),
                                cumulative_ssim2: cumulative,
                            });
                            self.route_scrub_hop = run.hops.len();
                            self.route_run = Some(run);
                            self.lifecycle_run = None;
                            self.status_message =
                                format!("Route complete ({} hops)", self.route_scrub_hop);
                            self.sync_view_to_cursor(ctx);
                        }
                        Err(e) => {
                            self.status_message = if e.contains("cancelled") {
                                "Route cancelled — reverted to previous step".to_string()
                            } else {
                                format!("Route error: {}", e)
                            };
                            self.sync_view_to_cursor(ctx);
                        }
                    }
                }
                WorkerResponse::Fry { job_id, result } => {
                    if self.active_job_id != Some(job_id) {
                        continue;
                    }
                    self.busy = false;
                    self.progress = None;
                    self.active_job_id = None;
                    self.active_cancel = None;
                    self.active_preview = None;
                    match result {
                        Ok(res) => {
                            let cumulative = if self.history.cursor() >= 1 {
                                self.original_img
                                    .as_ref()
                                    .and_then(|orig| compute_ssimulacra2(orig, &res.frame.rgb))
                            } else {
                                None
                            };
                            self.history.push(HistoryOp {
                                label: format!("Fry ({})", res.level.as_str()),
                                kind: OpKind::Fry {
                                    level: res.level,
                                    seed: self.pending_seed,
                                },
                                output: CompactFrame::from_encoded(&res.frame),
                                report: res.report.clone(),
                                cumulative_ssim2: cumulative,
                            });
                            self.lifecycle_run = None;
                            self.route_run = None;
                            self.scrub_stage = 0;
                            self.route_scrub_hop = 0;
                            self.status_message =
                                format!("Deep-fry ({}) complete", res.level.as_str());
                            self.sync_view_to_cursor(ctx);
                        }
                        Err(e) => {
                            self.status_message = if e.contains("cancelled") {
                                "Deep-fry cancelled — reverted to previous step".to_string()
                            } else {
                                format!("Deep-fry error: {}", e)
                            };
                            self.sync_view_to_cursor(ctx);
                        }
                    }
                }
                WorkerResponse::Chain { job_id, result } => {
                    if self.active_job_id != Some(job_id) {
                        continue;
                    }
                    self.busy = false;
                    self.progress = None;
                    self.active_job_id = None;
                    self.active_cancel = None;
                    self.active_preview = None;
                    match result {
                        Ok(steps) => {
                            let count = steps.len();
                            for step in steps {
                                let cumulative = if self.history.cursor() >= 1 {
                                    self.original_img
                                        .as_ref()
                                        .and_then(|orig| compute_ssimulacra2(orig, &step.frame.rgb))
                                } else {
                                    None
                                };
                                self.history.push(HistoryOp {
                                    label: step.label,
                                    kind: step.kind,
                                    output: CompactFrame::from_encoded(&step.frame),
                                    report: step.report,
                                    cumulative_ssim2: cumulative,
                                });
                            }
                            self.lifecycle_run = None;
                            self.route_run = None;
                            self.scrub_stage = 0;
                            self.route_scrub_hop = 0;
                            self.status_message = format!("Chain recipe complete ({count} steps)");
                            self.sync_view_to_cursor(ctx);
                        }
                        Err(e) => {
                            self.status_message = if e.contains("cancelled") {
                                "Chain recipe cancelled — reverted to previous step".to_string()
                            } else {
                                format!("Chain recipe error: {}", e)
                            };
                            self.sync_view_to_cursor(ctx);
                        }
                    }
                }
                WorkerResponse::Export(Ok(summary)) => {
                    self.busy = false;
                    self.progress = None;
                    let name = summary
                        .out_dir
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("folder");
                    self.status_message = format!("Exported bundle to {}", name);
                }
                WorkerResponse::Export(Err(e)) => {
                    self.busy = false;
                    self.progress = None;
                    self.status_message = format!("Export error: {}", e);
                }
            }
        }

        if let Some(slot) = self.active_preview.clone() {
            if let Some(preview) = accept_preview(self.active_job_id, &slot) {
                self.progress = Some((preview.current, preview.total, preview.label));
                self.processed_tex = Some(rgb_to_texture(
                    ctx,
                    "processed",
                    preview.rgb.as_ref(),
                    self.canvas.pixel_peep,
                ));
                self.current_report = Some(preview.report);
            }
        }
    }
}

impl eframe::App for CrustApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker(ctx);
        self.auto_inspector(ctx);
        self.start_ui_demo();
        self.handle_keyboard_shortcuts(ctx);

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if let Some(first_path) = dropped.into_iter().next() {
            self.load_image_from_path(ctx, first_path);
        }

        let screen_width = ctx.screen_rect().width();
        let compact_top = screen_width < TOP_BAR_COMPACT_BREAKPOINT;
        let rail_width = if screen_width < 1050.0 {
            RAIL_W_COMPACT
        } else {
            RAIL_W
        };

        let top_lifecycle = matches!(
            self.history.current().map(|op| &op.kind),
            Some(OpKind::Lifecycle { .. })
        );
        let top_route = matches!(
            self.history.current().map(|op| &op.kind),
            Some(OpKind::Route { .. })
        );
        let can_copy = !self.busy && self.current_frame.is_some();
        let can_export_lifecycle = top_lifecycle && self.lifecycle_run.is_some() && !self.busy;
        let can_export_route = top_route && self.route_run.is_some() && !self.busy;
        let can_export = can_export_lifecycle || can_export_route;
        let export_tip = if can_export {
            "Export all stages/hops and manifest.json"
        } else if matches!(
            self.history.current().map(|op| &op.kind),
            Some(OpKind::Fry { .. })
        ) {
            "Bundle export is for Lifecycle/Route runs (use Save Final for Deep-Fry)"
        } else {
            "Run a Lifecycle or Route to export a bundle (cleared after Undo/Redo)"
        };
        let can_undo = !self.busy && self.history.can_undo();
        let can_redo = !self.busy && self.history.can_redo();
        let inspector_open = self.show_inspector;

        let top_action = egui::TopBottomPanel::top("top_bar")
            .exact_height(TOP_BAR_H)
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                let inner = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        let (left_action, right_action) =
                            egui::Sides::new().height(TOP_BAR_H).show(
                                ui,
                                |ui| {
                                    let mut action = TopAction::None;
                                    ui.label(
                                        egui::RichText::new("crust")
                                            .size(theme::WORDMARK_FS)
                                            .family(theme::bold_family())
                                            .color(TEXT),
                                    );
                                    if compact_top {
                                        ui.menu_button("File", |ui| {
                                            if ui.button("Open").clicked() {
                                                ui.close_menu();
                                                action = TopAction::Open;
                                            }
                                            if ui.button("Paste").clicked() {
                                                ui.close_menu();
                                                action = TopAction::Paste;
                                            }
                                        });
                                    } else {
                                        if ui.button("Open").clicked() {
                                            action = TopAction::Open;
                                        }
                                        if ui
                                            .button("Paste")
                                            .on_hover_text(
                                                "Paste image from clipboard (Ctrl/Cmd+V)",
                                            )
                                            .clicked()
                                        {
                                            action = TopAction::Paste;
                                        }
                                    }
                                    if ui
                                        .add_enabled(can_undo, egui::Button::new("Undo"))
                                        .on_hover_text("Undo (Ctrl/Cmd+Z)")
                                        .clicked()
                                    {
                                        action = TopAction::Undo;
                                    }
                                    if ui
                                        .add_enabled(can_redo, egui::Button::new("Redo"))
                                        .on_hover_text("Redo (Ctrl/Cmd+Shift+Z)")
                                        .clicked()
                                    {
                                        action = TopAction::Redo;
                                    }
                                    action
                                },
                                |ui| {
                                    let mut action = TopAction::None;
                                    ui.menu_button("More", |ui| {
                                        if ui.button("Reset View").clicked() {
                                            ui.close_menu();
                                            action = TopAction::ResetView;
                                        }
                                        ui.separator();
                                        if ui
                                            .add_enabled(
                                                self.original_img.is_some(),
                                                egui::Button::new(
                                                    egui::RichText::new("Clear Image")
                                                        .color(DANGER),
                                                ),
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::Clear;
                                        }
                                    });
                                    if theme::tab_toggle(ui, inspector_open, "Inspector")
                                        .on_hover_text("Toggle inspector (I)")
                                        .clicked()
                                    {
                                        action = TopAction::ToggleInspector;
                                    }
                                    ui.menu_button("Export", |ui| {
                                        if ui
                                            .add_enabled(can_copy, egui::Button::new("Save Final"))
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::SaveFinal;
                                        }
                                        if ui
                                            .add_enabled(
                                                can_export,
                                                egui::Button::new("Export Bundle"),
                                            )
                                            .on_hover_text(export_tip)
                                            .on_disabled_hover_text(export_tip)
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportBundle;
                                        }
                                        let can_chain_bundle =
                                            !self.busy && self.history.cursor() > 0;
                                        if ui
                                            .add_enabled(
                                                can_chain_bundle,
                                                egui::Button::new("Export Chain Bundle"),
                                            )
                                            .on_hover_text(
                                                "Export full chain timeline, recipe.json, manifest, contact sheet, and GIF",
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportChainBundle;
                                        }
                                        ui.separator();
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Export Diff PNG"),
                                            )
                                            .on_hover_text("Save 8× amplified pixel difference PNG")
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportDiffPng;
                                        }
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Export ELA PNG"),
                                            )
                                            .on_hover_text("Save Q90 Error Level Analysis PNG")
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportElaPng;
                                        }
                                    });
                                    if ui
                                        .add_enabled(can_copy, egui::Button::new("Copy"))
                                        .on_hover_text("Copy current output (Ctrl/Cmd+C)")
                                        .clicked()
                                    {
                                        action = TopAction::Copy;
                                    }
                                    action
                                },
                            );
                        match left_action {
                            TopAction::None => right_action,
                            other => other,
                        }
                    });
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    inner.response.rect.bottom() - 0.5,
                    egui::Stroke::new(1.0_f32, LINE),
                );
                inner.inner
            })
            .inner;

        match top_action {
            TopAction::None => {}
            TopAction::Open => self.open_image_dialog(ctx),
            TopAction::Paste => self.load_image_from_clipboard(ctx),
            TopAction::Undo => self.undo_history(ctx),
            TopAction::Redo => self.redo_history(ctx),
            TopAction::Copy => self.copy_final_to_clipboard(),
            TopAction::SaveFinal => self.save_final(),
            TopAction::ExportBundle => self.export_bundle(),
            TopAction::ExportChainBundle => self.export_chain_bundle(),
            TopAction::ExportDiffPng => self.export_diff_png(),
            TopAction::ExportElaPng => self.export_ela_png(),
            TopAction::ToggleInspector => self.show_inspector = !self.show_inspector,
            TopAction::ResetView => self.canvas.reset_view(),
            TopAction::Clear => self.confirm_clear = true,
        }

        let dims = self
            .current_report
            .as_ref()
            .or(self.original_report.as_ref())
            .map(|r| format!("{}×{}", r.width, r.height))
            .unwrap_or_else(|| "—".to_string());
        let step_text = format!(
            "Step {}/{} · {}",
            self.history.cursor(),
            self.history.len(),
            dims
        );
        let status_text = short_status(&self.status_message);

        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(STATUS_H)
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                let inner = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        egui::Sides::new().height(STATUS_H).show(
                            ui,
                            |ui| {
                                ui.label(egui::RichText::new(status_text).size(FS).color(TEXT_DIM));
                            },
                            |ui| {
                                ui.label(egui::RichText::new(step_text).size(FS).color(TEXT_DIM));
                            },
                        );
                    });
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    inner.response.rect.top() + 0.5,
                    egui::Stroke::new(1.0_f32, LINE),
                );
            });

        let mut sidebar_action = SidebarAction::None;
        egui::SidePanel::left("left_rail")
            .exact_width(rail_width)
            .resizable(false)
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                theme::panel_header(ui, "Operation");
                sidebar_action = draw_left_sidebar(
                    ui,
                    SidebarParams {
                        mode: &mut self.mode,
                        surface: &mut self.surface,
                        seed: &mut self.seed,
                        route_hops: &mut self.route_hops,
                        selected_profile_idx: &mut self.selected_profile_idx,
                        fry_level: &mut self.fry_level,
                        lifecycle_run: self.lifecycle_run.as_ref(),
                        scrub_stage: &mut self.scrub_stage,
                        route_run: self.route_run.as_ref(),
                        route_scrub_hop: &mut self.route_scrub_hop,
                        has_image: self.original_img.is_some(),
                        busy: self.busy,
                        progress: self.progress.as_ref(),
                        history: &self.history,
                    },
                );
                let rect = ui.max_rect();
                ui.painter().vline(
                    rect.right() - 0.5,
                    rect.y_range(),
                    egui::Stroke::new(1.0_f32, LINE),
                );
            });

        match sidebar_action {
            SidebarAction::RunLifecycle => {
                if let Some(img) = self.active_input_rgb() {
                    let (job_id, cancel, preview_slot) = self.begin_job();
                    self.progress = Some((0, self.surface.stage_count(), "Starting…".to_string()));
                    self.status_message = "Running 2006–2024 lifecycle…".to_string();
                    let _ = self.worker.tx.send(WorkerRequest::RunLifecycle {
                        job_id,
                        cancel,
                        preview_slot,
                        image: img,
                        surface: self.surface,
                        seed: self.seed,
                    });
                }
            }
            SidebarAction::RunRoute => {
                if let Some(img) = self.active_input_rgb() {
                    let (job_id, cancel, preview_slot) = self.begin_job();
                    let total = self.route_hops.len();
                    self.progress = Some((0, total, "Starting…".to_string()));
                    self.status_message = "Running custom platform route…".to_string();
                    let _ = self.worker.tx.send(WorkerRequest::RunRoute {
                        job_id,
                        cancel,
                        preview_slot,
                        image: img,
                        profiles: self.route_hops.clone(),
                        seed: self.seed,
                    });
                }
            }
            SidebarAction::RunFry => {
                if let Some(img) = self.active_input_rgb() {
                    let (job_id, cancel, preview_slot) = self.begin_job();
                    let total = self.fry_level.pass_count();
                    self.progress = Some((0, total, "Starting…".to_string()));
                    self.status_message = "Deep-frying image…".to_string();
                    let _ = self.worker.tx.send(WorkerRequest::RunFry {
                        job_id,
                        cancel,
                        preview_slot,
                        image: img,
                        level: self.fry_level,
                        seed: self.seed,
                    });
                }
            }
            SidebarAction::Cancel => {
                self.cancel_active_job(ctx);
            }
            SidebarAction::LifecycleScrubChanged => {
                self.apply_lifecycle_scrub(ctx);
            }
            SidebarAction::RouteScrubChanged => {
                self.apply_route_scrub(ctx);
            }
            SidebarAction::SaveRoutePreset => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON Preset", &["json"])
                    .set_file_name("custom_route.json")
                    .save_file()
                {
                    let preset = RoutePreset {
                        name: path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("custom_route")
                            .to_string(),
                        hops: self.route_hops.clone(),
                    };
                    match serde_json::to_string_pretty(&preset)
                        .map_err(|e| e.to_string())
                        .and_then(|json| fs::write(&path, json).map_err(|e| e.to_string()))
                    {
                        Ok(_) => {
                            let name = path
                                .file_name()
                                .and_then(|s| s.to_str())
                                .unwrap_or("preset.json");
                            self.status_message = format!("Saved route preset {}", name)
                        }
                        Err(e) => self.status_message = format!("Preset save failed: {}", e),
                    }
                }
            }
            SidebarAction::LoadRoutePreset => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON Preset", &["json"])
                    .pick_file()
                {
                    match fs::read_to_string(&path)
                        .map_err(|e| e.to_string())
                        .and_then(|raw| {
                            serde_json::from_str::<RoutePreset>(&raw).map_err(|e| e.to_string())
                        }) {
                        Ok(preset) => {
                            self.route_hops = preset.hops;
                            self.route_run = None;
                            self.route_scrub_hop = 0;
                            self.status_message = format!("Loaded preset '{}'", preset.name);
                        }
                        Err(e) => self.status_message = format!("Preset load failed: {}", e),
                    }
                }
            }
            SidebarAction::SaveChainRecipe => {
                if self.history.cursor() > 0 {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Chain Recipe JSON", &["json"])
                        .set_file_name("crust_chain_recipe.json")
                        .save_file()
                    {
                        let recipe = self.history.to_chain_recipe();
                        match recipe
                            .to_json_pretty()
                            .map_err(|e| e.to_string())
                            .and_then(|json| fs::write(&path, json).map_err(|e| e.to_string()))
                        {
                            Ok(_) => {
                                self.status_message =
                                    format!("Saved chain recipe ({} steps)", recipe.ops.len());
                            }
                            Err(e) => {
                                self.status_message = format!("Chain save failed: {}", e);
                            }
                        }
                    }
                }
            }
            SidebarAction::LoadChainRecipe => {
                if let Some(img) = self.active_input_rgb() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Chain Recipe JSON", &["json"])
                        .pick_file()
                    {
                        match fs::read_to_string(&path)
                            .map_err(|e| e.to_string())
                            .and_then(|raw| ChainRecipe::from_json(&raw).map_err(|e| e.to_string()))
                        {
                            Ok(recipe) => {
                                let (job_id, cancel, preview_slot) = self.begin_job();
                                let count = recipe.ops.len();
                                self.progress =
                                    Some((0, count, "Running chain recipe…".to_string()));
                                self.status_message =
                                    format!("Running chain recipe ({count} steps)…");
                                let _ = self.worker.tx.send(WorkerRequest::RunChain {
                                    job_id,
                                    cancel,
                                    preview_slot,
                                    image: img,
                                    ops: recipe.ops,
                                });
                            }
                            Err(e) => {
                                self.status_message = format!("Chain load failed: {}", e);
                            }
                        }
                    }
                }
            }
            SidebarAction::JumpTo(target) => {
                self.jump_to_cursor(target, ctx);
            }
            SidebarAction::None => {}
        }

        let has_prev_baseline = if self.busy {
            self.history.current().is_some()
        } else {
            self.history.previous().is_some()
        };
        let using_previous =
            matches!(self.compare_target, CompareTarget::Previous) && has_prev_baseline;
        let baseline_label = if using_previous {
            "Previous"
        } else {
            "Original"
        };
        let baseline_report = if using_previous {
            self.compare_report
                .as_ref()
                .or(self.original_report.as_ref())
        } else {
            self.original_report.as_ref()
        };
        let cumulative_ssim2 = if self.busy || self.history.cursor() <= 1 {
            None
        } else {
            self.history.current().and_then(|op| op.cumulative_ssim2)
        };
        let left_tag = if using_previous {
            "PREVIOUS"
        } else {
            "ORIGINAL"
        };
        let right_tag = if self.busy { "PREVIEW" } else { "PROCESSED" };

        if self.show_inspector {
            egui::SidePanel::right("inspector")
                .exact_width(INSPECTOR_W)
                .resizable(false)
                .frame(egui::Frame::new().fill(BG_PANEL))
                .show(ctx, |ui| {
                    theme::panel_header(ui, "Inspector");
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(16))
                        .show(ui, |ui| {
                            draw_right_telemetry(
                                ui,
                                baseline_report,
                                baseline_label,
                                self.current_report.as_ref(),
                                cumulative_ssim2,
                                self.history.cursor() == 0,
                            );
                        });
                    let rect = ui.max_rect();
                    ui.painter().vline(
                        rect.left() + 0.5,
                        rect.y_range(),
                        egui::Stroke::new(1.0_f32, LINE),
                    );
                });
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                let bar = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 0))
                    .show(ui, |ui| {
                        egui::Sides::new().height(HEADER_H).show(
                            ui,
                            |ui| {
                                let mut action = ViewAction::None;
                                if theme::toggle(ui, self.canvas.split_compare, "Split").clicked() {
                                    action = ViewAction::ToggleSplit;
                                }
                                if self.canvas.split_compare && !self.history.is_empty() {
                                    if theme::toggle(
                                        ui,
                                        matches!(self.compare_target, CompareTarget::Previous),
                                        "Previous",
                                    )
                                    .clicked()
                                    {
                                        action = ViewAction::ComparePrevious;
                                    }
                                    if theme::toggle(
                                        ui,
                                        matches!(self.compare_target, CompareTarget::Original),
                                        "Original",
                                    )
                                    .clicked()
                                    {
                                        action = ViewAction::CompareOriginal;
                                    }
                                }
                                if theme::toggle(ui, self.canvas.pixel_peep, "Peep").clicked() {
                                    action = ViewAction::TogglePeep;
                                }
                                if theme::toggle(ui, self.canvas.show_dct_grid, "Grid").clicked() {
                                    action = ViewAction::ToggleGrid;
                                }
                                if theme::toggle(
                                    ui,
                                    self.canvas.inspect_mode == InspectMode::Diff,
                                    "Diff",
                                )
                                .on_hover_text("8× amplified difference vs comparison baseline")
                                .clicked()
                                {
                                    action = ViewAction::ToggleDiff;
                                }
                                if theme::toggle(
                                    ui,
                                    self.canvas.inspect_mode == InspectMode::Ela,
                                    "ELA",
                                )
                                .on_hover_text(
                                    "Error Level Analysis (re-encoded at JPEG q90, 15× gain)",
                                )
                                .clicked()
                                {
                                    action = ViewAction::ToggleEla;
                                }
                                action
                            },
                            |ui| {
                                if ui
                                    .button(format!("{:.0}%", self.canvas.zoom * 100.0))
                                    .on_hover_text("Reset zoom")
                                    .clicked()
                                {
                                    ViewAction::ResetZoom
                                } else {
                                    ViewAction::None
                                }
                            },
                        )
                    });
                let (left_action, right_action) = bar.inner;
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    bar.response.rect.bottom() - 0.5,
                    egui::Stroke::new(1.0_f32, LINE),
                );

                match left_action {
                    ViewAction::ToggleSplit => {
                        self.canvas.split_compare = !self.canvas.split_compare;
                    }
                    ViewAction::ComparePrevious => {
                        self.compare_target = CompareTarget::Previous;
                    }
                    ViewAction::CompareOriginal => {
                        self.compare_target = CompareTarget::Original;
                    }
                    ViewAction::TogglePeep => {
                        self.canvas.pixel_peep = !self.canvas.pixel_peep;
                    }
                    ViewAction::ToggleGrid => {
                        self.canvas.show_dct_grid = !self.canvas.show_dct_grid;
                    }
                    ViewAction::ToggleDiff => {
                        self.canvas.inspect_mode = if self.canvas.inspect_mode == InspectMode::Diff
                        {
                            InspectMode::Normal
                        } else {
                            InspectMode::Diff
                        };
                        self.rebuild_inspect_texture(ctx);
                    }
                    ViewAction::ToggleEla => {
                        self.canvas.inspect_mode = if self.canvas.inspect_mode == InspectMode::Ela {
                            InspectMode::Normal
                        } else {
                            InspectMode::Ela
                        };
                        self.rebuild_inspect_texture(ctx);
                    }
                    _ => {}
                }
                if matches!(right_action, ViewAction::ResetZoom) {
                    self.canvas.reset_view();
                }

                if self.compare_target != self.last_compare_target {
                    self.last_compare_target = self.compare_target;
                    self.sync_view_to_cursor(ctx);
                }

                let active_right_tex = match self.canvas.inspect_mode {
                    InspectMode::Normal => self.processed_tex.as_ref(),
                    InspectMode::Diff | InspectMode::Ela => {
                        self.inspect_tex.as_ref().or(self.processed_tex.as_ref())
                    }
                };
                let effective_right_tag = if self.busy {
                    right_tag
                } else {
                    match self.canvas.inspect_mode {
                        InspectMode::Normal => right_tag,
                        InspectMode::Diff => "DIFF 8×",
                        InspectMode::Ela => "ELA Q90",
                    }
                };
                self.canvas.draw(
                    ui,
                    self.compare_tex.as_ref().or(self.original_tex.as_ref()),
                    active_right_tex,
                    left_tag,
                    effective_right_tag,
                );
            });

        if self.canvas.pixel_peep != self.last_pixel_peep {
            self.last_pixel_peep = self.canvas.pixel_peep;
            self.refresh_textures(ctx);
        }

        if self.confirm_clear {
            let modal = egui::Modal::new(egui::Id::new("clear_image_modal")).show(ctx, |ui| {
                ui.set_min_width(320.0);
                ui.label(
                    egui::RichText::new("Clear image?")
                        .size(FS)
                        .family(theme::medium_family())
                        .color(TEXT),
                );
                ui.add_space(6.0);
                ui.label(theme::dim(
                    "This discards the loaded image and every generated stage.",
                ));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.button("Cancel").clicked() {
                        self.confirm_clear = false;
                    }
                    if ui
                        .add(egui::Button::new(
                            egui::RichText::new("Clear image").color(DANGER),
                        ))
                        .clicked()
                    {
                        self.clear_image(ctx);
                        self.confirm_clear = false;
                    }
                });
            });
            if modal.should_close() {
                self.confirm_clear = false;
            }
        }

        self.ui_frames = self.ui_frames.saturating_add(1);
        if let Some(path) = self.ui_screenshot_path.clone() {
            let ready = if self.ui_screenshot_after_run {
                if !self.busy && !self.history.is_empty() {
                    self.ui_ready_frames = self.ui_ready_frames.saturating_add(1);
                    if self.ui_ready_frames < 4 {
                        ctx.request_repaint();
                        false
                    } else {
                        true
                    }
                } else {
                    self.ui_ready_frames = 0;
                    false
                }
            } else {
                self.ui_frames >= 3
            };
            if !self.ui_screenshot_requested && ready {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.ui_screenshot_requested = true;
            }

            let screenshot = ctx.input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = screenshot {
                let [w, h] = image.size;
                let mut rgba = Vec::with_capacity(w * h * 4);
                for px in &image.pixels {
                    rgba.extend_from_slice(&px.to_array());
                }
                match image::save_buffer(&path, &rgba, w as u32, h as u32, image::ColorType::Rgba8)
                {
                    Ok(()) => {
                        let name = path
                            .file_name()
                            .and_then(|s| s.to_str())
                            .unwrap_or("screenshot.png");
                        self.status_message = format!("UI screenshot saved to {}", name);
                        self.ui_screenshot_path = None;
                        if self.ui_exit_after_screenshot {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    }
                    Err(e) => {
                        self.status_message = format!("UI screenshot failed: {}", e);
                    }
                }
            }
        }
    }
}

fn main() -> eframe::Result<()> {
    let inner_size = std::env::var("CRUST_UI_SIZE")
        .ok()
        .and_then(|raw| {
            let (w, h) = raw.split_once('x')?;
            Some([w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?])
        })
        .unwrap_or([1280.0, 820.0]);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(inner_size)
            .with_min_inner_size([920.0, 600.0])
            .with_drag_and_drop(true)
            .with_icon(Arc::new(build_app_icon()))
            .with_title("crust — Internet Image Lifecycle Studio"),
        ..Default::default()
    };

    eframe::run_native(
        "crust",
        options,
        Box::new(|cc| Ok(Box::new(CrustApp::new(cc)))),
    )
}

fn env_flag(key: &str) -> Option<bool> {
    let val = std::env::var(key).ok()?;
    let lower = val.trim().to_ascii_lowercase();
    match lower.as_str() {
        "0" | "false" | "no" | "off" => Some(false),
        _ => Some(true),
    }
}
