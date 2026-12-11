use crust_core::{all_profiles, ForensicReport, FryLevel, LifecycleRun, RouteRun, Surface};
use egui::{
    Align2, Color32, FontFamily, FontId, Frame, Label, Margin, Rect, Response, RichText, Sense,
    Stroke, StrokeKind, Ui, Vec2,
};

use crate::history::OpStack;
use crate::theme;
use crate::theme::{ACCENT, BG_CONTROL, BG_PANEL, DANGER, FS, LINE, TEXT, TEXT_DIM, TEXT_OFF};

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
    SaveChainRecipe,
    LoadChainRecipe,
    JumpTo(usize),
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
    pub history: &'a OpStack,
}

pub fn draw_left_sidebar(ui: &mut Ui, p: SidebarParams<'_>) -> SidebarAction {
    let SidebarParams {
        mode,
        surface,
        seed,
        route_hops,
        selected_profile_idx,
        fry_level,
        lifecycle_run,
        scrub_stage,
        route_run,
        route_scrub_hop,
        has_image,
        busy,
        progress,
        history,
    } = p;

    let mut action = SidebarAction::None;
    let mode_now = *mode;
    let can_apply =
        has_image && !busy && (!matches!(mode_now, AppMode::CustomRoute) || !route_hops.is_empty());

    // The single primary action is pinned to the bottom of the rail.
    let footer = egui::TopBottomPanel::bottom("operation_footer")
        .exact_height(theme::FOOTER_H)
        .frame(
            Frame::new()
                .fill(BG_PANEL)
                .inner_margin(Margin::symmetric(16, 6)),
        )
        .show_inside(ui, |ui| {
            if busy {
                let frac = progress
                    .map(|(cur, total, _)| (*cur as f32 / (*total).max(1) as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 4.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, LINE);
                painter.rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height())),
                    0.0,
                    ACCENT,
                );
                if ui
                    .add_sized([ui.available_width(), 36.0], theme::danger_button("Cancel"))
                    .clicked()
                {
                    action = SidebarAction::Cancel;
                }
            } else {
                ui.add_space(2.0);
                let label = match mode_now {
                    AppMode::Lifecycle => "Apply Lifecycle",
                    AppMode::CustomRoute => "Apply Route",
                    AppMode::DeepFry => "Apply Deep-Fry",
                };
                let response = ui.add_sized(
                    [ui.available_width(), 36.0],
                    theme::accent_button(label, can_apply),
                );
                if can_apply && response.clicked() {
                    action = match mode_now {
                        AppMode::Lifecycle => SidebarAction::RunLifecycle,
                        AppMode::CustomRoute => SidebarAction::RunRoute,
                        AppMode::DeepFry => SidebarAction::RunFry,
                    };
                }
            }
        });
    ui.painter().hline(
        footer.response.rect.x_range(),
        footer.response.rect.top() + 0.5,
        Stroke::new(1.0_f32, LINE),
    );

    egui::CentralPanel::default()
        .frame(Frame::new().fill(BG_PANEL).inner_margin(Margin::same(16)))
        .show_inside(ui, |ui| {
            let inner_w = ui.available_width();
            egui::ScrollArea::vertical()
                .id_salt("left_rail_body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    mode_selector(ui, mode);
                    ui.add_space(8.0);

                    match *mode {
                        AppMode::Lifecycle => {
                            ui.label(theme::dim("Surface"));
                            ui.radio_value(surface, Surface::Natural, "Natural (420px cache)");
                            ui.radio_value(surface, Surface::Medium, "Medium (700px q35)");

                            if let Some(run) = lifecycle_run {
                                ui.add_space(8.0);
                                let max_stage = run.stages.len();
                                if scrubber(ui, "Stage", scrub_stage, max_stage) {
                                    action = SidebarAction::LifecycleScrubChanged;
                                }
                                if *scrub_stage == 0 {
                                    ui.label(theme::dim("00 · Original source"));
                                } else if let Some(stage) = run.stages.get(*scrub_stage - 1) {
                                    ui.label(theme::dim(format!(
                                        "{:02} · {} — {}",
                                        stage.index, stage.date, stage.platform
                                    )));
                                    ui.label(theme::dim(format!(
                                        "{}×{} · q{} ({})",
                                        stage.report.width,
                                        stage.report.height,
                                        stage.effective_quality,
                                        if stage.progressive {
                                            "progressive"
                                        } else {
                                            "baseline"
                                        }
                                    )));
                                }
                            }
                        }
                        AppMode::CustomRoute => {
                            let profiles = all_profiles();
                            if *selected_profile_idx >= profiles.len() {
                                *selected_profile_idx = 0;
                            }
                            ui.label(theme::dim("Platform"));
                            egui::ComboBox::from_id_salt("profile_picker")
                                .width(ui.available_width())
                                .selected_text(profiles[*selected_profile_idx].label.clone())
                                .show_ui(ui, |ui| {
                                    for (idx, prof) in profiles.iter().enumerate() {
                                        ui.selectable_value(selected_profile_idx, idx, &prof.label);
                                    }
                                });
                            if ui
                                .add_sized(
                                    [ui.available_width(), 24.0],
                                    egui::Button::new("Add Hop"),
                                )
                                .clicked()
                            {
                                route_hops.push(profiles[*selected_profile_idx].id.clone());
                            }
                            ui.horizontal(|ui| {
                                let half = (ui.available_width() - 8.0) / 2.0;
                                if ui
                                    .add_sized([half, 24.0], egui::Button::new("Save JSON"))
                                    .clicked()
                                {
                                    action = SidebarAction::SaveRoutePreset;
                                }
                                if ui
                                    .add_sized([half, 24.0], egui::Button::new("Load JSON"))
                                    .clicked()
                                {
                                    action = SidebarAction::LoadRoutePreset;
                                }
                            });

                            ui.add_space(8.0);
                            ui.label(theme::dim("Route"));
                            let mut move_up = None;
                            let mut move_down = None;
                            let mut remove_idx = None;

                            if route_hops.is_empty() {
                                ui.label(theme::dim("No hops."));
                            } else {
                                let hop_count = route_hops.len();
                                for (i, hop_id) in route_hops.iter().enumerate() {
                                    let (row_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(inner_w, 22.0),
                                        Sense::hover(),
                                    );
                                    let btn = 22.0;
                                    let gap = 4.0;
                                    let controls_w = btn * 3.0 + gap * 2.0;
                                    let label_rect = Rect::from_min_max(
                                        row_rect.min,
                                        egui::pos2(
                                            (row_rect.right() - controls_w - gap)
                                                .max(row_rect.left()),
                                            row_rect.bottom(),
                                        ),
                                    );
                                    let controls_rect = Rect::from_min_max(
                                        egui::pos2(row_rect.right() - controls_w, row_rect.top()),
                                        row_rect.max,
                                    );
                                    ui.scope_builder(
                                        egui::UiBuilder::new().max_rect(label_rect).layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                        ),
                                        |ui| {
                                            ui.set_clip_rect(label_rect.intersect(ui.clip_rect()));
                                            ui.add(
                                                Label::new(
                                                    RichText::new(format!("{}. {}", i + 1, hop_id))
                                                        .size(FS)
                                                        .color(TEXT_DIM),
                                                )
                                                .truncate(),
                                            );
                                        },
                                    );
                                    ui.scope_builder(
                                        egui::UiBuilder::new().max_rect(controls_rect).layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                        ),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = gap;
                                            if ui
                                                .add_sized([btn, btn], egui::Button::new("↑"))
                                                .on_hover_text("Move up")
                                                .clicked()
                                                && i > 0
                                            {
                                                move_up = Some(i);
                                            }
                                            if ui
                                                .add_sized([btn, btn], egui::Button::new("↓"))
                                                .on_hover_text("Move down")
                                                .clicked()
                                                && i + 1 < hop_count
                                            {
                                                move_down = Some(i);
                                            }
                                            if ui
                                                .add_sized([btn, btn], egui::Button::new("×"))
                                                .on_hover_text("Remove hop")
                                                .clicked()
                                            {
                                                remove_idx = Some(i);
                                            }
                                        },
                                    );
                                }
                            }

                            if let Some(i) = move_up {
                                route_hops.swap(i - 1, i);
                            }
                            if let Some(i) = move_down {
                                route_hops.swap(i, i + 1);
                            }
                            if let Some(i) = remove_idx {
                                route_hops.remove(i);
                            }

                            if let Some(run) = route_run {
                                ui.add_space(8.0);
                                let max_hop = run.hops.len();
                                if scrubber(ui, "Hop", route_scrub_hop, max_hop) {
                                    action = SidebarAction::RouteScrubChanged;
                                }
                                if *route_scrub_hop == 0 {
                                    ui.label(theme::dim("00 · Original source"));
                                } else if let Some(hop) = run.hops.get(*route_scrub_hop - 1) {
                                    ui.label(theme::dim(format!(
                                        "{:02} · {}",
                                        hop.hop_index, hop.label
                                    )));
                                    let codec_info = if hop.frame.quality == 0 {
                                        hop.frame.format.extension().to_uppercase()
                                    } else {
                                        format!(
                                            "{} q{}",
                                            hop.frame.format.extension().to_uppercase(),
                                            hop.frame.quality
                                        )
                                    };
                                    ui.label(theme::dim(format!(
                                        "{}×{} · {}",
                                        hop.report.width, hop.report.height, codec_info
                                    )));
                                }
                            }
                        }
                        AppMode::DeepFry => {
                            ui.label(theme::dim("Preset"));
                            ui.radio_value(
                                fry_level,
                                FryLevel::Classic,
                                "Classic (1080px nearest)",
                            );
                            ui.radio_value(
                                fry_level,
                                FryLevel::DeepFried,
                                "Deep-Fried (1000px + noise)",
                            );
                            ui.radio_value(fry_level, FryLevel::LowRes, "Low-Res (900px q20)");
                        }
                    }

                    ui.add_space(8.0);
                    seed_row(ui, seed);
                    ui.add_space(16.0);
                    divider(ui);
                    ui.add_space(12.0);
                    ui.label(theme::dim("Chain"));
                    ui.horizontal(|ui| {
                        let half = (ui.available_width() - 8.0) / 2.0;
                        let can_save_chain = !busy && history.cursor() > 0;
                        if ui
                            .add_enabled(
                                can_save_chain,
                                egui::Button::new("Save Chain").min_size(Vec2::new(half, 22.0)),
                            )
                            .on_hover_text("Save applied chain steps as a reusable JSON recipe")
                            .clicked()
                        {
                            action = SidebarAction::SaveChainRecipe;
                        }
                        let can_load_chain = !busy && has_image;
                        if ui
                            .add_enabled(
                                can_load_chain,
                                egui::Button::new("Load Chain").min_size(Vec2::new(half, 22.0)),
                            )
                            .on_hover_text("Load and run a saved chain JSON recipe")
                            .clicked()
                        {
                            action = SidebarAction::LoadChainRecipe;
                        }
                    });
                    chain_list(ui, history, &mut action);
                });
        });

    action
}

fn mode_selector(ui: &mut Ui, mode: &mut AppMode) {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 28.0), Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BG_PANEL);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);

    let cell_width = rect.width() / 3.0;
    let hovered_cell = response.hover_pos().and_then(|p| {
        if rect.contains(p) {
            Some(((p.x - rect.left()) / cell_width).floor().clamp(0.0, 2.0) as usize)
        } else {
            None
        }
    });

    let modes = [AppMode::Lifecycle, AppMode::CustomRoute, AppMode::DeepFry];
    let labels = ["Lifecycle", "Route", "Deep-Fry"];

    for (i, (candidate, label)) in modes.iter().zip(labels).enumerate() {
        let cell = Rect::from_min_size(
            egui::pos2(rect.left() + i as f32 * cell_width, rect.top()),
            Vec2::new(cell_width, rect.height()),
        );
        let active = *mode == *candidate;
        if active || hovered_cell == Some(i) {
            painter.rect_filled(cell, 0.0, BG_CONTROL);
        }
        if active {
            painter.rect_filled(
                Rect::from_min_max(egui::pos2(cell.left(), cell.bottom() - 2.0), cell.max),
                0.0,
                ACCENT,
            );
        }
        if i > 0 {
            painter.vline(cell.left(), cell.y_range(), Stroke::new(1.0_f32, LINE));
        }
        painter.text(
            cell.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(
                FS,
                if active {
                    theme::medium_family()
                } else {
                    FontFamily::Proportional
                },
            ),
            if active { TEXT } else { TEXT_DIM },
        );
    }

    if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            let index = ((pos.x - rect.left()) / cell_width).floor().clamp(0.0, 2.0) as usize;
            *mode = modes[index];
        }
    }
}

fn seed_row(ui: &mut Ui, seed: &mut u64) {
    ui.horizontal(|ui| {
        ui.label(theme::dim("Seed"));
        ui.add_sized(
            [72.0, 24.0],
            egui::DragValue::new(seed).speed(1).range(0..=u64::MAX),
        );
        if ui.button("Random").clicked() {
            *seed = rand::random::<u32>() as u64;
        }
    });
}

fn divider(ui: &mut Ui) {
    let y = ui.cursor().top();
    ui.painter()
        .hline(ui.max_rect().x_range(), y, Stroke::new(1.0_f32, LINE));
    ui.add_space(1.0);
}

fn chain_list(ui: &mut Ui, history: &OpStack, action: &mut SidebarAction) {
    let cursor = history.cursor();
    let all = history.all();
    let state_id = egui::Id::new("chain_scroll_state");
    let (prev_cursor, mut scroll_frames): (Option<usize>, u8) =
        ui.data_mut(|d| d.get_temp(state_id)).unwrap_or((None, 0));
    if prev_cursor != Some(cursor) {
        scroll_frames = 3;
    }
    let should_scroll = scroll_frames > 0;
    if scroll_frames > 0 {
        scroll_frames -= 1;
        ui.ctx().request_repaint();
    }
    ui.data_mut(|d| d.insert_temp(state_id, (Some(cursor), scroll_frames)));

    chain_row(
        ui,
        "Base",
        cursor == 0,
        false,
        0,
        should_scroll && cursor == 0,
        action,
    );
    for (i, op) in all.iter().enumerate() {
        let target = i + 1;
        let is_active = cursor == target;
        chain_row(
            ui,
            &format!("{}. {}", target, op.label),
            is_active,
            target > cursor,
            target,
            should_scroll && is_active,
            action,
        );
    }
}

fn chain_row(
    ui: &mut Ui,
    label: &str,
    active: bool,
    redoable: bool,
    target: usize,
    scroll_into_view: bool,
    action: &mut SidebarAction,
) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 24.0), Sense::click());
    if scroll_into_view {
        response.scroll_to_me(Some(egui::Align::Max));
    }
    if response.hovered() {
        ui.painter().rect_filled(rect, 0.0, BG_CONTROL);
    }
    if active {
        ui.painter().rect_filled(
            Rect::from_min_max(rect.min, egui::pos2(rect.left() + 2.0, rect.bottom())),
            0.0,
            ACCENT,
        );
    }
    let color = if active {
        TEXT
    } else if redoable {
        TEXT_OFF
    } else {
        TEXT_DIM
    };
    ui.painter().with_clip_rect(rect).text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        elide(label, 28),
        FontId::new(FS, FontFamily::Proportional),
        color,
    );
    if response.clicked() {
        *action = SidebarAction::JumpTo(target);
    }
}

fn scrubber(ui: &mut Ui, label: &str, value: &mut usize, max: usize) -> bool {
    ui.label(theme::dim(format!("{} {}/{}", label, *value, max)));
    let width = ui.available_width().max(40.0);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::click_and_drag());
    let mut changed = false;
    if max > 0 && (response.clicked() || response.dragged()) {
        if let Some(pos) = response.interact_pointer_pos() {
            let t = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let next = (t * max as f32).round() as usize;
            if next != *value {
                *value = next;
                changed = true;
            }
        }
    }
    let painter = ui.painter();
    let cy = rect.center().y;
    let frac = if max == 0 {
        0.0
    } else {
        (*value as f32 / max as f32).clamp(0.0, 1.0)
    };
    let thumb_x = rect.left() + frac * (rect.width() - 6.0) + 3.0;
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(rect.left(), cy - 1.0),
            egui::pos2(rect.right(), cy + 1.0),
        ),
        0.0,
        LINE,
    );
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(rect.left(), cy - 1.0),
            egui::pos2(thumb_x, cy + 1.0),
        ),
        0.0,
        ACCENT,
    );
    painter.rect_filled(
        Rect::from_center_size(egui::pos2(thumb_x, cy), Vec2::new(6.0, 14.0)),
        0.0,
        TEXT,
    );
    changed
}

fn elide(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_string()
    } else {
        let mut short: String = text.chars().take(max_chars.saturating_sub(3)).collect();
        short.push_str("...");
        short
    }
}

pub fn draw_right_telemetry(
    ui: &mut Ui,
    baseline: Option<&ForensicReport>,
    baseline_label: &str,
    current: Option<&ForensicReport>,
    cumulative_ssim2: Option<f64>,
    source_only: bool,
) {
    let Some(orig) = baseline else {
        ui.label(theme::dim("Load an image to inspect."));
        return;
    };
    let cur = current.unwrap_or(orig);

    if source_only {
        two_col_row(ui, "Dimensions", &format!("{}×{}", orig.width, orig.height));
        two_col_row(
            ui,
            "Size",
            &format!("{:.1} KB", orig.file_bytes as f64 / 1024.0),
        );
        two_col_row(ui, "Quality", &fmt_qf(orig));
        two_col_row(
            ui,
            "Encoder",
            orig.encoder_fingerprint.as_deref().unwrap_or("Unknown"),
        );
        return;
    }

    three_col_header(ui, baseline_label);
    three_col_row(
        ui,
        "Dims",
        &format!("{}×{}", orig.width, orig.height),
        &format!("{}×{}", cur.width, cur.height),
        TEXT,
        24.0,
    );
    size_row(ui, orig, cur);
    three_col_row(ui, "Quality", &fmt_qf(orig), &fmt_qf(cur), TEXT, 24.0);
    let ssim_text = cur
        .ssimulacra2
        .map(|v| format!("{:.1}", v))
        .unwrap_or_else(|| "-".to_string());
    let ssim_color = match cur.ssimulacra2 {
        Some(v) if v < 40.0 => DANGER,
        _ => TEXT,
    };
    let ssim_response = three_col_row(ui, "SSIM2", "100.0", &ssim_text, ssim_color, 24.0);
    if let Some(cumulative) = cumulative_ssim2 {
        ssim_response.on_hover_text(format!("Cumulative vs base: {:.1}", cumulative));
    }

    ui.add_space(8.0);
    egui::CollapsingHeader::new(RichText::new("Details").size(FS).color(TEXT_DIM))
        .default_open(false)
        .show(ui, |ui| {
            three_col_row(
                ui,
                "bpp",
                &format!("{:.2}", orig.bpp),
                &format!("{:.2}", cur.bpp),
                TEXT,
                24.0,
            );
            three_col_row(
                ui,
                "B/px",
                &format!("{:.2}", orig.bytes_per_px),
                &format!("{:.2}", cur.bytes_per_px),
                TEXT,
                24.0,
            );
            three_col_row(ui, "Scan", fmt_scan(orig), fmt_scan(cur), TEXT, 24.0);
            three_col_row(
                ui,
                "Sharpness",
                &format!("{:.1}", orig.laplacian_sharpness),
                &format!("{:.1}", cur.laplacian_sharpness),
                TEXT,
                24.0,
            );
            three_col_row(
                ui,
                "Block",
                &format!("{:.2}", orig.blockiness),
                &format!("{:.2}", cur.blockiness),
                if cur.blockiness >= 1.35 { ACCENT } else { TEXT },
                24.0,
            );
            three_col_row(
                ui,
                "Peak",
                &format!("{:.2}@{}p", orig.peak_blockiness, orig.peak_block_period),
                &format!("{:.2}@{}p", cur.peak_blockiness, cur.peak_block_period),
                if cur.peak_blockiness >= 1.35 {
                    ACCENT
                } else {
                    TEXT
                },
                24.0,
            );

            ui.add_space(8.0);
            ui.label(theme::dim("Encoder"));
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "{}: {}",
                        baseline_label,
                        orig.encoder_fingerprint.as_deref().unwrap_or("Unknown")
                    ))
                    .size(FS)
                    .color(TEXT_DIM),
                )
                .wrap(),
            );
            ui.add(
                Label::new(
                    RichText::new(format!(
                        "Current: {}",
                        cur.encoder_fingerprint.as_deref().unwrap_or("Unknown")
                    ))
                    .size(FS)
                    .color(TEXT),
                )
                .wrap(),
            );
        });
}

fn two_col_row(ui: &mut Ui, label: &str, value: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::hover());
    let painter = ui.painter();
    painter.text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(FS, FontFamily::Proportional),
        TEXT_DIM,
    );
    painter.with_clip_rect(rect).text(
        egui::pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        value,
        FontId::new(FS, FontFamily::Proportional),
        TEXT,
    );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, LINE),
    );
}

fn three_col_header(ui: &mut Ui, baseline_label: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 20.0), Sense::hover());
    let painter = ui.painter();
    let baseline_right = rect.left() + rect.width() * 0.64;
    painter.text(
        egui::pos2(baseline_right, rect.center().y),
        Align2::RIGHT_CENTER,
        baseline_label,
        FontId::new(FS, FontFamily::Proportional),
        TEXT_DIM,
    );
    painter.text(
        egui::pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        "Current",
        FontId::new(FS, FontFamily::Proportional),
        TEXT_DIM,
    );
}

fn three_col_row(
    ui: &mut Ui,
    label: &str,
    baseline_value: &str,
    current_value: &str,
    current_color: Color32,
    height: f32,
) -> Response {
    let width = ui.available_width();
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let baseline_right = rect.left() + rect.width() * 0.64;
    painter.text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(FS, FontFamily::Proportional),
        TEXT_DIM,
    );
    painter
        .with_clip_rect(Rect::from_min_max(
            rect.min,
            egui::pos2(baseline_right, rect.max.y),
        ))
        .text(
            egui::pos2(baseline_right, rect.center().y),
            Align2::RIGHT_CENTER,
            baseline_value,
            FontId::new(FS, FontFamily::Proportional),
            TEXT_DIM,
        );
    painter
        .with_clip_rect(Rect::from_min_max(
            egui::pos2(baseline_right, rect.min.y),
            rect.max,
        ))
        .text(
            egui::pos2(rect.right(), rect.center().y),
            Align2::RIGHT_CENTER,
            current_value,
            FontId::new(FS, FontFamily::Proportional),
            current_color,
        );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, LINE),
    );
    response
}

fn size_row(ui: &mut Ui, orig: &ForensicReport, cur: &ForensicReport) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 40.0), Sense::hover());
    let painter = ui.painter();
    let baseline_right = rect.left() + rect.width() * 0.64;
    let delta = if orig.file_bytes > 0 {
        (cur.file_bytes as f64 - orig.file_bytes as f64) / orig.file_bytes as f64 * 100.0
    } else {
        0.0
    };

    painter.text(
        egui::pos2(rect.left(), rect.center().y),
        Align2::LEFT_CENTER,
        "Size",
        FontId::new(FS, FontFamily::Proportional),
        TEXT_DIM,
    );
    painter.text(
        egui::pos2(baseline_right, rect.center().y),
        Align2::RIGHT_CENTER,
        format!("{:.1} KB", orig.file_bytes as f64 / 1024.0),
        FontId::new(FS, FontFamily::Proportional),
        TEXT_DIM,
    );
    painter
        .with_clip_rect(Rect::from_min_max(
            egui::pos2(baseline_right, rect.min.y),
            rect.max,
        ))
        .text(
            egui::pos2(rect.right(), rect.top() + 4.0),
            Align2::RIGHT_TOP,
            format!("{:.1} KB", cur.file_bytes as f64 / 1024.0),
            FontId::new(FS, FontFamily::Proportional),
            TEXT,
        );
    painter
        .with_clip_rect(Rect::from_min_max(
            egui::pos2(baseline_right, rect.min.y),
            rect.max,
        ))
        .text(
            egui::pos2(rect.right(), rect.bottom() - 4.0),
            Align2::RIGHT_BOTTOM,
            format!("{:+.0}%", delta),
            FontId::new(FS, FontFamily::Proportional),
            TEXT_DIM,
        );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, LINE),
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
