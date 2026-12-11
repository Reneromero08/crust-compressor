use crust_core::{all_profiles, ForensicReport, FryLevel, LifecycleRun, RouteRun, Surface};
use egui::{Color32, RichText, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Lifecycle,
    CustomRoute,
    DeepFry,
}

pub enum SidebarAction {
    None,
    RunLifecycle,
    RunRoute,
    RunFry,
    Cancel,
    LifecycleScrubChanged,
    RouteScrubChanged,
    SaveRoutePreset,
    LoadRoutePreset,
}

pub struct SidebarParams<'a> {
    pub mode: &'a mut AppMode,
    pub surface: &'a mut Surface,
    pub seed: &'a mut u64,
    pub route_hops: &'a mut Vec<String>,
    pub selected_profile_idx: &'a mut usize,
    pub fry_level: &'a mut FryLevel,
    pub lifecycle_run: Option<&'a LifecycleRun>,
    pub scrub_stage: &'a mut usize,
    pub route_run: Option<&'a RouteRun>,
    pub route_scrub_hop: &'a mut usize,
    pub has_image: bool,
    pub busy: bool,
    pub progress: Option<&'a (usize, usize, String)>,
}

pub fn draw_left_sidebar(ui: &mut Ui, p: SidebarParams<'_>) -> SidebarAction {
    let mut action = SidebarAction::None;

    ui.heading("Pipeline Mode");
    ui.horizontal(|ui| {
        ui.selectable_value(p.mode, AppMode::Lifecycle, "Lifecycle");
        ui.selectable_value(p.mode, AppMode::CustomRoute, "Route");
        ui.selectable_value(p.mode, AppMode::DeepFry, "Deep-Fry");
    });
    ui.separator();

    match *p.mode {
        AppMode::Lifecycle => {
            ui.label(RichText::new("Surface").strong());
            ui.radio_value(p.surface, Surface::Natural, "Natural (420px cache)");
            ui.radio_value(p.surface, Surface::Medium, "Medium (700px q35)");

            ui.add_space(8.0);
            draw_seed_control(ui, p.seed);

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let btn = ui.add_enabled(p.has_image && !p.busy, egui::Button::new("Run Pipeline"));
                if btn.clicked() {
                    action = SidebarAction::RunLifecycle;
                }
                if p.busy {
                    ui.spinner();
                    if ui.button("Cancel").clicked() {
                        action = SidebarAction::Cancel;
                    }
                }
            });
            draw_progress_bar(ui, p.busy, p.progress);

            if let Some(run) = p.lifecycle_run {
                ui.add_space(12.0);
                ui.separator();
                ui.label(RichText::new("Timeline Scrubber (← / →)").strong());
                let max_stage = run.stages.len();
                let resp = ui.add(egui::Slider::new(p.scrub_stage, 0..=max_stage).text("Stage"));
                if resp.changed() {
                    action = SidebarAction::LifecycleScrubChanged;
                }

                if *p.scrub_stage == 0 {
                    ui.label(
                        RichText::new("00 • Original Source")
                            .small()
                            .color(Color32::LIGHT_GRAY),
                    );
                } else if let Some(st) = run.stages.get(*p.scrub_stage - 1) {
                    ui.label(
                        RichText::new(format!("{:02} • {} — {}", st.index, st.date, st.platform))
                            .strong(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{}×{} • q{} ({})",
                            st.report.width,
                            st.report.height,
                            st.effective_quality,
                            if st.progressive {
                                "progressive"
                            } else {
                                "baseline"
                            }
                        ))
                        .small()
                        .color(Color32::LIGHT_GRAY),
                    );
                }
            }
        }
        AppMode::CustomRoute => {
            let profiles = all_profiles();
            if *p.selected_profile_idx >= profiles.len() {
                *p.selected_profile_idx = 0;
            }
            ui.label(RichText::new("Add Platform Hop").strong());
            egui::ComboBox::from_id_salt("profile_picker")
                .width(248.0)
                .selected_text(&profiles[*p.selected_profile_idx].label)
                .show_ui(ui, |ui| {
                    for (idx, prof) in profiles.iter().enumerate() {
                        ui.selectable_value(p.selected_profile_idx, idx, &prof.label);
                    }
                });
            ui.horizontal(|ui| {
                if ui.button("+ Add Hop").clicked() {
                    p.route_hops
                        .push(profiles[*p.selected_profile_idx].id.clone());
                }
                if ui.button("Save JSON…").clicked() {
                    action = SidebarAction::SaveRoutePreset;
                }
                if ui.button("Load JSON…").clicked() {
                    action = SidebarAction::LoadRoutePreset;
                }
            });

            ui.add_space(8.0);
            ui.label(RichText::new("Active Route").strong());
            let mut move_up = None;
            let mut move_down = None;
            let mut remove_idx = None;

            egui::ScrollArea::vertical()
                .max_height(190.0)
                .show(ui, |ui| {
                    if p.route_hops.is_empty() {
                        ui.label(RichText::new("No hops added yet.").weak());
                    }
                    for (i, hop_id) in p.route_hops.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(format!("{}. {}", i + 1, hop_id));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.small_button("×").clicked() {
                                        remove_idx = Some(i);
                                    }
                                    if i + 1 < p.route_hops.len() && ui.small_button("↓").clicked()
                                    {
                                        move_down = Some(i);
                                    }
                                    if i > 0 && ui.small_button("↑").clicked() {
                                        move_up = Some(i);
                                    }
                                },
                            );
                        });
                    }
                });

            if let Some(i) = move_up {
                p.route_hops.swap(i - 1, i);
            }
            if let Some(i) = move_down {
                p.route_hops.swap(i, i + 1);
            }
            if let Some(i) = remove_idx {
                p.route_hops.remove(i);
            }

            ui.add_space(8.0);
            draw_seed_control(ui, p.seed);

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let can_run = p.has_image && !p.busy && !p.route_hops.is_empty();
                if ui
                    .add_enabled(can_run, egui::Button::new("Run Route"))
                    .clicked()
                {
                    action = SidebarAction::RunRoute;
                }
                if p.busy {
                    ui.spinner();
                    if ui.button("Cancel").clicked() {
                        action = SidebarAction::Cancel;
                    }
                }
            });
            draw_progress_bar(ui, p.busy, p.progress);

            if let Some(run) = p.route_run {
                ui.add_space(12.0);
                ui.separator();
                ui.label(RichText::new("Route Hop Scrubber (← / →)").strong());
                let max_hop = run.hops.len();
                let resp = ui.add(egui::Slider::new(p.route_scrub_hop, 0..=max_hop).text("Hop"));
                if resp.changed() {
                    action = SidebarAction::RouteScrubChanged;
                }

                if *p.route_scrub_hop == 0 {
                    ui.label(
                        RichText::new("00 • Original Source")
                            .small()
                            .color(Color32::LIGHT_GRAY),
                    );
                } else if let Some(hop) = run.hops.get(*p.route_scrub_hop - 1) {
                    ui.label(
                        RichText::new(format!("{:02} • {}", hop.hop_index, hop.label)).strong(),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{}×{} • {} q{}",
                            hop.report.width,
                            hop.report.height,
                            hop.frame.format.extension().to_uppercase(),
                            hop.frame.quality
                        ))
                        .small()
                        .color(Color32::LIGHT_GRAY),
                    );
                }
            }
        }
        AppMode::DeepFry => {
            ui.label(RichText::new("Deep-Fry Preset").strong());
            ui.radio_value(p.fry_level, FryLevel::Classic, "Classic (1080px Nearest)");
            ui.radio_value(
                p.fry_level,
                FryLevel::DeepFried,
                "Deep-Fried (1000px + Noise)",
            );
            ui.radio_value(p.fry_level, FryLevel::LowRes, "Low-Res (900px q20)");

            ui.add_space(8.0);
            draw_seed_control(ui, p.seed);

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(p.has_image && !p.busy, egui::Button::new("Fry Image"))
                    .clicked()
                {
                    action = SidebarAction::RunFry;
                }
                if p.busy {
                    ui.spinner();
                    if ui.button("Cancel").clicked() {
                        action = SidebarAction::Cancel;
                    }
                }
            });
            draw_progress_bar(ui, p.busy, p.progress);
        }
    }

    action
}

fn draw_progress_bar(ui: &mut Ui, busy: bool, progress: Option<&(usize, usize, String)>) {
    if !busy {
        return;
    }
    if let Some((cur, total, label)) = progress {
        let frac = (*cur as f32 / (*total).max(1) as f32).clamp(0.0, 1.0);
        ui.add_space(4.0);
        ui.add(
            egui::ProgressBar::new(frac)
                .text(format!("{}/{} • {}", cur, total, label))
                .animate(true),
        );
    }
}

fn draw_seed_control(ui: &mut Ui, seed: &mut u64) {
    ui.label(RichText::new("Deterministic Seed").strong());
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(seed).speed(1));
        if ui.button("Randomize").clicked() {
            *seed = rand::random::<u32>() as u64;
        }
    });
}

pub fn draw_right_telemetry(
    ui: &mut Ui,
    baseline: Option<&ForensicReport>,
    baseline_label: &str,
    current: Option<&ForensicReport>,
    ssim_label: &str,
    cumulative_ssim2: Option<f64>,
) {
    ui.heading("Forensic Telemetry");
    ui.separator();

    let Some(orig) = baseline else {
        ui.label(RichText::new("Load an image to inspect live metrics.").weak());
        return;
    };
    let cur = current.unwrap_or(orig);

    egui::Grid::new("telemetry_grid")
        .num_columns(3)
        .striped(true)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Metric").strong());
            ui.label(RichText::new(baseline_label).strong());
            ui.label(RichText::new("Current").strong());
            ui.end_row();

            ui.label("Dims");
            ui.label(format!("{}×{}", orig.width, orig.height));
            ui.label(format!("{}×{}", cur.width, cur.height));
            ui.end_row();

            ui.label("Size");
            ui.label(format!("{:.1} KB", orig.file_bytes as f64 / 1024.0));
            ui.label(format!("{:.1} KB", cur.file_bytes as f64 / 1024.0));
            ui.end_row();

            ui.label("bpp");
            ui.label(format!("{:.2}", orig.bpp));
            ui.label(format!("{:.2}", cur.bpp));
            ui.end_row();

            ui.label("B/px");
            ui.label(format!("{:.2}", orig.bytes_per_px));
            ui.label(format!("{:.2}", cur.bytes_per_px));
            ui.end_row();

            ui.label("qY / qC");
            ui.label(fmt_qf(orig));
            ui.label(fmt_qf(cur));
            ui.end_row();

            ui.label("Scan");
            ui.label(fmt_scan(orig));
            ui.label(fmt_scan(cur));
            ui.end_row();

            ui.label("Sharpness");
            ui.label(format!("{:.1}", orig.laplacian_sharpness));
            ui.label(format!("{:.1}", cur.laplacian_sharpness));
            ui.end_row();

            ui.label("Block (8px)");
            ui.label(format!("{:.2}", orig.blockiness));
            let blk_color = if cur.blockiness >= 1.35 {
                Color32::from_rgb(255, 190, 90)
            } else {
                ui.visuals().text_color()
            };
            ui.label(RichText::new(format!("{:.2}", cur.blockiness)).color(blk_color));
            ui.end_row();

            ui.label("Peak Block");
            ui.label(format!(
                "{:.2}@{}p",
                orig.peak_blockiness, orig.peak_block_period
            ));
            let peak_color = if cur.peak_blockiness >= 1.35 {
                Color32::from_rgb(255, 190, 90)
            } else {
                ui.visuals().text_color()
            };
            ui.label(
                RichText::new(format!(
                    "{:.2}@{}p",
                    cur.peak_blockiness, cur.peak_block_period
                ))
                .color(peak_color),
            );
            ui.end_row();

            ui.label(ssim_label);
            ui.label("100.0");
            let ssim_text = cur
                .ssimulacra2
                .map(|v| format!("{:.1}", v))
                .unwrap_or_else(|| "-".to_string());
            let ssim_color = match cur.ssimulacra2 {
                Some(v) if v < 40.0 => Color32::from_rgb(255, 115, 115),
                Some(v) if v < 70.0 => Color32::from_rgb(255, 195, 90),
                _ => ui.visuals().text_color(),
            };
            ui.label(RichText::new(ssim_text).color(ssim_color));
            ui.end_row();

            if let Some(cum) = cumulative_ssim2 {
                ui.label("SSIM2 (vs Base)");
                ui.label("—");
                let color = if cum < 40.0 {
                    Color32::from_rgb(255, 115, 115)
                } else if cum < 70.0 {
                    Color32::from_rgb(255, 195, 90)
                } else {
                    ui.visuals().text_color()
                };
                ui.label(RichText::new(format!("{:.1}", cum)).color(color));
                ui.end_row();
            }
        });

    ui.add_space(10.0);
    ui.separator();
    ui.label(RichText::new("Encoder Fingerprint").strong());
    ui.label(
        RichText::new(format!(
            "Orig: {}",
            orig.encoder_fingerprint.as_deref().unwrap_or("Unknown")
        ))
        .small()
        .color(Color32::LIGHT_GRAY),
    );
    ui.label(
        RichText::new(format!(
            "Curr: {}",
            cur.encoder_fingerprint.as_deref().unwrap_or("Unknown")
        ))
        .small()
        .color(Color32::LIGHT_GRAY),
    );
}

fn fmt_qf(r: &ForensicReport) -> String {
    match (r.q_luma, r.q_chroma) {
        (Some(y), Some(c)) => format!("{}/{}", y, c),
        (Some(y), None) => format!("{}/-", y),
        _ => "-".to_string(),
    }
}

fn fmt_scan(r: &ForensicReport) -> &'static str {
    match r.progressive {
        Some(true) => "prog",
        Some(false) => "base",
        None => "-",
    }
}
