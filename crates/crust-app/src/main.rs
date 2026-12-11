#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod canvas;
mod history;
mod panels;
mod theme;
mod worker;

use canvas::{CanvasState, InspectMode};
use crust_core::{
    all_profiles, analyze_image, analyze_image_with_ref, blend_wet_dry_and_region, build_luma_dqt,
    composite_rgba_pixel, compute_amplified_diff, compute_ela, compute_ssimulacra2,
    decode_image_bytes, embed_crust_dna, embed_crust_dna_png, export_split_wipe_gif,
    extract_channel_view, extract_crust_dna_from_bytes, generate_sample_crust_image,
    recompress_to_target_kb, render_forensic_proof, roundtrip_jpeg, roundtrip_jpeg_with_custom_dqt,
    roundtrip_png, synthesize_crust_recipe_from_report, ChannelView, EncodedFrame, ForensicReport,
    FryLevel, LifecycleRun, RouteRun, Surface,
};
#[cfg(feature = "caption")]
use crust_core::{AspectCrop, CaptionFont, CaptionSize, CaptionStyle};
use eframe::egui;
use history::{ChainRecipe, CompactFrame, CompareTarget, HistoryOp, OpKind, OpStack, SavedPreset};
use image::RgbImage;
use panels::{
    draw_left_sidebar, draw_right_telemetry, draw_scrubber, AppMode, DqtInteraction, SidebarAction,
    SidebarParams,
};
use std::borrow::Cow;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use theme::{
    BG_PANEL, BOTTOM_BAR_H, DANGER, DECAY_TEXT, FS, FS_SM, INSPECTOR_BREAKPOINT, INSPECTOR_W, LINE,
    RAIL_W, RAIL_W_COMPACT, TEXT, TEXT_DIM, TEXT_MID, TOP_BAR_COMPACT_BREAKPOINT, TOP_BAR_H,
};
use worker::{accept_preview, PreviewSlot, WorkerHandle, WorkerRequest, WorkerResponse};

#[derive(Clone, Copy, PartialEq, Eq)]
enum TopAction {
    None,
    Open,
    Paste,
    LoadSample,
    Undo,
    Redo,
    Copy,
    SaveFinal,
    ExportProofPng,
    ExportBundle,
    ExportChainBundle,
    ExportDiffPng,
    ExportElaPng,
    CopyDna,
    PasteDna,
    LoadDetectedDna,
    StealCrust,
    ExportSplitWipeGif,
    ByteSniper(u32),
    ToggleHints,
    ToggleShortcuts,
    ToggleInspector,
    ResetView,
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ViewAction {
    None,
    ToggleSplit,
    ToggleQuad,
    TogglePinRef,
    ToggleCompareTarget,
    TogglePeep,
    ToggleGrid,
    ToggleDiff,
    ToggleEla,
    CycleChannel,
    SetDiffGain(u8),
    SetElaQuality(u8),
    ZoomOut,
    ResetZoom,
    ZoomIn,
}

fn short_status(message: &str) -> String {
    const MAX: usize = 72;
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

/// Load the embedded 64x64 Swiss darkroom app icon (`assets/icons/crust-icon-64.png`).
fn build_app_icon() -> egui::IconData {
    const ICON_PNG: &[u8] = include_bytes!("../../../assets/icons/crust-icon-64.png");
    if let Ok(dyn_img) = image::load_from_memory_with_format(ICON_PNG, image::ImageFormat::Png) {
        let rgba = dyn_img.to_rgba8();
        let (width, height) = rgba.dimensions();
        return egui::IconData {
            rgba: rgba.into_raw(),
            width,
            height,
        };
    }
    egui::IconData {
        rgba: vec![0x05, 0x05, 0x05, 0xff],
        width: 1,
        height: 1,
    }
}

const MAX_SESSION_HISTORY: usize = 6;

#[derive(Clone)]
struct SessionSnapshot {
    original_img: RgbImage,
    original_report: ForensicReport,
    loaded_file_name: Option<String>,
    history: OpStack,
    lifecycle_run: Option<LifecycleRun>,
    scrub_stage: usize,
    route_run: Option<RouteRun>,
    route_scrub_hop: usize,
    wet_mix: u8,
    dqt_bias: [f32; 64],
    region_box_active: bool,
    region_rect: [f32; 4],
    detected_dna: Option<String>,
}

fn load_brand_logo(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    const PNG_BYTES: &[u8] = include_bytes!("../../../assets/icons/crust-logo-bar.png");
    let img = image::load_from_memory_with_format(PNG_BYTES, image::ImageFormat::Png).ok()?;
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let color_img =
        egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
    Some(ctx.load_texture("brand_logo", color_img, egui::TextureOptions::LINEAR))
}

struct CrustApp {
    worker: WorkerHandle,
    mode: AppMode,
    surface: Surface,
    seed: u64,
    route_hops: Vec<String>,
    selected_profile_idx: usize,
    fry_level: FryLevel,
    generations: u8,
    target_kb: Option<u32>,

    #[cfg(feature = "caption")]
    caption_text: String,
    #[cfg(feature = "caption")]
    caption_style: CaptionStyle,
    #[cfg(feature = "caption")]
    caption_font: CaptionFont,
    #[cfg(feature = "caption")]
    caption_size: CaptionSize,
    #[cfg(feature = "caption")]
    aspect_crop: AspectCrop,

    original_img: Option<RgbImage>,
    original_report: Option<ForensicReport>,
    original_tex: Option<egui::TextureHandle>,
    loaded_file_name: Option<String>,

    brand_logo_tex: Option<egui::TextureHandle>,
    history: OpStack,
    session_undo: Vec<SessionSnapshot>,
    session_redo: Vec<SessionSnapshot>,
    compare_target: CompareTarget,
    compare_rgb: Option<RgbImage>,
    compare_tex: Option<egui::TextureHandle>,
    compare_report: Option<ForensicReport>,
    inspect_tex: Option<egui::TextureHandle>,
    quad_diff_tex: Option<egui::TextureHandle>,
    quad_ela_tex: Option<egui::TextureHandle>,
    last_compare_target: CompareTarget,
    next_job_id: u64,
    active_job_id: Option<u64>,
    active_cancel: Option<Arc<AtomicBool>>,
    active_preview: Option<PreviewSlot>,
    pending_seed: u64,
    pending_chain_rebuild: Option<Vec<(OpKind, bool)>>,

    lifecycle_run: Option<LifecycleRun>,
    scrub_stage: usize,

    route_run: Option<RouteRun>,
    route_scrub_hop: usize,

    current_frame: Option<EncodedFrame>,
    current_report: Option<ForensicReport>,
    processed_tex: Option<egui::TextureHandle>,

    canvas: CanvasState,
    channel_view: ChannelView,
    diff_gain: f32,
    ela_quality: u8,
    dqt_delta_mode: bool,
    dqt_bias: [f32; 64],
    last_dqt_preview: Instant,
    dqt_pending_full_eval: bool,
    wet_mix: u8,
    last_wet_mix: u8,
    last_region_box_active: bool,
    raw_step_frame: Option<EncodedFrame>,
    raw_step_report: Option<ForensicReport>,
    pinned_ref: Option<(RgbImage, egui::TextureHandle, ForensicReport)>,
    playing_decay: bool,
    last_play_tick: Instant,
    detected_dna: Option<String>,
    hints_enabled: bool,
    show_shortcuts: bool,
    saved_presets: Vec<SavedPreset>,
    new_preset_name: String,
    dna_input: String,
    alt_probe_uv: Option<(f32, f32)>,
    live_elapsed_ms: u64,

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
            generations: 1,
            target_kb: None,
            #[cfg(feature = "caption")]
            caption_text: "WHEN THE JPEG HITS GEN 16".to_string(),
            #[cfg(feature = "caption")]
            caption_style: CaptionStyle::TopBar,
            #[cfg(feature = "caption")]
            caption_font: CaptionFont::Bold,
            #[cfg(feature = "caption")]
            caption_size: CaptionSize::Medium,
            #[cfg(feature = "caption")]
            aspect_crop: AspectCrop::Original,
            original_img: None,
            original_report: None,
            original_tex: None,
            loaded_file_name: None,
            brand_logo_tex: load_brand_logo(&cc.egui_ctx),
            history: OpStack::default(),
            session_undo: Vec::new(),
            session_redo: Vec::new(),
            compare_target: CompareTarget::Original,
            compare_rgb: None,
            compare_tex: None,
            compare_report: None,
            inspect_tex: None,
            quad_diff_tex: None,
            quad_ela_tex: None,
            last_compare_target: CompareTarget::Original,
            next_job_id: 1,
            active_job_id: None,
            active_cancel: None,
            active_preview: None,
            pending_seed: 7,
            pending_chain_rebuild: None,
            lifecycle_run: None,
            scrub_stage: 0,
            route_run: None,
            route_scrub_hop: 0,
            current_frame: None,
            current_report: None,
            processed_tex: None,
            canvas: CanvasState::default(),
            channel_view: ChannelView::Rgb,
            diff_gain: 8.0,
            ela_quality: 90,
            dqt_delta_mode: false,
            dqt_bias: [0.0; 64],
            last_dqt_preview: Instant::now(),
            dqt_pending_full_eval: false,
            wet_mix: 100,
            last_wet_mix: 100,
            last_region_box_active: false,
            raw_step_frame: None,
            raw_step_report: None,
            pinned_ref: None,
            playing_decay: false,
            last_play_tick: Instant::now(),
            detected_dna: None,
            hints_enabled: false,
            show_shortcuts: false,
            saved_presets: Vec::new(),
            new_preset_name: String::new(),
            dna_input: String::new(),
            alt_probe_uv: None,
            live_elapsed_ms: 0,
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
                    #[cfg(feature = "caption")]
                    "caption" => AppMode::Caption,
                    _ => AppMode::DeepFry,
                }),
            ui_demo_started: false,
            ui_frames: 0,
            ui_ready_frames: 0,
            busy: false,
            progress: None,
            status_message: "Ready".to_string(),
        };
        if env_flag("CRUST_UI_HINTS").unwrap_or(false) {
            app.hints_enabled = true;
        }
        if env_flag("CRUST_UI_PIXEL_PEEP").unwrap_or(false) {
            app.canvas.pixel_peep = true;
            app.last_pixel_peep = true;
        }
        if let Some(path) = std::env::var_os("CRUST_UI_IMAGE")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::args_os()
                    .nth(1)
                    .map(PathBuf::from)
                    .filter(|p| p.is_file())
            })
        {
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
            let known: Vec<String> = all_profiles().iter().map(|p| p.id.clone()).collect();
            let hops: Vec<String> = route
                .split(',')
                .map(str::trim)
                .filter(|id| known.iter().any(|k| k == id))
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
                "previous" => CompareTarget::Previous,
                _ => CompareTarget::Original,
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

    fn display_rgb(&self, img: &RgbImage) -> RgbImage {
        extract_channel_view(img, self.channel_view)
    }

    fn active_input_rgb(&self) -> Option<RgbImage> {
        if let Some(op) = self.history.current() {
            op.output.decode_rgb().ok()
        } else {
            self.original_img.clone()
        }
    }

    fn begin_job(&mut self) -> (u64, Arc<AtomicBool>, PreviewSlot) {
        self.session_redo.clear();
        let job_id = self.next_job_id;
        self.next_job_id += 1;
        self.pending_seed = self.seed;
        self.live_elapsed_ms = 0;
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
        self.pending_chain_rebuild = None;
        self.busy = false;
        self.progress = None;
        self.status_message = "Cancelled — reverted to previous step".to_string();
        self.sync_view_to_cursor(ctx);
    }

    fn sync_controls_to_op(&mut self, kind: &OpKind) {
        match kind {
            OpKind::Lifecycle { surface, seed } => {
                self.mode = AppMode::Lifecycle;
                self.surface = *surface;
                self.seed = *seed;
            }
            OpKind::Route { profiles, seed } => {
                self.mode = AppMode::CustomRoute;
                self.route_hops = profiles.clone();
                self.seed = *seed;
            }
            OpKind::Fry { level, seed } => {
                self.mode = AppMode::DeepFry;
                self.fry_level = *level;
                self.seed = *seed;
            }
            #[cfg(feature = "caption")]
            OpKind::Caption {
                text,
                style,
                font,
                size,
                crop,
            } => {
                self.mode = AppMode::Caption;
                self.caption_text = text.clone();
                self.caption_style = *style;
                self.caption_font = *font;
                self.caption_size = *size;
                self.aspect_crop = *crop;
            }
            OpKind::TargetKb { target_kb, .. } => {
                self.target_kb = Some(*target_kb);
            }
        }
    }

    fn rebuild_chain_from_specs(
        &mut self,
        specs: Vec<(OpKind, bool)>,
        status_label: String,
        ctx: &egui::Context,
    ) {
        let Some(orig) = self.original_img.clone() else {
            return;
        };
        let enabled_ops: Vec<OpKind> = specs
            .iter()
            .filter_map(|(k, en)| if *en { Some(k.clone()) } else { None })
            .collect();

        if enabled_ops.is_empty() {
            if specs.is_empty() {
                self.history.clear();
            } else if let (Ok(base_png), Some(orig_report)) =
                (roundtrip_png(&orig), self.original_report.clone())
            {
                let base_compact = CompactFrame::from_encoded(&base_png);
                self.history.clear();
                for (kind, _) in specs {
                    self.history.push(HistoryOp {
                        label: kind.display_label(),
                        kind,
                        enabled: false,
                        output: base_compact.clone(),
                        report: orig_report.clone(),
                        cumulative_ssim2: Some(100.0),
                        delta_ssim2: Some(0.0),
                    });
                }
            }
            self.lifecycle_run = None;
            self.route_run = None;
            self.scrub_stage = 0;
            self.route_scrub_hop = 0;
            self.status_message = status_label;
            self.sync_view_to_cursor(ctx);
            return;
        }

        let (job_id, cancel, preview_slot) = self.begin_job();
        let count = enabled_ops.len();
        self.pending_chain_rebuild = Some(specs);
        self.progress = Some((0, count, status_label.clone()));
        self.status_message = status_label;
        let _ = self.worker.tx.send(WorkerRequest::RunChain {
            job_id,
            cancel,
            preview_slot,
            image: orig,
            ops: enabled_ops,
        });
    }

    fn roll_crust(&mut self, ctx: &egui::Context) {
        let profiles = all_profiles();
        if profiles.is_empty() || self.original_img.is_none() || self.busy {
            return;
        }
        let seed_a = rand::random::<u32>() as u64;
        let seed_b = rand::random::<u32>() as u64;
        let mut hops = Vec::new();
        let hop_count = 2 + (rand::random::<u8>() as usize % 2);
        for _ in 0..hop_count {
            let idx = rand::random::<usize>() % profiles.len();
            hops.push(profiles[idx].id.clone());
        }
        let fry_levels = [FryLevel::Classic, FryLevel::DeepFried, FryLevel::LowRes];
        let fry = fry_levels[rand::random::<usize>() % fry_levels.len()];
        let ops = vec![
            (
                OpKind::Route {
                    profiles: hops,
                    seed: seed_a,
                },
                true,
            ),
            (
                OpKind::Fry {
                    level: fry,
                    seed: seed_b,
                },
                true,
            ),
        ];
        self.seed = seed_a;
        self.rebuild_chain_from_specs(ops, "Rolling random crust chain…".to_string(), ctx);
    }

    fn load_sample_image(&mut self, ctx: &egui::Context) {
        let img = generate_sample_crust_image();
        match roundtrip_png(&img) {
            Ok(frame) => {
                self.set_loaded_image(
                    ctx,
                    frame.rgb,
                    frame.bytes,
                    Some("sample_chart.png".to_string()),
                    "Loaded 800×600 darkroom test chart".to_string(),
                );
            }
            Err(e) => {
                self.status_message = format!("Failed to build sample chart: {e}");
            }
        }
    }

    fn sync_view_to_cursor(&mut self, ctx: &egui::Context) {
        if let Some(op) = self.history.current() {
            match op.output.decode_rgb() {
                Ok(rgb) => {
                    self.raw_step_frame = Some(EncodedFrame {
                        rgb,
                        bytes: op.output.bytes.clone(),
                        format: op.output.format,
                        quality: op.output.quality,
                        progressive: op.output.progressive,
                    });
                    self.raw_step_report = Some(op.report.clone());
                }
                Err(e) => {
                    self.raw_step_frame = None;
                    self.raw_step_report = None;
                    self.current_frame = None;
                    self.processed_tex = None;
                    self.status_message = format!("History decode failed: {e}");
                }
            }
        } else {
            self.raw_step_frame = None;
            self.raw_step_report = self.original_report.clone();
        }

        let use_previous = matches!(self.compare_target, CompareTarget::Previous)
            && self.history.previous().is_some();
        let mut set_compare = false;
        if use_previous {
            if let Some(prev) = self.history.previous() {
                match prev.output.decode_rgb() {
                    Ok(rgb) => {
                        let disp = self.display_rgb(&rgb);
                        self.compare_tex = Some(rgb_to_texture(
                            ctx,
                            "compare",
                            &disp,
                            self.canvas.pixel_peep,
                        ));
                        self.compare_rgb = Some(rgb);
                        self.compare_report = Some(prev.report.clone());
                        set_compare = true;
                    }
                    Err(e) => {
                        self.status_message = format!("Compare decode failed: {e}");
                    }
                }
            }
        }
        if !set_compare {
            self.compare_rgb = self.original_img.clone();
            self.compare_tex = self.original_tex.clone();
            self.compare_report = self.original_report.clone();
        }
        self.recomposite_active_view(ctx);
    }

    fn recomposite_active_view(&mut self, ctx: &egui::Context) {
        self.recomposite_active_view_inner(ctx, false);
    }

    fn recomposite_active_view_inner(&mut self, ctx: &egui::Context, fast_preview: bool) {
        let has_dqt = self.dqt_bias.iter().any(|&b| b > 0.001);
        let region_opt = if self.canvas.region_box_active {
            Some(self.canvas.region_rect)
        } else {
            None
        };
        let needs_blend = self.wet_mix < 100 || region_opt.is_some();

        // Allow Playable DQT even on original image when no chain steps exist yet
        let base_frame = match self.raw_step_frame.clone() {
            Some(f) => Some(f),
            None if has_dqt => self.original_img.as_ref().map(|orig| EncodedFrame {
                rgb: orig.clone(),
                bytes: Vec::new(),
                format: crust_core::CodecFormat::Jpeg,
                quality: self
                    .original_report
                    .as_ref()
                    .and_then(|r| r.q_luma)
                    .unwrap_or(82),
                progressive: false,
            }),
            None => None,
        };

        let Some(mut frame) = base_frame else {
            self.current_frame = None;
            self.current_report = self.original_report.clone();
            self.processed_tex = None;
            self.rebuild_inspect_texture(ctx);
            return;
        };

        let mut report = self
            .raw_step_report
            .clone()
            .or_else(|| self.original_report.clone());
        let mut modified = false;

        if has_dqt {
            let q = report
                .as_ref()
                .and_then(|r| r.q_luma)
                .unwrap_or(frame.quality.clamp(10, 92));
            let table = build_luma_dqt(q, &self.dqt_bias);
            if let Ok(crushed) =
                roundtrip_jpeg_with_custom_dqt(&frame.rgb, &table, q, frame.progressive)
            {
                frame = crushed;
                modified = true;
            }
        }

        if needs_blend {
            let blend_base = self.compare_rgb.as_ref().or(self.original_img.as_ref());
            if let Some(base) = blend_base {
                let blended = blend_wet_dry_and_region(base, &frame.rgb, self.wet_mix, region_opt);
                let reencoded = match frame.format {
                    crust_core::CodecFormat::Png => roundtrip_png(&blended),
                    _ => roundtrip_jpeg(&blended, frame.quality.clamp(10, 95), frame.progressive),
                };
                if let Ok(mut f) = reencoded {
                    f.rgb = blended;
                    frame = f;
                    modified = true;
                }
            }
        }

        if modified && !fast_preview {
            let ref_img = self
                .pinned_ref
                .as_ref()
                .map(|(img, _, _)| img)
                .or(self.compare_rgb.as_ref())
                .or(self.original_img.as_ref());
            report = Some(match ref_img {
                Some(r) => analyze_image_with_ref(&frame.bytes, &frame.rgb, r),
                None => analyze_image(&frame.bytes, &frame.rgb),
            });
        }

        let disp = self.display_rgb(&frame.rgb);
        self.processed_tex = Some(rgb_to_texture(
            ctx,
            "processed",
            &disp,
            self.canvas.pixel_peep,
        ));
        self.current_frame = Some(frame);
        self.current_report = report;
        self.rebuild_inspect_texture(ctx);
    }

    fn rebuild_inspect_texture(&mut self, ctx: &egui::Context) {
        const ELA_GAIN: f32 = 15.0;
        let base = self
            .pinned_ref
            .as_ref()
            .map(|(img, _, _)| img)
            .or(self.compare_rgb.as_ref())
            .or(self.original_img.as_ref());
        let cur = self.current_frame.as_ref().map(|f| &f.rgb);

        if self.canvas.quad_mode {
            self.quad_diff_tex = match (base, cur) {
                (Some(b), Some(c)) => {
                    let diff = compute_amplified_diff(b, c, self.diff_gain);
                    Some(rgb_to_texture(
                        ctx,
                        "quad_diff",
                        &diff,
                        self.canvas.pixel_peep,
                    ))
                }
                _ => None,
            };
            self.quad_ela_tex = cur.or(self.original_img.as_ref()).and_then(|img| {
                compute_ela(img, self.ela_quality, ELA_GAIN)
                    .ok()
                    .map(|ela| rgb_to_texture(ctx, "quad_ela", &ela, self.canvas.pixel_peep))
            });
        } else {
            self.quad_diff_tex = None;
            self.quad_ela_tex = None;
        }

        match self.canvas.inspect_mode {
            InspectMode::Normal => {
                self.inspect_tex = None;
            }
            InspectMode::Diff => {
                self.inspect_tex = match (base, cur) {
                    (Some(b), Some(c)) => {
                        let diff = compute_amplified_diff(b, c, self.diff_gain);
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
                let target = cur.or(self.original_img.as_ref());
                self.inspect_tex = target.and_then(|img| {
                    compute_ela(img, self.ela_quality, ELA_GAIN)
                        .ok()
                        .map(|ela| rgb_to_texture(ctx, "inspect", &ela, self.canvas.pixel_peep))
                });
            }
        }
    }

    fn snapshot_current_session(&self) -> Option<SessionSnapshot> {
        let original_img = self.original_img.clone()?;
        let original_report = self.original_report.clone()?;
        Some(SessionSnapshot {
            original_img,
            original_report,
            loaded_file_name: self.loaded_file_name.clone(),
            history: self.history.clone(),
            lifecycle_run: self.lifecycle_run.clone(),
            scrub_stage: self.scrub_stage,
            route_run: self.route_run.clone(),
            route_scrub_hop: self.route_scrub_hop,
            wet_mix: self.wet_mix,
            dqt_bias: self.dqt_bias,
            region_box_active: self.canvas.region_box_active,
            region_rect: self.canvas.region_rect,
            detected_dna: self.detected_dna.clone(),
        })
    }

    fn push_session_snapshot(stack: &mut Vec<SessionSnapshot>, snap: SessionSnapshot) {
        stack.push(snap);
        if stack.len() > MAX_SESSION_HISTORY {
            let overflow = stack.len() - MAX_SESSION_HISTORY;
            stack.drain(0..overflow);
        }
    }

    fn push_session_undo(&mut self) {
        if let Some(snap) = self.snapshot_current_session() {
            Self::push_session_snapshot(&mut self.session_undo, snap);
            self.session_redo.clear();
        }
    }

    fn restore_session(&mut self, snap: SessionSnapshot, ctx: &egui::Context) {
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        let disp = self.display_rgb(&snap.original_img);
        let tex = rgb_to_texture(ctx, "original", &disp, self.canvas.pixel_peep);
        self.original_img = Some(snap.original_img);
        self.original_report = Some(snap.original_report);
        self.original_tex = Some(tex);
        self.loaded_file_name = snap.loaded_file_name;
        self.history = snap.history;
        self.lifecycle_run = snap.lifecycle_run;
        self.scrub_stage = snap.scrub_stage;
        self.route_run = snap.route_run;
        self.route_scrub_hop = snap.route_scrub_hop;
        self.wet_mix = snap.wet_mix;
        self.last_wet_mix = snap.wet_mix;
        self.dqt_bias = snap.dqt_bias;
        self.canvas.region_box_active = snap.region_box_active;
        self.last_region_box_active = snap.region_box_active;
        self.canvas.region_rect = snap.region_rect;
        self.detected_dna = snap.detected_dna;
        self.active_job_id = None;
        self.active_cancel = None;
        self.active_preview = None;
        self.pending_chain_rebuild = None;
        self.busy = false;
        self.progress = None;
        self.pinned_ref = None;
        self.playing_decay = false;
        self.confirm_clear = false;
        self.canvas.reset_view();
        self.sync_view_to_cursor(ctx);
        let top_is_lifecycle = matches!(
            self.history.current().map(|o| &o.kind),
            Some(OpKind::Lifecycle { .. })
        );
        let top_is_route = matches!(
            self.history.current().map(|o| &o.kind),
            Some(OpKind::Route { .. })
        );
        if top_is_lifecycle && self.lifecycle_run.is_some() {
            self.apply_lifecycle_scrub(ctx);
        } else if top_is_route && self.route_run.is_some() {
            self.apply_route_scrub(ctx);
        }
        ctx.request_repaint();
    }

    fn undo_history(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        if self.history.undo() {
            self.lifecycle_run = None;
            self.route_run = None;
            self.scrub_stage = 0;
            self.route_scrub_hop = 0;
            self.sync_view_to_cursor(ctx);
            self.status_message = "Undo".to_string();
            return;
        }
        if let Some(prev) = self.session_undo.pop() {
            if let Some(cur) = self.snapshot_current_session() {
                Self::push_session_snapshot(&mut self.session_redo, cur);
            }
            let name = prev
                .loaded_file_name
                .clone()
                .unwrap_or_else(|| "previous image".to_string());
            self.restore_session(prev, ctx);
            self.status_message = format!("Undo · restored {}", name);
        }
    }

    fn redo_history(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        if self.history.redo() {
            self.lifecycle_run = None;
            self.route_run = None;
            self.scrub_stage = 0;
            self.route_scrub_hop = 0;
            self.sync_view_to_cursor(ctx);
            self.status_message = "Redo".to_string();
            return;
        }
        if let Some(next) = self.session_redo.pop() {
            if let Some(cur) = self.snapshot_current_session() {
                Self::push_session_snapshot(&mut self.session_undo, cur);
            }
            let name = next
                .loaded_file_name
                .clone()
                .unwrap_or_else(|| "next image".to_string());
            self.restore_session(next, ctx);
            self.status_message = format!("Redo · restored {}", name);
        }
    }

    fn current_dna_code(&self) -> Option<String> {
        let recipe = self.history.to_chain_recipe();
        if recipe.ops.is_empty() {
            None
        } else {
            recipe.to_dna_code().ok()
        }
    }

    fn save_final(&mut self) {
        let Some(frame) = &self.current_frame else {
            return;
        };
        let ext = frame.format.extension();
        let bytes = match self.current_dna_code() {
            Some(dna) => embed_crust_dna(&frame.bytes, frame.format, &dna),
            None => frame.bytes.clone(),
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("crust_output.{}", ext))
            .save_file()
        {
            match fs::write(&path, &bytes) {
                Ok(_) => {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("file");
                    self.status_message = if self.current_dna_code().is_some() {
                        format!("Saved {} (CRUST2 metadata embedded)", name)
                    } else {
                        format!("Saved {}", name)
                    };
                }
                Err(e) => self.status_message = format!("Save failed: {}", e),
            }
        }
    }

    fn export_forensic_proof_png(&mut self) {
        let (Some(orig), Some(orig_rep), Some(proc_frame), Some(proc_rep)) = (
            self.original_img.as_ref(),
            self.original_report.as_ref(),
            self.current_frame.as_ref(),
            self.current_report.as_ref(),
        ) else {
            return;
        };
        let dna = self
            .current_dna_code()
            .unwrap_or_else(|| "CRUST2-BASE".to_string());
        let proof = match render_forensic_proof(orig, &proc_frame.rgb, orig_rep, proc_rep, &dna) {
            Ok(img) => img,
            Err(e) => {
                self.status_message = format!("Proof render failed: {e}");
                return;
            }
        };
        let png_frame = match roundtrip_png(&proof) {
            Ok(f) => f,
            Err(e) => {
                self.status_message = format!("Proof PNG encode failed: {e}");
                return;
            }
        };
        let tagged = if self.current_dna_code().is_some() {
            embed_crust_dna_png(&png_frame.bytes, &dna)
        } else {
            png_frame.bytes
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("crust_forensic_proof.png")
            .add_filter("PNG image", &["png"])
            .save_file()
        {
            match fs::write(&path, &tagged) {
                Ok(()) => {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("proof");
                    self.status_message = format!("Saved Forensic Proof {}", name);
                }
                Err(e) => self.status_message = format!("Failed to save Proof PNG: {e}"),
            }
        }
    }

    fn export_split_wipe_gif_dialog(&mut self) {
        let (Some(orig), Some(proc_frame)) = (
            self.pinned_ref
                .as_ref()
                .map(|(img, _, _)| img)
                .or(self.original_img.as_ref()),
            self.current_frame.as_ref(),
        ) else {
            return;
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name("crust_split_wipe.gif")
            .add_filter("GIF animation", &["gif"])
            .save_file()
        {
            match export_split_wipe_gif(orig, &proc_frame.rgb, &path) {
                Ok(()) => {
                    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("gif");
                    self.status_message = format!("Exported Split-Wipe GIF {}", name);
                }
                Err(e) => self.status_message = format!("Split-Wipe GIF failed: {e}"),
            }
        }
    }

    fn export_byte_sniper(&mut self, target_kb: u32) {
        let Some(frame) = &self.current_frame else {
            return;
        };
        let squeezed = match recompress_to_target_kb(&frame.rgb, target_kb, false) {
            Ok(f) => f,
            Err(e) => {
                self.status_message = format!("Byte-Sniper failed: {e}");
                return;
            }
        };
        let bytes = match self.current_dna_code() {
            Some(dna) => embed_crust_dna(&squeezed.bytes, crust_core::CodecFormat::Jpeg, &dna),
            None => squeezed.bytes,
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("crust_sniper_{target_kb}kb.jpg"))
            .add_filter("JPEG image", &["jpg", "jpeg"])
            .save_file()
        {
            match fs::write(&path, &bytes) {
                Ok(()) => {
                    let kb = bytes.len() as f64 / 1024.0;
                    self.status_message = format!(
                        "Byte-Sniper saved {:.1} KB (Q{}, target <= {} KB)",
                        kb, squeezed.quality, target_kb
                    );
                }
                Err(e) => self.status_message = format!("Byte-Sniper save failed: {e}"),
            }
        }
    }

    fn steal_crust_from_dialog(&mut self, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("Images", &["png", "jpg", "jpeg", "webp", "avif", "gif"])
            .pick_file()
        else {
            return;
        };
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) => {
                self.status_message = format!("Steal Crust read error: {e}");
                return;
            }
        };
        let img = match decode_image_bytes(&bytes) {
            Ok(i) => i,
            Err(e) => {
                self.status_message = format!("Steal Crust decode error: {e}");
                return;
            }
        };
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("wild_meme");

        let (ops, source_tag) = if let Some(dna) = extract_crust_dna_from_bytes(&bytes) {
            match ChainRecipe::from_dna_code(&dna) {
                Ok(recipe) => (recipe.ops, "embedded CRUST2 DNA"),
                Err(_) => {
                    let rep = analyze_image(&bytes, &img);
                    (
                        synthesize_crust_recipe_from_report(&rep, self.seed),
                        "forensic signature",
                    )
                }
            }
        } else {
            let rep = analyze_image(&bytes, &img);
            (
                synthesize_crust_recipe_from_report(&rep, self.seed),
                "forensic signature",
            )
        };

        let preset_name = format!("Stolen: {}", stem);
        self.saved_presets.retain(|p| p.name != preset_name);
        self.saved_presets.push(SavedPreset {
            name: preset_name.clone(),
            ops: ops.clone(),
        });

        if self.original_img.is_some() {
            let specs: Vec<(OpKind, bool)> = ops.into_iter().map(|op| (op, true)).collect();
            self.rebuild_chain_from_specs(
                specs,
                format!("Applying stolen crust ({})…", source_tag),
                ctx,
            );
            self.status_message = format!("Stole {} ({}) -> saved preset", stem, source_tag);
        } else {
            self.set_loaded_image(
                ctx,
                img,
                bytes,
                path.file_name()
                    .and_then(|s| s.to_str())
                    .map(|s| s.to_string()),
                format!("Stole {} ({}) -> saved preset", stem, source_tag),
            );
        }
    }

    fn toggle_pin_ref(&mut self, ctx: &egui::Context) {
        if self.pinned_ref.is_some() {
            self.pinned_ref = None;
            self.status_message = "Unpinned Reference A".to_string();
        } else if let (Some(frame), Some(rep)) =
            (self.current_frame.as_ref(), self.current_report.as_ref())
        {
            let disp = self.display_rgb(&frame.rgb);
            let tex = rgb_to_texture(ctx, "pinned_ref", &disp, self.canvas.pixel_peep);
            self.pinned_ref = Some((frame.rgb.clone(), tex, rep.clone()));
            if !self.canvas.quad_mode && self.canvas.inspect_mode == InspectMode::Normal {
                self.canvas.split_compare = true;
            }
            self.status_message = "Pinned current output as Reference A".to_string();
        }
        self.rebuild_inspect_texture(ctx);
    }

    fn copy_dna_code(&mut self) {
        let recipe = self.history.to_chain_recipe();
        if recipe.ops.is_empty() {
            self.status_message = "No active chain steps for DNA code".to_string();
            return;
        }
        match recipe.to_dna_code() {
            Ok(code) => match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(code)) {
                Ok(()) => {
                    self.status_message =
                        format!("Copied CRUST2 DNA code ({} steps)", recipe.ops.len());
                }
                Err(e) => self.status_message = format!("Clipboard error: {e}"),
            },
            Err(e) => self.status_message = format!("DNA encode failed: {e}"),
        }
    }

    fn load_dna_code(&mut self, code: &str, ctx: &egui::Context) {
        if self.busy || self.original_img.is_none() {
            return;
        }
        match ChainRecipe::from_dna_code(code) {
            Ok(recipe) => {
                let specs = recipe.ops.into_iter().map(|op| (op, true)).collect();
                self.rebuild_chain_from_specs(specs, "Applying CRUST2 DNA chain…".to_string(), ctx);
            }
            Err(e) => {
                self.status_message = format!("Invalid DNA code: {e}");
            }
        }
    }

    fn paste_dna_from_clipboard(&mut self, ctx: &egui::Context) {
        let text = match arboard::Clipboard::new().and_then(|mut cb| cb.get_text()) {
            Ok(t) => t,
            Err(e) => {
                self.status_message = format!("Clipboard has no CRUST2 DNA text: {e}");
                return;
            }
        };
        let trimmed = text.trim();
        if !trimmed.starts_with("CRUST2-") {
            self.status_message = "Clipboard does not contain a CRUST2- DNA code".to_string();
            return;
        }
        if self.original_img.is_none() {
            self.dna_input = trimmed.to_string();
            self.status_message =
                "CRUST2 DNA ready — load an image first, then press Ctrl+V to apply".to_string();
            return;
        }
        self.dna_input = trimmed.to_string();
        self.load_dna_code(trimmed, ctx);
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
        let ops: Vec<HistoryOp> = self
            .history
            .applied()
            .iter()
            .filter(|op| op.enabled)
            .cloned()
            .collect();
        if ops.is_empty() {
            self.status_message = "No enabled chain steps to export".to_string();
            return;
        }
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
        let Some(current) = self.current_frame.as_ref().map(|f| &f.rgb) else {
            return;
        };
        let baseline = self
            .compare_rgb
            .as_ref()
            .or(self.original_img.as_ref())
            .unwrap_or(current);
        let diff = compute_amplified_diff(baseline, current, self.diff_gain);
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("crust_diff_{:.0}x.png", self.diff_gain))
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
        const ELA_GAIN: f32 = 15.0;
        let Some(current) = self
            .current_frame
            .as_ref()
            .map(|f| &f.rgb)
            .or(self.original_img.as_ref())
        else {
            return;
        };
        let ela = match compute_ela(current, self.ela_quality, ELA_GAIN) {
            Ok(img) => img,
            Err(e) => {
                self.status_message = format!("Failed to compute ELA: {}", e);
                return;
            }
        };
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(format!("crust_ela_q{}.png", self.ela_quality))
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

    fn scrub_to_cursor(&mut self, target: usize, ctx: &egui::Context) {
        if self.busy {
            return;
        }
        let target = target.min(self.history.len());
        if target == self.history.cursor() {
            return;
        }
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
        if let Some(op) = self.history.current().cloned() {
            self.sync_controls_to_op(&op.kind);
        }
        self.sync_view_to_cursor(ctx);
        self.status_message = format!("Step {}/{}", self.history.cursor(), self.history.len());
    }

    fn set_loaded_image(
        &mut self,
        ctx: &egui::Context,
        img: RgbImage,
        bytes: Vec<u8>,
        file_name: Option<String>,
        label: String,
    ) {
        self.push_session_undo();
        let detected_dna = extract_crust_dna_from_bytes(&bytes);
        let report = analyze_image(&bytes, &img);
        let disp = self.display_rgb(&img);
        let tex = rgb_to_texture(ctx, "original", &disp, self.canvas.pixel_peep);
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.original_img = Some(img);
        self.original_report = Some(report);
        self.original_tex = Some(tex);
        self.loaded_file_name = file_name;
        self.history.clear();
        self.compare_rgb = None;
        self.compare_tex = None;
        self.compare_report = None;
        self.inspect_tex = None;
        self.quad_diff_tex = None;
        self.quad_ela_tex = None;
        self.active_job_id = None;
        self.active_cancel = None;
        self.active_preview = None;
        self.pending_chain_rebuild = None;
        self.busy = false;
        self.progress = None;
        self.lifecycle_run = None;
        self.scrub_stage = 0;
        self.route_run = None;
        self.route_scrub_hop = 0;
        self.current_frame = None;
        self.current_report = None;
        self.processed_tex = None;
        self.raw_step_frame = None;
        self.raw_step_report = self.original_report.clone();
        self.dqt_bias = [0.0; 64];
        self.wet_mix = 100;
        self.last_wet_mix = 100;
        self.canvas.region_box_active = false;
        self.last_region_box_active = false;
        self.pinned_ref = None;
        self.playing_decay = false;
        self.detected_dna = detected_dna;
        self.canvas.reset_view();
        self.confirm_clear = false;
        self.status_message = if self.detected_dna.is_some() {
            format!("{} · Embedded CRUST2 DNA found", label)
        } else {
            label
        };
    }

    fn clear_image(&mut self, ctx: &egui::Context) {
        self.push_session_undo();
        if let Some(cancel) = &self.active_cancel {
            cancel.store(true, Ordering::Relaxed);
        }
        self.original_img = None;
        self.original_report = None;
        self.original_tex = None;
        self.loaded_file_name = None;
        self.history.clear();
        self.compare_rgb = None;
        self.compare_tex = None;
        self.compare_report = None;
        self.inspect_tex = None;
        self.quad_diff_tex = None;
        self.quad_ela_tex = None;
        self.active_job_id = None;
        self.active_cancel = None;
        self.active_preview = None;
        self.pending_chain_rebuild = None;
        self.lifecycle_run = None;
        self.scrub_stage = 0;
        self.route_run = None;
        self.route_scrub_hop = 0;
        self.current_frame = None;
        self.current_report = None;
        self.processed_tex = None;
        self.raw_step_frame = None;
        self.raw_step_report = None;
        self.dqt_bias = [0.0; 64];
        self.wet_mix = 100;
        self.last_wet_mix = 100;
        self.canvas.region_box_active = false;
        self.last_region_box_active = false;
        self.pinned_ref = None;
        self.playing_decay = false;
        self.detected_dna = None;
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
                let name = path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("image")
                    .to_string();
                let label = format!("Loaded {}", name);
                self.set_loaded_image(ctx, img, bytes, Some(name), label);
            }
            Err(err) => {
                self.status_message = format!("Failed to load image: {}", err);
            }
        }
    }

    fn load_image_from_clipboard(&mut self, ctx: &egui::Context) {
        if let Ok(txt) = arboard::Clipboard::new().and_then(|mut cb| cb.get_text()) {
            let trimmed = txt.trim();
            if trimmed.starts_with("CRUST2-") {
                if self.original_img.is_some() {
                    self.dna_input = trimmed.to_string();
                    self.load_dna_code(trimmed, ctx);
                } else {
                    self.dna_input = trimmed.to_string();
                    self.status_message =
                        "CRUST2 DNA ready — load an image first, then Paste to apply".to_string();
                }
                return;
            }
        }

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
                self.set_loaded_image(ctx, img, bytes, Some("clipboard.png".to_string()), label);
            }
            Err(err) => {
                if let Some(path) = arboard::Clipboard::new()
                    .ok()
                    .and_then(|mut cb| cb.get_text().ok())
                    .and_then(|txt| parse_clipboard_file_path(&txt))
                {
                    self.load_image_from_path(ctx, path);
                } else {
                    self.status_message = format!("Clipboard paste failed: {}", err);
                }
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
            let disp = self.display_rgb(orig);
            self.original_tex = Some(rgb_to_texture(
                ctx,
                "original",
                &disp,
                self.canvas.pixel_peep,
            ));
        }
        self.sync_view_to_cursor(ctx);
    }

    fn apply_lifecycle_scrub(&mut self, ctx: &egui::Context) {
        if self.scrub_stage == 0 {
            self.raw_step_frame = None;
            self.raw_step_report = self.original_report.clone();
            self.recomposite_active_view(ctx);
            return;
        }
        if let Some(run) = &self.lifecycle_run {
            if let Some(stage) = run.stages.get(self.scrub_stage - 1) {
                self.raw_step_frame = Some(stage.frame.clone());
                self.raw_step_report = Some(stage.report.clone());
                self.recomposite_active_view(ctx);
            }
        }
    }

    fn apply_route_scrub(&mut self, ctx: &egui::Context) {
        if self.route_scrub_hop == 0 {
            self.raw_step_frame = None;
            self.raw_step_report = self.original_report.clone();
            self.recomposite_active_view(ctx);
            return;
        }
        if let Some(run) = &self.route_run {
            if let Some(hop) = run.hops.get(self.route_scrub_hop - 1) {
                self.raw_step_frame = Some(hop.frame.clone());
                self.raw_step_report = Some(hop.report.clone());
                self.recomposite_active_view(ctx);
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
            #[cfg(feature = "caption")]
            AppMode::Caption => {
                self.progress = Some((0, 1, "Baking caption…".to_string()));
                self.status_message = "Baking meme caption…".to_string();
                let _ = self.worker.tx.send(WorkerRequest::RunCaption {
                    job_id,
                    image: img,
                    text: self.caption_text.clone(),
                    style: self.caption_style,
                    font: self.caption_font,
                    size: self.caption_size,
                    crop: self.aspect_crop,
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
            key_1,
            key_2,
            key_3,
            key_4,
            key_5,
            key_0,
            key_q,
            key_c,
            key_space,
            key_question,
            key_esc,
        ) = ctx.input(|i| {
            let no_cmd = !i.modifiers.command && !i.modifiers.ctrl && !i.modifiers.alt;
            (
                i.modifiers.command && i.key_pressed(egui::Key::V),
                i.modifiers.command && i.key_pressed(egui::Key::C),
                i.modifiers.command && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                i.modifiers.command
                    && ((i.modifiers.shift && i.key_pressed(egui::Key::Z))
                        || i.key_pressed(egui::Key::Y)),
                no_cmd && i.key_pressed(egui::Key::I),
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                no_cmd && i.key_pressed(egui::Key::Num1),
                no_cmd && i.key_pressed(egui::Key::Num2),
                no_cmd && i.key_pressed(egui::Key::Num3),
                no_cmd && i.key_pressed(egui::Key::Num4),
                no_cmd && i.key_pressed(egui::Key::Num5),
                no_cmd && i.key_pressed(egui::Key::Num0),
                no_cmd && i.key_pressed(egui::Key::Q),
                no_cmd && i.key_pressed(egui::Key::C),
                no_cmd && i.key_pressed(egui::Key::Space),
                no_cmd
                    && (i.key_pressed(egui::Key::Questionmark)
                        || (i.modifiers.shift && i.key_pressed(egui::Key::Slash))),
                i.key_pressed(egui::Key::Escape),
            )
        });

        if key_esc {
            self.show_shortcuts = false;
            self.confirm_clear = false;
        }
        if key_question {
            self.show_shortcuts = !self.show_shortcuts;
        }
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
        if key_1 {
            self.canvas.quad_mode = false;
            self.canvas.split_compare = !self.canvas.split_compare;
        }
        if key_q {
            self.canvas.quad_mode = !self.canvas.quad_mode;
            if self.canvas.quad_mode {
                self.canvas.split_compare = false;
            }
            self.rebuild_inspect_texture(ctx);
        }
        if key_2 {
            self.canvas.pixel_peep = !self.canvas.pixel_peep;
        }
        if key_3 {
            self.canvas.show_dct_grid = !self.canvas.show_dct_grid;
        }
        if key_4 {
            self.canvas.quad_mode = false;
            self.canvas.inspect_mode = if self.canvas.inspect_mode == InspectMode::Diff {
                InspectMode::Normal
            } else {
                InspectMode::Diff
            };
            self.rebuild_inspect_texture(ctx);
        }
        if key_5 {
            self.canvas.quad_mode = false;
            self.canvas.inspect_mode = if self.canvas.inspect_mode == InspectMode::Ela {
                InspectMode::Normal
            } else {
                InspectMode::Ela
            };
            self.rebuild_inspect_texture(ctx);
        }
        if key_c {
            self.channel_view = self.channel_view.next();
            self.refresh_textures(ctx);
        }
        if key_space && !self.busy {
            let has_timeline = self.lifecycle_run.is_some()
                || self.route_run.is_some()
                || !self.history.all().is_empty();
            if has_timeline {
                self.playing_decay = !self.playing_decay;
                self.last_play_tick = Instant::now();
            }
        }
        if key_0 {
            self.canvas.reset_view();
        }

        if let Some(run) = &self.lifecycle_run {
            let max_stage = run.stages.len();
            if left_pressed && self.scrub_stage > 0 {
                self.scrub_stage -= 1;
                self.apply_lifecycle_scrub(ctx);
            } else if right_pressed && self.scrub_stage < max_stage {
                self.scrub_stage += 1;
                self.apply_lifecycle_scrub(ctx);
            }
        } else if let Some(run) = &self.route_run {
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

    fn format_pixel_probe(&self, uv: (f32, f32)) -> Option<String> {
        let proc_img = self
            .current_frame
            .as_ref()
            .map(|f| &f.rgb)
            .or(self.original_img.as_ref())?;
        let (pw, ph) = proc_img.dimensions();
        if pw == 0 || ph == 0 {
            return None;
        }
        let px = ((uv.0 * pw as f32) as u32).min(pw - 1);
        let py = ((uv.1 * ph as f32) as u32).min(ph - 1);
        let p = proc_img.get_pixel(px, py);

        if let Some(orig) = &self.original_img {
            let (ow, oh) = orig.dimensions();
            if ow > 0 && oh > 0 {
                let ox = ((uv.0 * ow as f32) as u32).min(ow - 1);
                let oy = ((uv.1 * oh as f32) as u32).min(oh - 1);
                let o = orig.get_pixel(ox, oy);
                let dr = (p[0] as i32 - o[0] as i32).abs();
                let dg = (p[1] as i32 - o[1] as i32).abs();
                let db = (p[2] as i32 - o[2] as i32).abs();
                let delta = dr + dg + db;
                return Some(format!(
                    "PROBE ({}, {}) · Orig #{:02X}{:02X}{:02X} → Proc #{:02X}{:02X}{:02X} · dRGB {}",
                    px, py, o[0], o[1], o[2], p[0], p[1], p[2], delta
                ));
            }
        }
        Some(format!(
            "PROBE ({}, {}) · #{:02X}{:02X}{:02X}",
            px, py, p[0], p[1], p[2]
        ))
    }

    fn poll_worker(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.worker.rx.try_recv() {
            match msg {
                WorkerResponse::Progress {
                    job_id,
                    current,
                    total,
                    elapsed_ms,
                    label,
                } => {
                    if self.active_job_id == Some(job_id) {
                        self.live_elapsed_ms = elapsed_ms;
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
                                enabled: true,
                                output: CompactFrame::from_encoded(&final_stage.frame),
                                report: final_stage.report.clone(),
                                cumulative_ssim2: cumulative,
                                delta_ssim2: None,
                            });
                            self.scrub_stage = run.stages.len();
                            self.lifecycle_run = Some(run);
                            self.route_run = None;
                            self.status_message = format!(
                                "Lifecycle complete ({} stages · {}ms)",
                                self.scrub_stage, self.live_elapsed_ms
                            );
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
                                enabled: true,
                                output: CompactFrame::from_encoded(&final_hop.frame),
                                report: final_hop.report.clone(),
                                cumulative_ssim2: cumulative,
                                delta_ssim2: None,
                            });
                            self.route_scrub_hop = run.hops.len();
                            self.route_run = Some(run);
                            self.lifecycle_run = None;
                            self.status_message = format!(
                                "Route complete ({} hops · {}ms)",
                                self.route_scrub_hop, self.live_elapsed_ms
                            );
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
                                enabled: true,
                                output: CompactFrame::from_encoded(&res.frame),
                                report: res.report.clone(),
                                cumulative_ssim2: cumulative,
                                delta_ssim2: None,
                            });
                            self.lifecycle_run = None;
                            self.route_run = None;
                            self.scrub_stage = 0;
                            self.route_scrub_hop = 0;
                            self.status_message = format!(
                                "Deep-fry ({}) complete ({}ms)",
                                res.level.as_str(),
                                self.live_elapsed_ms
                            );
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
                #[cfg(feature = "caption")]
                WorkerResponse::Caption { job_id, result } => {
                    if self.active_job_id != Some(job_id) {
                        continue;
                    }
                    self.busy = false;
                    self.progress = None;
                    self.active_job_id = None;
                    self.active_cancel = None;
                    self.active_preview = None;
                    match result {
                        Ok(step) => {
                            let cumulative = self
                                .original_img
                                .as_ref()
                                .and_then(|orig| compute_ssimulacra2(orig, &step.frame.rgb));
                            self.history.push(HistoryOp {
                                label: step.label,
                                kind: step.kind,
                                enabled: true,
                                output: CompactFrame::from_encoded(&step.frame),
                                report: step.report,
                                cumulative_ssim2: cumulative,
                                delta_ssim2: None,
                            });
                            self.lifecycle_run = None;
                            self.route_run = None;
                            self.scrub_stage = 0;
                            self.route_scrub_hop = 0;
                            self.status_message = "Caption baked into chain".to_string();
                            self.sync_view_to_cursor(ctx);
                        }
                        Err(e) => {
                            self.status_message = format!("Caption error: {e}");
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
                    let rebuild_specs = self.pending_chain_rebuild.take();
                    match result {
                        Ok(steps) => {
                            let count = steps.len();
                            if let Some(specs) = rebuild_specs {
                                self.history.clear();
                                let mut step_iter = steps.into_iter();
                                let mut last_compact: Option<CompactFrame> = None;
                                let mut last_report: Option<ForensicReport> =
                                    self.original_report.clone();
                                let mut last_cum: Option<f64> = Some(100.0);

                                for (kind, enabled) in specs {
                                    if enabled {
                                        if let Some(step) = step_iter.next() {
                                            let cumulative =
                                                self.original_img.as_ref().and_then(|orig| {
                                                    compute_ssimulacra2(orig, &step.frame.rgb)
                                                });
                                            let compact = CompactFrame::from_encoded(&step.frame);
                                            last_compact = Some(compact.clone());
                                            last_report = Some(step.report.clone());
                                            last_cum = cumulative.or(step.report.ssimulacra2);
                                            self.history.push(HistoryOp {
                                                label: step.label,
                                                kind: step.kind,
                                                enabled: true,
                                                output: compact,
                                                report: step.report,
                                                cumulative_ssim2: cumulative,
                                                delta_ssim2: None,
                                            });
                                        }
                                    } else {
                                        let fallback_compact = last_compact.clone().or_else(|| {
                                            self.original_img
                                                .as_ref()
                                                .and_then(|img| roundtrip_png(img).ok())
                                                .map(|f| CompactFrame::from_encoded(&f))
                                        });
                                        if let (Some(compact), Some(report)) =
                                            (fallback_compact, last_report.clone())
                                        {
                                            self.history.push(HistoryOp {
                                                label: kind.display_label(),
                                                kind,
                                                enabled: false,
                                                output: compact,
                                                report,
                                                cumulative_ssim2: last_cum,
                                                delta_ssim2: Some(0.0),
                                            });
                                        }
                                    }
                                }
                                self.status_message = format!(
                                    "Chain rebuilt ({count} active steps · {}ms)",
                                    self.live_elapsed_ms
                                );
                            } else {
                                for step in steps {
                                    let cumulative = if self.history.cursor() >= 1 {
                                        self.original_img.as_ref().and_then(|orig| {
                                            compute_ssimulacra2(orig, &step.frame.rgb)
                                        })
                                    } else {
                                        None
                                    };
                                    self.history.push(HistoryOp {
                                        label: step.label,
                                        kind: step.kind,
                                        enabled: true,
                                        output: CompactFrame::from_encoded(&step.frame),
                                        report: step.report,
                                        cumulative_ssim2: cumulative,
                                        delta_ssim2: None,
                                    });
                                }
                                self.status_message = format!(
                                    "Chain complete ({count} steps · {}ms)",
                                    self.live_elapsed_ms
                                );
                            }
                            self.lifecycle_run = None;
                            self.route_run = None;
                            self.scrub_stage = 0;
                            self.route_scrub_hop = 0;
                            self.sync_view_to_cursor(ctx);
                        }
                        Err(e) => {
                            self.status_message = if e.contains("cancelled") {
                                "Chain cancelled — reverted to previous step".to_string()
                            } else {
                                format!("Chain error: {}", e)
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
                self.live_elapsed_ms = preview.elapsed_ms;
                self.progress = Some((preview.current, preview.total, preview.label));
                let disp = self.display_rgb(preview.rgb.as_ref());
                self.processed_tex = Some(rgb_to_texture(
                    ctx,
                    "processed",
                    &disp,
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

        let (flash_original, loupe_active, alt_held) = if ctx.wants_keyboard_input() {
            (false, false, false)
        } else {
            ctx.input(|i| {
                (
                    i.key_down(egui::Key::Backslash),
                    i.key_down(egui::Key::L),
                    i.modifiers.alt,
                )
            })
        };

        let dropped_files: Vec<egui::DroppedFile> = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(first) = dropped_files.into_iter().next() {
            if let Some(path) = first.path {
                self.load_image_from_path(ctx, path);
            } else if let Some(bytes) = first.bytes {
                let name = if first.name.is_empty() {
                    "dropped_image".to_string()
                } else {
                    first.name
                };
                match decode_image_bytes(&bytes) {
                    Ok(img) => {
                        let label = format!("Loaded {} ({}×{})", name, img.width(), img.height());
                        self.set_loaded_image(ctx, img, bytes.to_vec(), Some(name), label);
                    }
                    Err(e) => {
                        self.status_message = format!("Drop decode failed: {e:#}");
                    }
                }
            }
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
        } else {
            "Run a Lifecycle or Route to export a stage bundle"
        };
        let can_undo = !self.busy && (self.history.can_undo() || !self.session_undo.is_empty());
        let can_redo = !self.busy && (self.history.can_redo() || !self.session_redo.is_empty());
        let inspector_open = self.show_inspector;
        let hints_on = self.hints_enabled;

        let file_meta = self.original_report.as_ref().map(|r| {
            let name = self.loaded_file_name.as_deref().unwrap_or("image");
            format!("{} · {}×{}", name, r.width, r.height)
        });

        // ── TOP BAR ────────────────────────────────────────────────────────
        let top_action = egui::TopBottomPanel::top("top_bar")
            .exact_height(TOP_BAR_H)
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                let inner = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(14, 0))
                    .show(ui, |ui| {
                        let (left_action, right_action) =
                            egui::Sides::new().height(TOP_BAR_H).show(
                                ui,
                                |ui| {
                                    let mut action = TopAction::None;
                                    if let Some(logo) = &self.brand_logo_tex {
                                        let sz = logo.size_vec2();
                                        let h = 20.0_f32;
                                        let w = if sz.y > 0.0 { h * (sz.x / sz.y) } else { 75.0 };
                                        ui.add(egui::Image::new((logo.id(), egui::vec2(w, h))));
                                    } else {
                                        ui.label(
                                            egui::RichText::new("crust")
                                                .size(theme::WORDMARK_FS)
                                                .family(theme::bold_family())
                                                .color(TEXT),
                                        );
                                    }
                                    ui.add_space(6.0);
                                    if compact_top {
                                        ui.menu_button("File", |ui| {
                                            if ui.button("Open Image…").clicked() {
                                                ui.close_menu();
                                                action = TopAction::Open;
                                            }
                                            if ui.button("Paste Image / DNA").clicked() {
                                                ui.close_menu();
                                                action = TopAction::Paste;
                                            }
                                            if ui.button("Sample Chart").clicked() {
                                                ui.close_menu();
                                                action = TopAction::LoadSample;
                                            }
                                        });
                                    } else {
                                        if ui
                                            .button("Open")
                                            .on_hover_text("Open an image file from disk")
                                            .clicked()
                                        {
                                            action = TopAction::Open;
                                        }
                                        if ui
                                            .button("Paste")
                                            .on_hover_text(
                                                "Paste image, file path, or CRUST2 DNA from clipboard (Ctrl/Cmd+V)",
                                            )
                                            .clicked()
                                        {
                                            action = TopAction::Paste;
                                        }
                                        if ui
                                            .button("Sample")
                                            .on_hover_text(
                                                "Load built-in 800×600 darkroom test chart (Undo restores previous image)",
                                            )
                                            .clicked()
                                        {
                                            action = TopAction::LoadSample;
                                        }
                                    }
                                    theme::vsep(ui, 18.0);
                                    if theme::undo_icon_button(ui, can_undo)
                                        .on_hover_text("Undo step or restore previous image (Ctrl/Cmd+Z)")
                                        .clicked()
                                    {
                                        action = TopAction::Undo;
                                    }
                                    if theme::redo_icon_button(ui, can_redo)
                                        .on_hover_text("Redo step or restore next image (Ctrl/Cmd+Shift+Z)")
                                        .clicked()
                                    {
                                        action = TopAction::Redo;
                                    }
                                    let can_clear = self.original_img.is_some() && !self.busy;
                                    if theme::trash_icon_button(ui, can_clear)
                                        .on_hover_text("Clear loaded image (Undo restores it)")
                                        .clicked()
                                    {
                                        action = TopAction::Clear;
                                    }
                                    if let Some(meta) = &file_meta {
                                        if !compact_top {
                                            ui.add_space(6.0);
                                            ui.label(
                                                egui::RichText::new(meta)
                                                    .size(FS_SM)
                                                    .color(TEXT_DIM),
                                            );
                                        }
                                    }
                                    if self.detected_dna.is_some() && !self.busy {
                                        ui.add_space(4.0);
                                        if theme::decay_toggle(ui, true, "Load DNA")
                                            .on_hover_text(
                                                "Restore embedded CRUST2 chain recipe found in this image",
                                            )
                                            .clicked()
                                        {
                                            action = TopAction::LoadDetectedDna;
                                        }
                                    }
                                    action
                                },
                                |ui| {
                                    let mut action = TopAction::None;
                                    if theme::tab_toggle(ui, inspector_open, "Inspector")
                                        .on_hover_text("Toggle Forensic Inspector (I)")
                                        .clicked()
                                    {
                                        action = TopAction::ToggleInspector;
                                    }
                                    if theme::tab_toggle(ui, self.show_shortcuts, "?")
                                        .on_hover_text("Keyboard shortcuts (?)")
                                        .clicked()
                                    {
                                        action = TopAction::ToggleShortcuts;
                                    }
                                    if theme::info_icon_toggle(ui, hints_on)
                                        .on_hover_text(
                                            "Toggle Hover-Hints (shows (i) badges on every hoverable control & metric)",
                                        )
                                        .clicked()
                                    {
                                        action = TopAction::ToggleHints;
                                    }
                                    theme::vsep(ui, 18.0);
                                    let export_menu = ui.menu_button("Export   ", |ui| {
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Export Forensic Proof PNG…"),
                                            )
                                            .on_hover_text(
                                                "Side-by-side Original | Processed proof sheet with SSIM2 & DNA footer",
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportProofPng;
                                        }
                                        let can_chain_bundle =
                                            !self.busy && self.history.cursor() > 0;
                                        if ui
                                            .add_enabled(
                                                can_chain_bundle,
                                                egui::Button::new("Copy DNA Code (CRUST2-…)"),
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::CopyDna;
                                        }
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Export Split-Wipe GIF…"),
                                            )
                                            .on_hover_text(
                                                "2-second looping horizontal Before -> After reveal wipe GIF",
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportSplitWipeGif;
                                        }
                                        ui.separator();
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Byte-Sniper: Discord (<= 8 MB)"),
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ByteSniper(8192);
                                        }
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Byte-Sniper: Carrier MMS (<= 300 KB)"),
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ByteSniper(300);
                                        }
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Byte-Sniper: Micro-Crust (<= 20 KB)"),
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ByteSniper(20);
                                        }
                                        ui.separator();
                                        if ui
                                            .add_enabled(
                                                can_export,
                                                egui::Button::new("Export Stage Bundle…"),
                                            )
                                            .on_hover_text(export_tip)
                                            .on_disabled_hover_text(export_tip)
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportBundle;
                                        }
                                        if ui
                                            .add_enabled(
                                                can_chain_bundle,
                                                egui::Button::new("Export Chain Bundle…"),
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
                                                egui::Button::new("Export Diff PNG…"),
                                            )
                                            .on_hover_text("Save amplified pixel difference PNG")
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportDiffPng;
                                        }
                                        if ui
                                            .add_enabled(
                                                can_copy,
                                                egui::Button::new("Export ELA PNG…"),
                                            )
                                            .on_hover_text("Save Error Level Analysis PNG")
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::ExportElaPng;
                                        }
                                        ui.separator();
                                        if ui.button("Reset View (0)").clicked() {
                                            ui.close_menu();
                                            action = TopAction::ResetView;
                                        }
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
                                    let em_rect = export_menu.response.rect;
                                    theme::paint_down_caret(
                                        ui.painter(),
                                        egui::pos2(em_rect.right() - 8.0, em_rect.center().y),
                                        TEXT_DIM,
                                    );
                                    if ui
                                        .add_enabled(can_copy, egui::Button::new("Save"))
                                        .on_hover_text("Save current processed image")
                                        .clicked()
                                    {
                                        action = TopAction::SaveFinal;
                                    }
                                    if ui
                                        .add_enabled(can_copy, egui::Button::new("Copy"))
                                        .on_hover_text("Copy current output (Ctrl/Cmd+C)")
                                        .clicked()
                                    {
                                        action = TopAction::Copy;
                                    }
                                    let has_chain = !self.busy && self.history.cursor() > 0;
                                    let dna_label = if has_chain {
                                        egui::RichText::new("DNA   ").color(DECAY_TEXT)
                                    } else {
                                        egui::RichText::new("DNA   ").color(TEXT_MID)
                                    };
                                    let dna_menu = ui.menu_button(dna_label, |ui| {
                                        if ui
                                            .add_enabled(
                                                has_chain,
                                                egui::Button::new("Copy CRUST2 DNA"),
                                            )
                                            .on_hover_text(
                                                "Copy shareable CRUST2-... recipe code for the active chain",
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::CopyDna;
                                        }
                                        if ui
                                            .add_enabled(
                                                !self.busy,
                                                egui::Button::new("Paste CRUST2 DNA"),
                                            )
                                            .on_hover_text(
                                                "Apply a CRUST2-... recipe code from your clipboard to this image",
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::PasteDna;
                                        }
                                        ui.separator();
                                        if ui
                                            .add_enabled(
                                                !self.busy,
                                                egui::Button::new("Steal Crust from Image…"),
                                            )
                                            .on_hover_text(
                                                "Extract embedded CRUST2 DNA or forensic recipe from any meme",
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = TopAction::StealCrust;
                                        }
                                    });
                                    let dm_rect = dna_menu.response.rect;
                                    theme::paint_down_caret(
                                        ui.painter(),
                                        egui::pos2(dm_rect.right() - 8.0, dm_rect.center().y),
                                        if has_chain { DECAY_TEXT } else { TEXT_DIM },
                                    );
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
            TopAction::LoadSample => self.load_sample_image(ctx),
            TopAction::Undo => self.undo_history(ctx),
            TopAction::Redo => self.redo_history(ctx),
            TopAction::Copy => self.copy_final_to_clipboard(),
            TopAction::SaveFinal => self.save_final(),
            TopAction::ExportProofPng => self.export_forensic_proof_png(),
            TopAction::ExportBundle => self.export_bundle(),
            TopAction::ExportChainBundle => self.export_chain_bundle(),
            TopAction::ExportDiffPng => self.export_diff_png(),
            TopAction::ExportElaPng => self.export_ela_png(),
            TopAction::CopyDna => self.copy_dna_code(),
            TopAction::PasteDna => self.paste_dna_from_clipboard(ctx),
            TopAction::LoadDetectedDna => {
                if let Some(code) = self.detected_dna.clone() {
                    self.load_dna_code(&code, ctx);
                }
            }
            TopAction::StealCrust => self.steal_crust_from_dialog(ctx),
            TopAction::ExportSplitWipeGif => self.export_split_wipe_gif_dialog(),
            TopAction::ByteSniper(kb) => self.export_byte_sniper(kb),
            TopAction::ToggleHints => self.hints_enabled = !self.hints_enabled,
            TopAction::ToggleShortcuts => self.show_shortcuts = !self.show_shortcuts,
            TopAction::ToggleInspector => self.show_inspector = !self.show_inspector,
            TopAction::ResetView => self.canvas.reset_view(),
            TopAction::Clear => self.confirm_clear = true,
        }

        // ── CALM 38px BOTTOM STUDIO BAR ────────────────────────────────────
        let mut view_action = ViewAction::None;
        let mut lifecycle_scrubbed = false;
        let mut route_scrubbed = false;
        let mut chain_scrub_target: Option<usize> = None;
        let probe_text = self.alt_probe_uv.and_then(|uv| self.format_pixel_probe(uv));
        let status_text = short_status(&self.status_message);

        egui::TopBottomPanel::bottom("studio_bottom_bar")
            .exact_height(BOTTOM_BAR_H)
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                let inner = egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(14, 0))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            // Left: View & Inspection toggles
                            let r_split = theme::toggle(ui, self.canvas.split_compare, "Split");
                            if theme::with_hint(
                                r_split,
                                hints_on,
                                "Split Compare (1)",
                                "Drag the hairline divider across the image to compare Before vs After.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::ToggleSplit;
                            }

                            let r_quad = theme::toggle(ui, self.canvas.quad_mode, "Quad");
                            if theme::with_hint(
                                r_quad,
                                hints_on,
                                "2×2 Quad Audition (Q)",
                                "Displays Original, Processed, Diff, and ELA simultaneously in four quadrants.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::ToggleQuad;
                            }

                            let pinned = self.pinned_ref.is_some();
                            let r_pin = theme::decay_toggle(
                                ui,
                                pinned,
                                if pinned { "Pinned A" } else { "Pin A" },
                            );
                            if theme::with_hint(
                                r_pin,
                                hints_on,
                                "Pin Reference A",
                                "Freeze the current processed frame as Reference A so you can Split or Diff two different crust chains against each other.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::TogglePinRef;
                            }

                            if self.canvas.split_compare && self.history.cursor() >= 2 {
                                let is_prev =
                                    matches!(self.compare_target, CompareTarget::Previous);
                                if theme::toggle(ui, is_prev, "vs Prev")
                                    .on_hover_text(
                                        "Toggle baseline between Previous step and Original",
                                    )
                                    .clicked()
                                {
                                    view_action = ViewAction::ToggleCompareTarget;
                                }
                            }

                            let r_peep = theme::toggle(ui, self.canvas.pixel_peep, "Peep");
                            if theme::with_hint(
                                r_peep,
                                hints_on,
                                "Pixel Peep (2)",
                                "Switches canvas sampling to nearest-neighbor so individual pixels stay razor-sharp when zoomed.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::TogglePeep;
                            }

                            let r_grid = theme::toggle(ui, self.canvas.show_dct_grid, "Grid");
                            if theme::with_hint(
                                r_grid,
                                hints_on,
                                "8×8 DCT Grid (3)",
                                "Overlays 8×8 JPEG macroblock boundaries when zoomed in ≥ 150%.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::ToggleGrid;
                            }

                            theme::vsep(ui, 16.0);

                            let r_diff = theme::toggle(
                                ui,
                                self.canvas.inspect_mode == InspectMode::Diff,
                                "Diff",
                            );
                            if theme::with_hint(
                                r_diff,
                                hints_on,
                                "Amplified Diff (4)",
                                "Highlights pixel-level compression residuals multiplied by 4×/8×/16× against the baseline.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::ToggleDiff;
                            }

                            if self.canvas.inspect_mode == InspectMode::Diff {
                                for g in [4u8, 8, 16] {
                                    if theme::decay_toggle(
                                        ui,
                                        (self.diff_gain - g as f32).abs() < 0.5,
                                        &format!("{g}×"),
                                    )
                                    .clicked()
                                    {
                                        view_action = ViewAction::SetDiffGain(g);
                                    }
                                }
                            }

                            let r_ela = theme::toggle(
                                ui,
                                self.canvas.inspect_mode == InspectMode::Ela,
                                "ELA",
                            );
                            if theme::with_hint(
                                r_ela,
                                hints_on,
                                "Error Level Analysis (5)",
                                "Re-encodes at JPEG Q95/Q90/Q75 (15× gain) to expose mismatched compression generations.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::ToggleEla;
                            }

                            if self.canvas.inspect_mode == InspectMode::Ela {
                                for q in [95u8, 90, 75] {
                                    if theme::decay_toggle(
                                        ui,
                                        self.ela_quality == q,
                                        &format!("Q{q}"),
                                    )
                                    .clicked()
                                    {
                                        view_action = ViewAction::SetElaQuality(q);
                                    }
                                }
                            }

                            let r_chan = theme::decay_toggle(
                                ui,
                                self.channel_view != ChannelView::Rgb,
                                self.channel_view.as_str(),
                            );
                            if theme::with_hint(
                                r_chan,
                                hints_on,
                                "Channel Isolation (C)",
                                "Cycles RGB → Y (Luma) → CbCr (Chroma) to expose 4:2:0 color subsampling blocks.",
                            )
                            .clicked()
                            {
                                view_action = ViewAction::CycleChannel;
                            }

                            ui.add_space(10.0);

                            // Center: Opt-in Alt Probe > Live ms-to-ms Streaming > Scrubber > Quiet Status
                            let center_avail = (ui.available_width() - 118.0).max(110.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(center_avail, BOTTOM_BAR_H),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    if let Some(probe) = &probe_text {
                                        ui.label(
                                            egui::RichText::new(probe)
                                                .size(FS_SM)
                                                .family(theme::medium_family())
                                                .color(DECAY_TEXT),
                                        );
                                    } else if self.busy {
                                        if let Some((cur, total, lbl)) = &self.progress {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "LIVE {}/{} · {}ms · {}",
                                                    cur, total, self.live_elapsed_ms, lbl
                                                ))
                                                .size(FS_SM)
                                                .family(theme::medium_family())
                                                .color(DECAY_TEXT),
                                            );
                                        } else {
                                            ui.label(
                                                egui::RichText::new(&status_text)
                                                    .size(FS_SM)
                                                    .color(DECAY_TEXT),
                                            );
                                        }
                                    } else if let Some(run) = &self.lifecycle_run {
                                        let detail = if self.scrub_stage == 0 {
                                            "Original source".to_string()
                                        } else if let Some(s) = run.stages.get(self.scrub_stage - 1)
                                        {
                                            format!(
                                                "{} {} · q{}",
                                                s.date, s.platform, s.effective_quality
                                            )
                                        } else {
                                            String::new()
                                        };
                                        let track_w = (center_avail - 230.0).clamp(80.0, 210.0);
                                        if draw_scrubber(
                                            ui,
                                            "Stage",
                                            &mut self.scrub_stage,
                                            run.stages.len(),
                                            &detail,
                                            track_w,
                                            &mut self.playing_decay,
                                        ) {
                                            lifecycle_scrubbed = true;
                                            self.playing_decay = false;
                                        }
                                    } else if let Some(run) = &self.route_run {
                                        let detail = if self.route_scrub_hop == 0 {
                                            "Original source".to_string()
                                        } else if let Some(h) =
                                            run.hops.get(self.route_scrub_hop - 1)
                                        {
                                            h.label.clone()
                                        } else {
                                            String::new()
                                        };
                                        let track_w = (center_avail - 230.0).clamp(80.0, 210.0);
                                        if draw_scrubber(
                                            ui,
                                            "Hop",
                                            &mut self.route_scrub_hop,
                                            run.hops.len(),
                                            &detail,
                                            track_w,
                                            &mut self.playing_decay,
                                        ) {
                                            route_scrubbed = true;
                                            self.playing_decay = false;
                                        }
                                    } else if !self.history.all().is_empty() {
                                        let max_steps = self.history.all().len();
                                        let mut cur_step = self.history.cursor();
                                        let detail = if cur_step == 0 {
                                            "Original source".to_string()
                                        } else {
                                            self.history
                                                .all()
                                                .get(cur_step - 1)
                                                .map(|op| op.label.clone())
                                                .unwrap_or_default()
                                        };
                                        let track_w = (center_avail - 240.0).clamp(80.0, 220.0);
                                        if draw_scrubber(
                                            ui,
                                            "Timeline",
                                            &mut cur_step,
                                            max_steps,
                                            &detail,
                                            track_w,
                                            &mut self.playing_decay,
                                        ) {
                                            chain_scrub_target = Some(cur_step);
                                            self.playing_decay = false;
                                        }
                                    } else {
                                        ui.label(
                                            egui::RichText::new(&status_text)
                                                .size(FS_SM)
                                                .color(TEXT_DIM),
                                        );
                                    }
                                },
                            );

                            // Right: Zoom controls (- 100% +)
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 3.0;
                                    if ui
                                        .add_sized([22.0, 22.0], egui::Button::new("+"))
                                        .on_hover_text("Zoom in")
                                        .clicked()
                                    {
                                        view_action = ViewAction::ZoomIn;
                                    }
                                    if ui
                                        .add_sized(
                                            [48.0, 22.0],
                                            egui::Button::new(
                                                egui::RichText::new(format!(
                                                    "{:.0}%",
                                                    self.canvas.zoom * 100.0
                                                ))
                                                .size(FS_SM)
                                                .color(TEXT_MID),
                                            ),
                                        )
                                        .on_hover_text("Reset zoom (0)")
                                        .clicked()
                                    {
                                        view_action = ViewAction::ResetZoom;
                                    }
                                    if ui
                                        .add_sized([22.0, 22.0], egui::Button::new("−"))
                                        .on_hover_text("Zoom out")
                                        .clicked()
                                    {
                                        view_action = ViewAction::ZoomOut;
                                    }
                                },
                            );
                        });
                    });
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    inner.response.rect.top() + 0.5,
                    egui::Stroke::new(1.0_f32, LINE),
                );
            });

        if lifecycle_scrubbed {
            self.apply_lifecycle_scrub(ctx);
        }
        if route_scrubbed {
            self.apply_route_scrub(ctx);
        }
        if let Some(target) = chain_scrub_target {
            self.scrub_to_cursor(target, ctx);
        }

        match view_action {
            ViewAction::None => {}
            ViewAction::ToggleSplit => {
                self.canvas.quad_mode = false;
                self.canvas.split_compare = !self.canvas.split_compare;
            }
            ViewAction::ToggleQuad => {
                self.canvas.quad_mode = !self.canvas.quad_mode;
                if self.canvas.quad_mode {
                    self.canvas.split_compare = false;
                }
                self.rebuild_inspect_texture(ctx);
            }
            ViewAction::TogglePinRef => self.toggle_pin_ref(ctx),
            ViewAction::ToggleCompareTarget => {
                self.compare_target = match self.compare_target {
                    CompareTarget::Original => CompareTarget::Previous,
                    CompareTarget::Previous => CompareTarget::Original,
                };
            }
            ViewAction::TogglePeep => self.canvas.pixel_peep = !self.canvas.pixel_peep,
            ViewAction::ToggleGrid => self.canvas.show_dct_grid = !self.canvas.show_dct_grid,
            ViewAction::ToggleDiff => {
                self.canvas.quad_mode = false;
                self.canvas.inspect_mode = if self.canvas.inspect_mode == InspectMode::Diff {
                    InspectMode::Normal
                } else {
                    InspectMode::Diff
                };
                self.rebuild_inspect_texture(ctx);
            }
            ViewAction::ToggleEla => {
                self.canvas.quad_mode = false;
                self.canvas.inspect_mode = if self.canvas.inspect_mode == InspectMode::Ela {
                    InspectMode::Normal
                } else {
                    InspectMode::Ela
                };
                self.rebuild_inspect_texture(ctx);
            }
            ViewAction::CycleChannel => {
                self.channel_view = self.channel_view.next();
                self.refresh_textures(ctx);
            }
            ViewAction::SetDiffGain(g) => {
                self.diff_gain = g as f32;
                self.rebuild_inspect_texture(ctx);
            }
            ViewAction::SetElaQuality(q) => {
                self.ela_quality = q;
                self.rebuild_inspect_texture(ctx);
            }
            ViewAction::ZoomOut => self.canvas.zoom_by(0.8),
            ViewAction::ResetZoom => self.canvas.reset_view(),
            ViewAction::ZoomIn => self.canvas.zoom_by(1.25),
        }

        if self.compare_target != self.last_compare_target {
            self.last_compare_target = self.compare_target;
            self.sync_view_to_cursor(ctx);
        }

        if self.playing_decay && !self.busy {
            if self.last_play_tick.elapsed() >= Duration::from_millis(220) {
                self.last_play_tick = Instant::now();
                if let Some(run) = &self.lifecycle_run {
                    let max_stage = run.stages.len();
                    if max_stage > 0 {
                        self.scrub_stage = (self.scrub_stage + 1) % (max_stage + 1);
                        self.apply_lifecycle_scrub(ctx);
                    } else {
                        self.playing_decay = false;
                    }
                } else if let Some(run) = &self.route_run {
                    let max_hop = run.hops.len();
                    if max_hop > 0 {
                        self.route_scrub_hop = (self.route_scrub_hop + 1) % (max_hop + 1);
                        self.apply_route_scrub(ctx);
                    } else {
                        self.playing_decay = false;
                    }
                } else if !self.history.all().is_empty() {
                    let max_steps = self.history.all().len();
                    let next = (self.history.cursor() + 1) % (max_steps + 1);
                    self.scrub_to_cursor(next, ctx);
                } else {
                    self.playing_decay = false;
                }
            }
            if self.playing_decay {
                ctx.request_repaint_after(Duration::from_millis(60));
            }
        }

        // ── LEFT RAIL (OPERATION + DAW CHAIN) ──────────────────────────────
        let mut sidebar_action = SidebarAction::None;
        egui::SidePanel::left("left_rail")
            .exact_width(rail_width)
            .resizable(false)
            .frame(egui::Frame::new().fill(BG_PANEL))
            .show(ctx, |ui| {
                sidebar_action = draw_left_sidebar(
                    ui,
                    SidebarParams {
                        mode: &mut self.mode,
                        surface: &mut self.surface,
                        seed: &mut self.seed,
                        route_hops: &mut self.route_hops,
                        selected_profile_idx: &mut self.selected_profile_idx,
                        fry_level: &mut self.fry_level,
                        generations: &mut self.generations,
                        target_kb: &mut self.target_kb,
                        #[cfg(feature = "caption")]
                        caption_text: &mut self.caption_text,
                        #[cfg(feature = "caption")]
                        caption_style: &mut self.caption_style,
                        #[cfg(feature = "caption")]
                        caption_font: &mut self.caption_font,
                        #[cfg(feature = "caption")]
                        caption_size: &mut self.caption_size,
                        #[cfg(feature = "caption")]
                        aspect_crop: &mut self.aspect_crop,
                        has_image: self.original_img.is_some(),
                        busy: self.busy,
                        progress: self.progress.as_ref(),
                        history: &self.history,
                        hints_enabled: self.hints_enabled,
                        saved_presets: &self.saved_presets,
                        new_preset_name: &mut self.new_preset_name,
                        dna_input: &mut self.dna_input,
                        wet_mix: &mut self.wet_mix,
                        region_box_active: &mut self.canvas.region_box_active,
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
                    let gens = self.generations.max(1);
                    if gens == 1 && self.target_kb.is_none() {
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
                    } else {
                        let mut ops = Vec::new();
                        for g in 0..gens {
                            ops.push(OpKind::Route {
                                profiles: self.route_hops.clone(),
                                seed: self.seed.wrapping_add(g as u64),
                            });
                        }
                        if let Some(kb) = self.target_kb {
                            ops.push(OpKind::TargetKb {
                                target_kb: kb,
                                progressive: false,
                            });
                        }
                        let (job_id, cancel, preview_slot) = self.begin_job();
                        let count = ops.len();
                        self.progress = Some((0, count, "Streaming generations…".to_string()));
                        self.status_message = format!("Streaming {gens}× route generations…");
                        let _ = self.worker.tx.send(WorkerRequest::RunChain {
                            job_id,
                            cancel,
                            preview_slot,
                            image: img,
                            ops,
                        });
                    }
                }
            }
            SidebarAction::RunFry => {
                if let Some(img) = self.active_input_rgb() {
                    let gens = self.generations.max(1);
                    if gens == 1 && self.target_kb.is_none() {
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
                    } else {
                        let mut ops = Vec::new();
                        for g in 0..gens {
                            ops.push(OpKind::Fry {
                                level: self.fry_level,
                                seed: self.seed.wrapping_add(g as u64),
                            });
                        }
                        if let Some(kb) = self.target_kb {
                            ops.push(OpKind::TargetKb {
                                target_kb: kb,
                                progressive: false,
                            });
                        }
                        let (job_id, cancel, preview_slot) = self.begin_job();
                        let count = ops.len();
                        self.progress = Some((0, count, "Streaming fry generations…".to_string()));
                        self.status_message = format!("Streaming {gens}× deep-fry generations…");
                        let _ = self.worker.tx.send(WorkerRequest::RunChain {
                            job_id,
                            cancel,
                            preview_slot,
                            image: img,
                            ops,
                        });
                    }
                }
            }
            #[cfg(feature = "caption")]
            SidebarAction::RunCaption => {
                if let Some(img) = self.active_input_rgb() {
                    let (job_id, _cancel, _preview_slot) = self.begin_job();
                    self.progress = Some((0, 1, "Baking caption…".to_string()));
                    self.status_message = "Baking meme caption…".to_string();
                    let _ = self.worker.tx.send(WorkerRequest::RunCaption {
                        job_id,
                        image: img,
                        text: self.caption_text.clone(),
                        style: self.caption_style,
                        font: self.caption_font,
                        size: self.caption_size,
                        crop: self.aspect_crop,
                    });
                }
            }
            SidebarAction::Cancel => {
                self.cancel_active_job(ctx);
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
            SidebarAction::CopyDnaCode => self.copy_dna_code(),
            SidebarAction::LoadDnaCode(code) => self.load_dna_code(&code, ctx),
            SidebarAction::JumpTo(target) => {
                self.jump_to_cursor(target, ctx);
            }
            SidebarAction::ToggleBypass(idx) => {
                if !self.busy && self.history.toggle_bypass(idx) {
                    let specs = self.history.chain_specs();
                    self.rebuild_chain_from_specs(
                        specs,
                        "Rebuilding chain after bypass…".to_string(),
                        ctx,
                    );
                }
            }
            SidebarAction::MoveUp(idx) => {
                if !self.busy && self.history.move_up(idx) {
                    let specs = self.history.chain_specs();
                    self.rebuild_chain_from_specs(
                        specs,
                        "Rebuilding reordered chain…".to_string(),
                        ctx,
                    );
                }
            }
            SidebarAction::MoveDown(idx) => {
                if !self.busy && self.history.move_down(idx) {
                    let specs = self.history.chain_specs();
                    self.rebuild_chain_from_specs(
                        specs,
                        "Rebuilding reordered chain…".to_string(),
                        ctx,
                    );
                }
            }
            SidebarAction::RemoveStep(idx) => {
                if !self.busy && self.history.remove(idx) {
                    let specs = self.history.chain_specs();
                    self.rebuild_chain_from_specs(
                        specs,
                        "Rebuilding chain after step removal…".to_string(),
                        ctx,
                    );
                }
            }
            SidebarAction::ApplyPreset(ops) => {
                if !self.busy && !ops.is_empty() {
                    let specs = ops.into_iter().map(|op| (op, true)).collect();
                    self.rebuild_chain_from_specs(specs, "Applying preset chain…".to_string(), ctx);
                }
            }
            SidebarAction::SavePreset(name) => {
                let recipe = self.history.to_chain_recipe();
                if !recipe.ops.is_empty() {
                    self.saved_presets.push(SavedPreset {
                        name: name.clone(),
                        ops: recipe.ops,
                    });
                    self.status_message = format!("Saved preset '{}'", name);
                }
            }
            SidebarAction::RollCrust => {
                self.roll_crust(ctx);
            }
            SidebarAction::StealCrust => {
                self.steal_crust_from_dialog(ctx);
            }
            SidebarAction::None => {}
        }

        // ── RIGHT FORENSIC INSPECTOR ───────────────────────────────────────
        if self.wet_mix != self.last_wet_mix
            || self.canvas.region_box_active != self.last_region_box_active
        {
            self.last_wet_mix = self.wet_mix;
            self.last_region_box_active = self.canvas.region_box_active;
            self.recomposite_active_view(ctx);
        }

        let has_prev_baseline = if self.busy {
            self.history.current().is_some()
        } else {
            self.history.previous().is_some()
        };
        let using_previous =
            matches!(self.compare_target, CompareTarget::Previous) && has_prev_baseline;
        let using_pinned = self.pinned_ref.is_some();
        let baseline_label = if using_pinned {
            "Pinned A"
        } else if using_previous {
            "Previous"
        } else {
            "Original"
        };
        let baseline_report = if let Some((_, _, rep)) = &self.pinned_ref {
            Some(rep)
        } else if using_previous {
            self.compare_report
                .as_ref()
                .or(self.original_report.as_ref())
        } else {
            self.original_report.as_ref()
        };
        let cumulative_ssim2 = if self.busy || self.history.cursor() <= 1 || using_pinned {
            None
        } else {
            self.history.current().and_then(|op| op.cumulative_ssim2)
        };
        let left_tag = if using_pinned {
            "PINNED A"
        } else if using_previous {
            "PREVIOUS"
        } else {
            "ORIGINAL"
        };
        let right_tag = if self.busy {
            "LIVE PREVIEW"
        } else {
            "PROCESSED"
        };

        let mut sparkline_jump: Option<usize> = None;
        let mut dqt_interaction = DqtInteraction::default();
        if self.show_inspector {
            egui::SidePanel::right("inspector")
                .exact_width(INSPECTOR_W)
                .resizable(false)
                .frame(egui::Frame::new().fill(BG_PANEL))
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            let (step, dqt_ev) = draw_right_telemetry(
                                ui,
                                baseline_report,
                                baseline_label,
                                self.current_report.as_ref(),
                                cumulative_ssim2,
                                self.history.cursor() == 0
                                    && !self.busy
                                    && !self.dqt_bias.iter().any(|&b| b > 0.001),
                                &self.history,
                                &mut self.dqt_delta_mode,
                                &mut self.dqt_bias,
                                self.hints_enabled,
                            );
                            if let Some(st) = step {
                                sparkline_jump = Some(st);
                            }
                            dqt_interaction = dqt_ev;
                        });
                    let rect = ui.max_rect();
                    ui.painter().vline(
                        rect.left() + 0.5,
                        rect.y_range(),
                        egui::Stroke::new(1.0_f32, LINE),
                    );
                });
        }
        if let Some(step) = sparkline_jump {
            self.scrub_to_cursor(step, ctx);
        }
        if self.original_img.is_some() && !self.busy {
            if dqt_interaction.finished || (dqt_interaction.changed && !dqt_interaction.dragging) {
                self.dqt_pending_full_eval = false;
                self.recomposite_active_view_inner(ctx, false);
            } else if dqt_interaction.dragging && dqt_interaction.changed {
                self.dqt_pending_full_eval = true;
                if self.last_dqt_preview.elapsed() >= Duration::from_millis(45) {
                    self.last_dqt_preview = Instant::now();
                    self.recomposite_active_view_inner(ctx, true);
                }
            } else if !dqt_interaction.dragging && self.dqt_pending_full_eval {
                self.dqt_pending_full_eval = false;
                self.recomposite_active_view_inner(ctx, false);
            }
        }

        // ── DARKROOM CANVAS STAGE (FULL CENTRAL AREA) ──────────────────────
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG_CANVAS))
            .show(ctx, |ui| {
                let active_right_tex = match self.canvas.inspect_mode {
                    InspectMode::Normal => self.processed_tex.as_ref(),
                    InspectMode::Diff | InspectMode::Ela => {
                        self.inspect_tex.as_ref().or(self.processed_tex.as_ref())
                    }
                };
                let effective_right_tag = if self.busy {
                    right_tag.to_string()
                } else {
                    match self.canvas.inspect_mode {
                        InspectMode::Normal => {
                            if self.channel_view == ChannelView::Rgb {
                                right_tag.to_string()
                            } else {
                                format!("{} · {}", right_tag, self.channel_view.as_str())
                            }
                        }
                        InspectMode::Diff => format!("DIFF {:.0}×", self.diff_gain),
                        InspectMode::Ela => format!("ELA Q{}", self.ela_quality),
                    }
                };
                let left_tex = self
                    .pinned_ref
                    .as_ref()
                    .map(|(_, t, _)| t)
                    .or(self.compare_tex.as_ref())
                    .or(self.original_tex.as_ref());
                let (probe, region_changed) = self.canvas.draw(
                    ui,
                    left_tex,
                    active_right_tex,
                    self.quad_diff_tex.as_ref(),
                    self.quad_ela_tex.as_ref(),
                    left_tag,
                    &effective_right_tag,
                    flash_original,
                    loupe_active,
                    alt_held,
                );
                self.alt_probe_uv = probe;
                if region_changed && !self.busy {
                    self.recomposite_active_view(ctx);
                }
            });

        if self.canvas.pixel_peep != self.last_pixel_peep {
            self.last_pixel_peep = self.canvas.pixel_peep;
            self.refresh_textures(ctx);
        }

        // ── SHORTCUT SHEET MODAL (?) ───────────────────────────────────────
        if self.show_shortcuts {
            let modal = egui::Modal::new(egui::Id::new("shortcuts_modal")).show(ctx, |ui| {
                ui.set_min_width(360.0);
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
                        theme::section_label(ui, None, "Keyboard Shortcuts");
                        ui.add_space(10.0);
                        let rows = [
                            ("1 / Q", "Toggle Split Compare / 2×2 Quad Audition"),
                            ("2 / 3", "Toggle Pixel Peep / 8×8 DCT Grid"),
                            ("4 / 5", "Toggle Amplified Diff / ELA"),
                            ("C", "Cycle Channel Isolation (RGB / Y / CbCr)"),
                            ("0", "Reset zoom & pan"),
                            ("Hold \\", "Flash Original full-frame"),
                            ("Hold L", "4× Forensic Loupe + 8×8 grid"),
                            ("Hold Alt", "Opt-in Pixel Probe in bottom bar"),
                            ("Space", "Play / Pause live decay scrubber"),
                            ("← / →", "Scrub Lifecycle stages or Route hops"),
                            ("I", "Toggle Forensic Inspector"),
                            ("Ctrl/Cmd + Z / Shift+Z", "Undo / Redo chain step"),
                            ("Ctrl/Cmd + V / C", "Paste image / Copy output"),
                            ("?", "Show or hide this shortcut sheet"),
                        ];
                        for (key, desc) in rows {
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [136.0, 20.0],
                                    egui::Label::new(
                                        egui::RichText::new(key)
                                            .size(FS_SM)
                                            .family(theme::medium_family())
                                            .color(TEXT),
                                    ),
                                );
                                ui.label(egui::RichText::new(desc).size(FS_SM).color(TEXT_MID));
                            });
                        }
                        ui.add_space(12.0);
                        if ui.button("Close (Esc)").clicked() {
                            self.show_shortcuts = false;
                        }
                    });
            });
            if modal.should_close() {
                self.show_shortcuts = false;
            }
        }

        // ── CLEAR IMAGE MODAL ──────────────────────────────────────────────
        if self.confirm_clear {
            let modal = egui::Modal::new(egui::Id::new("clear_image_modal")).show(ctx, |ui| {
                ui.set_min_width(320.0);
                egui::Frame::new()
                    .inner_margin(egui::Margin::same(16))
                    .show(ui, |ui| {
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
            });
            if modal.should_close() {
                self.confirm_clear = false;
            }
        }

        // ── HEADLESS UI SCREENSHOT HOOKS (PRESERVED) ───────────────────────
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
    // winit 0.30 has no native Wayland file drag-and-drop. Prefer XWayland when
    // it is available so Nautilus drops work; CRUST_WAYLAND=1 keeps native Wayland.
    #[cfg(target_os = "linux")]
    {
        let has_x11 = std::env::var_os("DISPLAY")
            .map(|value| !value.is_empty())
            .unwrap_or(false);
        let wayland_opt_in = env_flag("CRUST_WAYLAND").unwrap_or(false);
        if has_x11 && !wayland_opt_in && std::env::var_os("WAYLAND_DISPLAY").is_some() {
            std::env::remove_var("WAYLAND_DISPLAY");
            eprintln!(
                "crust: using XWayland for file drag-and-drop (set CRUST_WAYLAND=1 for native Wayland)"
            );
        }
    }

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
            .with_title(format!(
                "crust v{} — Swiss Darkroom Compression Studio",
                env!("CARGO_PKG_VERSION")
            )),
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

fn parse_clipboard_file_path(text: &str) -> Option<PathBuf> {
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line == "copy" || line == "cut" {
            continue;
        }
        let candidate = if let Some(rest) = line.strip_prefix("file://") {
            let path_part = rest.strip_prefix("localhost").unwrap_or(rest);
            percent_decode_path(path_part)
        } else {
            line.to_string()
        };
        let pb = PathBuf::from(&candidate);
        if pb.is_file() {
            return Some(pb);
        }
    }
    None
}

fn percent_decode_path(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            ) {
                out.push(((h << 4) | l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crust_core::CodecFormat;

    fn dummy_snapshot(name: &str, ops: usize) -> SessionSnapshot {
        let img = RgbImage::from_pixel(4, 4, image::Rgb([12, 34, 56]));
        let report = analyze_image(&[], &img);
        let mut history = OpStack::default();
        for i in 0..ops {
            let frame = EncodedFrame {
                rgb: img.clone(),
                bytes: vec![0xff, 0xd8, 0xff, 0xd9],
                format: CodecFormat::Jpeg,
                quality: 80,
                progressive: false,
            };
            history.push(HistoryOp {
                label: format!("Step {}", i + 1),
                kind: OpKind::Fry {
                    level: FryLevel::Classic,
                    seed: i as u64,
                },
                enabled: true,
                output: CompactFrame::from_encoded(&frame),
                report: report.clone(),
                cumulative_ssim2: None,
                delta_ssim2: None,
            });
        }
        SessionSnapshot {
            original_img: img,
            original_report: report,
            loaded_file_name: Some(name.to_string()),
            history,
            lifecycle_run: None,
            scrub_stage: 0,
            route_run: None,
            route_scrub_hop: 0,
            wet_mix: 100,
            dqt_bias: [0.0; 64],
            region_box_active: false,
            region_rect: [0.2, 0.2, 0.8, 0.8],
            detected_dna: None,
        }
    }

    #[test]
    fn session_snapshot_stack_caps_and_preserves_chain() {
        let mut undo: Vec<SessionSnapshot> = Vec::new();
        for i in 0..(MAX_SESSION_HISTORY + 3) {
            CrustApp::push_session_snapshot(&mut undo, dummy_snapshot(&format!("img_{i}.png"), i));
        }
        assert_eq!(undo.len(), MAX_SESSION_HISTORY);
        let latest = undo.pop().unwrap();
        assert_eq!(
            latest.loaded_file_name.as_deref(),
            Some(format!("img_{}.png", MAX_SESSION_HISTORY + 2).as_str())
        );
        assert_eq!(latest.history.cursor(), MAX_SESSION_HISTORY + 2);
        assert!(latest.history.can_undo());
    }
}
