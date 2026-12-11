use crust_core::{all_profiles, build_luma_dqt, ForensicReport, FryLevel, Surface, IJG_LUMA_BASE};
#[cfg(feature = "caption")]
use crust_core::{AspectCrop, CaptionFont, CaptionSize, CaptionStyle};
use egui::{
    Align2, Color32, FontFamily, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke,
    StrokeKind, Ui, Vec2,
};

use crate::history::{OpKind, OpStack, SavedPreset};
use crate::theme;
use crate::theme::{
    BG_CANVAS, BG_CONTROL, BG_PANEL, BG_SURFACE, DECAY, DECAY_MUTED, DECAY_TEXT, FS, FS_HERO,
    FS_SM, LINE, LINE_STRONG, TEXT, TEXT_DIM, TEXT_MID, TEXT_OFF,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppMode {
    Lifecycle,
    CustomRoute,
    DeepFry,
    #[cfg(feature = "caption")]
    Caption,
}

pub enum SidebarAction {
    None,
    RunLifecycle,
    RunRoute,
    RunFry,
    #[cfg(feature = "caption")]
    RunCaption,
    Cancel,
    SaveChainRecipe,
    LoadChainRecipe,
    CopyDnaCode,
    LoadDnaCode(String),
    JumpTo(usize),
    ToggleBypass(usize),
    MoveUp(usize),
    MoveDown(usize),
    RemoveStep(usize),
    ApplyPreset(Vec<OpKind>),
    SavePreset(String),
    RollCrust,
    StealCrust,
}

pub struct SidebarParams<'a> {
    pub mode: &'a mut AppMode,
    pub surface: &'a mut Surface,
    pub seed: &'a mut u64,
    pub route_hops: &'a mut Vec<String>,
    pub selected_profile_idx: &'a mut usize,
    pub fry_level: &'a mut FryLevel,
    pub generations: &'a mut u8,
    pub target_kb: &'a mut Option<u32>,
    #[cfg(feature = "caption")]
    pub caption_text: &'a mut String,
    #[cfg(feature = "caption")]
    pub caption_style: &'a mut CaptionStyle,
    #[cfg(feature = "caption")]
    pub caption_font: &'a mut CaptionFont,
    #[cfg(feature = "caption")]
    pub caption_size: &'a mut CaptionSize,
    #[cfg(feature = "caption")]
    pub aspect_crop: &'a mut AspectCrop,
    pub has_image: bool,
    pub busy: bool,
    pub progress: Option<&'a (usize, usize, String)>,
    pub history: &'a OpStack,
    pub hints_enabled: bool,
    pub saved_presets: &'a [SavedPreset],
    pub new_preset_name: &'a mut String,
    pub dna_input: &'a mut String,
    pub wet_mix: &'a mut u8,
    pub region_box_active: &'a mut bool,
}

pub fn draw_left_sidebar(ui: &mut Ui, p: SidebarParams<'_>) -> SidebarAction {
    let SidebarParams {
        mode,
        surface,
        seed,
        route_hops,
        selected_profile_idx,
        fry_level,
        generations,
        target_kb,
        #[cfg(feature = "caption")]
        caption_text,
        #[cfg(feature = "caption")]
        caption_style,
        #[cfg(feature = "caption")]
        caption_font,
        #[cfg(feature = "caption")]
        caption_size,
        #[cfg(feature = "caption")]
        aspect_crop,
        has_image,
        busy,
        progress,
        history,
        hints_enabled,
        saved_presets,
        new_preset_name,
        dna_input,
        wet_mix,
        region_box_active,
    } = p;

    let mut action = SidebarAction::None;
    let mode_now = *mode;
    let can_apply =
        has_image && !busy && (!matches!(mode_now, AppMode::CustomRoute) || !route_hops.is_empty());

    // Pinned footer with authoritative darkroom CTA or live progress + Cancel
    let footer = egui::TopBottomPanel::bottom("operation_footer")
        .exact_height(theme::FOOTER_H)
        .frame(
            Frame::new()
                .fill(BG_PANEL)
                .inner_margin(Margin::symmetric(14, 6)),
        )
        .show_inside(ui, |ui| {
            if busy {
                let frac = progress
                    .map(|(cur, total, _)| (*cur as f32 / (*total).max(1) as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.0);
                let (rect, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 3.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 0.0, LINE);
                painter.rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(rect.width() * frac, rect.height())),
                    0.0,
                    DECAY,
                );
                ui.add_space(2.0);
                if ui
                    .add_sized([ui.available_width(), 32.0], theme::danger_button("Cancel"))
                    .clicked()
                {
                    action = SidebarAction::Cancel;
                }
            } else {
                ui.add_space(2.0);
                let label = match mode_now {
                    AppMode::Lifecycle => "Apply Lifecycle",
                    AppMode::CustomRoute => {
                        if *generations > 1 {
                            "Apply Route (Multi-Gen)"
                        } else {
                            "Apply Route"
                        }
                    }
                    AppMode::DeepFry => {
                        if *generations > 1 {
                            "Apply Deep-Fry (Multi-Gen)"
                        } else {
                            "Apply Deep-Fry"
                        }
                    }
                    #[cfg(feature = "caption")]
                    AppMode::Caption => "Bake Caption",
                };
                let response = ui.add_sized(
                    [ui.available_width(), 34.0],
                    theme::primary_button(label, can_apply),
                );
                let response = theme::with_hint(
                    response,
                    hints_enabled,
                    "Apply Operation",
                    "Appends this step onto the active Chain stack and streams intermediate frames live to the darkroom stage.",
                );
                if can_apply && response.clicked() {
                    action = match mode_now {
                        AppMode::Lifecycle => SidebarAction::RunLifecycle,
                        AppMode::CustomRoute => SidebarAction::RunRoute,
                        AppMode::DeepFry => SidebarAction::RunFry,
                        #[cfg(feature = "caption")]
                        AppMode::Caption => SidebarAction::RunCaption,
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
        .frame(Frame::new().fill(BG_PANEL).inner_margin(Margin::same(14)))
        .show_inside(ui, |ui| {
            let inner_w = ui.available_width();
            egui::ScrollArea::vertical()
                .id_salt("left_rail_body")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);

                    theme::section_label(ui, None, "Operation");
                    ui.add_space(4.0);
                    let mode_resp = mode_selector(ui, mode);
                    theme::with_hint(
                        mode_resp,
                        hints_enabled,
                        "Processing Mode",
                        "Lifecycle runs a 2006–2024 historical platform arc. Route chains custom platforms. Deep-Fry applies multi-pass destruction. Caption bakes meme typography between passes.",
                    );
                    ui.add_space(10.0);

                    match *mode {
                        AppMode::Lifecycle => {
                            let lbl = ui.label(theme::dim("Surface"));
                            theme::with_hint(
                                lbl,
                                hints_enabled,
                                "Lifecycle Surface",
                                "Natural uses aggressive 420px cache thumbnails; Medium preserves 700px q35 legibility.",
                            );
                            if theme::option_card(ui, *surface == Surface::Natural, "Natural", "420px cache").clicked() {
                                *surface = Surface::Natural;
                            }
                            if theme::option_card(ui, *surface == Surface::Medium, "Medium", "700px q35").clicked() {
                                *surface = Surface::Medium;
                            }
                            ui.add_space(8.0);
                            seed_row(ui, seed, hints_enabled);
                        }
                        AppMode::CustomRoute => {
                            let profiles = all_profiles();
                            if *selected_profile_idx >= profiles.len() {
                                *selected_profile_idx = 0;
                            }
                            let lbl = ui.label(theme::dim("Platform Hop"));
                            theme::with_hint(
                                lbl,
                                hints_enabled,
                                "Platform Profile",
                                "Each hop simulates a real platform's resize curve, chroma subsampling, and encoder quality.",
                            );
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
                                    egui::Button::new("+ Add Hop"),
                                )
                                .clicked()
                            {
                                route_hops.push(profiles[*selected_profile_idx].id.clone());
                            }

                            ui.add_space(6.0);
                            ui.label(theme::dim(format!("Hops ({})", route_hops.len())));
                            let mut move_up = None;
                            let mut move_down = None;
                            let mut remove_idx = None;

                            if route_hops.is_empty() {
                                ui.label(theme::dim("No hops queued."));
                            } else {
                                let hop_count = route_hops.len();
                                for (i, hop_id) in route_hops.iter().enumerate() {
                                    let (row_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(inner_w, 24.0),
                                        Sense::hover(),
                                    );
                                    let btn = 20.0_f32;
                                    let gap = 3.0_f32;
                                    let right_pad = 2.0_f32;
                                    let controls_w = btn * 3.0 + gap * 2.0 + right_pad;
                                    let label_clip = Rect::from_min_max(
                                        row_rect.min,
                                        egui::pos2(
                                            (row_rect.right() - controls_w - 6.0)
                                                .max(row_rect.left() + 24.0),
                                            row_rect.bottom(),
                                        ),
                                    );
                                    ui.painter().with_clip_rect(label_clip).text(
                                        egui::pos2(row_rect.left() + 2.0, row_rect.center().y),
                                        Align2::LEFT_CENTER,
                                        format!("{}. {}", i + 1, hop_id),
                                        FontId::new(FS, FontFamily::Proportional),
                                        TEXT_MID,
                                    );

                                    let top_y = (row_rect.center().y - btn * 0.5).round();
                                    let x0 = (row_rect.right() - controls_w).round();

                                    // Exact subpixel-aligned micro-buttons (↑, ↓, ×)
                                    let specs = [
                                        (0usize, "↑", "Move up", i > 0),
                                        (1usize, "↓", "Move down", i + 1 < hop_count),
                                        (2usize, "×", "Remove hop", true),
                                    ];
                                    for (slot, glyph, tip, enabled) in specs {
                                        let r = Rect::from_min_size(
                                            egui::pos2(x0 + slot as f32 * (btn + gap), top_y),
                                            Vec2::splat(btn),
                                        );
                                        let resp = ui
                                            .interact(
                                                r,
                                                ui.id().with(("hop_btn", i, slot)),
                                                Sense::click(),
                                            )
                                            .on_hover_text(tip);
                                        let hovered = enabled && resp.hovered();
                                        ui.painter().rect_filled(
                                            r,
                                            0.0,
                                            if hovered { BG_CONTROL } else { BG_PANEL },
                                        );
                                        ui.painter().rect_stroke(
                                            r,
                                            0.0,
                                            Stroke::new(
                                                1.0_f32,
                                                if hovered { LINE_STRONG } else { LINE },
                                            ),
                                            StrokeKind::Inside,
                                        );
                                        ui.painter().text(
                                            r.center(),
                                            Align2::CENTER_CENTER,
                                            glyph,
                                            FontId::new(11.0, FontFamily::Proportional),
                                            if !enabled {
                                                TEXT_OFF
                                            } else if hovered {
                                                TEXT
                                            } else {
                                                TEXT_MID
                                            },
                                        );
                                        if enabled && resp.clicked() {
                                            match slot {
                                                0 => move_up = Some(i),
                                                1 => move_down = Some(i),
                                                _ => remove_idx = Some(i),
                                            }
                                        }
                                    }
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

                            ui.add_space(8.0);
                            generations_and_target_kb_controls(
                                ui,
                                generations,
                                target_kb,
                                hints_enabled,
                            );
                            ui.add_space(6.0);
                            seed_row(ui, seed, hints_enabled);
                        }
                        AppMode::DeepFry => {
                            let lbl = ui.label(theme::dim("Intensity"));
                            theme::with_hint(
                                lbl,
                                hints_enabled,
                                "Deep-Fry Preset",
                                "Classic uses nearest-neighbor scaling + sharpening; Deep-Fried injects chroma/noise clipping; Low-Res crushes at q20.",
                            );
                            if theme::option_card(ui, *fry_level == FryLevel::Classic, "Classic", "1080px").clicked() {
                                *fry_level = FryLevel::Classic;
                            }
                            if theme::option_card(ui, *fry_level == FryLevel::DeepFried, "Deep-Fried", "1000px+noise").clicked() {
                                *fry_level = FryLevel::DeepFried;
                            }
                            if theme::option_card(ui, *fry_level == FryLevel::LowRes, "Low-Res", "900px q20").clicked() {
                                *fry_level = FryLevel::LowRes;
                            }

                            ui.add_space(8.0);
                            generations_and_target_kb_controls(
                                ui,
                                generations,
                                target_kb,
                                hints_enabled,
                            );
                            ui.add_space(6.0);
                            seed_row(ui, seed, hints_enabled);
                        }
                        #[cfg(feature = "caption")]
                        AppMode::Caption => {
                            let lbl = ui.label(theme::dim("Caption Text"));
                            theme::with_hint(
                                lbl,
                                hints_enabled,
                                "Meme Caption Baker",
                                "Bakes text directly into pixels so downstream JPEG passes crustify the typography too. Use '|' in Impact mode for Top | Bottom text.",
                            );
                            ui.add_sized(
                                [ui.available_width(), 24.0],
                                egui::TextEdit::singleline(caption_text)
                                    .hint_text("WHEN THE JPEG HITS GEN 16"),
                            );

                            ui.add_space(6.0);
                            ui.label(theme::dim("Style"));
                            if theme::option_card(
                                ui,
                                *caption_style == CaptionStyle::TopBar,
                                "White Top Bar",
                                "Twitter",
                            )
                            .clicked()
                            {
                                *caption_style = CaptionStyle::TopBar;
                            }
                            if theme::option_card(
                                ui,
                                *caption_style == CaptionStyle::ImpactOverlay,
                                "Impact Overlay",
                                "Top | Bot",
                            )
                            .clicked()
                            {
                                *caption_style = CaptionStyle::ImpactOverlay;
                            }

                            ui.add_space(6.0);
                            ui.label(theme::dim("Font"));
                            theme::segmented_bar(
                                ui,
                                caption_font,
                                &[
                                    (CaptionFont::Impact, "Impact"),
                                    (CaptionFont::Bold, "Bold"),
                                    (CaptionFont::Arial, "Arial"),
                                    (CaptionFont::Serif, "Serif"),
                                ],
                                24.0,
                            );

                            ui.add_space(6.0);
                            ui.label(theme::dim("Size"));
                            theme::segmented_bar(
                                ui,
                                caption_size,
                                &[
                                    (CaptionSize::Small, "Small"),
                                    (CaptionSize::Medium, "Medium"),
                                    (CaptionSize::Large, "Large"),
                                ],
                                24.0,
                            );

                            ui.add_space(6.0);
                            ui.label(theme::dim("Aspect Crop"));
                            theme::segmented_bar(
                                ui,
                                aspect_crop,
                                &[
                                    (AspectCrop::Original, "Original"),
                                    (AspectCrop::Square1x1, "1:1"),
                                    (AspectCrop::Portrait4x5, "4:5"),
                                ],
                                24.0,
                            );
                        }
                    }

                    ui.add_space(10.0);
                    divider(ui);
                    ui.add_space(8.0);
                    mix_and_region_controls(ui, wet_mix, region_box_active, hints_enabled);

                    ui.add_space(14.0);
                    divider(ui);
                    ui.add_space(10.0);

                    // DAW Chain Header + Presets popover (painted caret, zero tofu)
                    ui.horizontal(|ui| {
                        theme::section_label(ui, None, "Chain");
                        ui.label(
                            RichText::new(format!("{} / {}", history.cursor(), history.all().len()))
                                .size(FS_SM)
                                .color(TEXT_OFF),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let menu_resp = ui.menu_button(
                                RichText::new("Presets   ").size(11.0).color(TEXT_MID),
                                |ui| {
                                    ui.set_min_width(220.0);
                                    theme::section_label(ui, None, "Era Presets");
                                    ui.add_space(2.0);
                                    for preset in SavedPreset::built_in_presets() {
                                        if ui
                                            .add_enabled(
                                                has_image && !busy,
                                                egui::Button::new(&preset.name)
                                                    .min_size(Vec2::new(206.0, 22.0)),
                                            )
                                            .clicked()
                                        {
                                            ui.close_menu();
                                            action = SidebarAction::ApplyPreset(preset.ops);
                                        }
                                    }

                                    if !saved_presets.is_empty() {
                                        ui.separator();
                                        theme::section_label(ui, None, "Saved Presets");
                                        ui.add_space(2.0);
                                        for preset in saved_presets {
                                            if ui
                                                .add_enabled(
                                                    has_image && !busy,
                                                    egui::Button::new(&preset.name)
                                                        .min_size(Vec2::new(206.0, 22.0)),
                                                )
                                                .clicked()
                                            {
                                                ui.close_menu();
                                                action =
                                                    SidebarAction::ApplyPreset(preset.ops.clone());
                                            }
                                        }
                                    }

                                    ui.separator();
                                    ui.label(
                                        RichText::new("Save Current as Preset")
                                            .size(FS_SM)
                                            .color(TEXT_DIM),
                                    );
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [144.0, 22.0],
                                            egui::TextEdit::singleline(new_preset_name)
                                                .hint_text("Preset name…"),
                                        );
                                        let can_save = history.cursor() > 0
                                            && !new_preset_name.trim().is_empty();
                                        if ui
                                            .add_enabled(can_save, egui::Button::new("Save"))
                                            .clicked()
                                        {
                                            let name = new_preset_name.trim().to_string();
                                            new_preset_name.clear();
                                            ui.close_menu();
                                            action = SidebarAction::SavePreset(name);
                                        }
                                    });

                                    ui.separator();
                                    ui.label(
                                        RichText::new("Shareable DNA Code")
                                            .size(FS_SM)
                                            .color(TEXT_DIM),
                                    );
                                    if ui
                                        .add_enabled(
                                            !busy && history.cursor() > 0,
                                            egui::Button::new("Copy DNA Code (CRUST2-…)")
                                                .min_size(Vec2::new(206.0, 22.0)),
                                        )
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        action = SidebarAction::CopyDnaCode;
                                    }
                                    ui.horizontal(|ui| {
                                        ui.add_sized(
                                            [144.0, 22.0],
                                            egui::TextEdit::singleline(dna_input)
                                                .hint_text("CRUST2-…"),
                                        );
                                        let can_load_dna = has_image
                                            && !busy
                                            && !dna_input.trim().is_empty();
                                        if ui
                                            .add_enabled(can_load_dna, egui::Button::new("Load"))
                                            .clicked()
                                        {
                                            let code = dna_input.trim().to_string();
                                            dna_input.clear();
                                            ui.close_menu();
                                            action = SidebarAction::LoadDnaCode(code);
                                        }
                                    });

                                    ui.separator();
                                    if ui
                                        .add_enabled(
                                            has_image && !busy,
                                            egui::Button::new(
                                                RichText::new("Roll Crust").color(DECAY_TEXT),
                                            )
                                            .min_size(Vec2::new(206.0, 24.0)),
                                        )
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        action = SidebarAction::RollCrust;
                                    }
                                    if ui
                                        .add_enabled(
                                            !busy,
                                            egui::Button::new("Steal This Crust…")
                                                .min_size(Vec2::new(206.0, 22.0)),
                                        )
                                        .on_hover_text(
                                            "Extract embedded CRUST2 DNA or forensic recipe from any meme",
                                        )
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        action = SidebarAction::StealCrust;
                                    }

                                    ui.separator();
                                    if ui
                                        .add_enabled(
                                            !busy && history.cursor() > 0,
                                            egui::Button::new("Save Chain JSON…")
                                                .min_size(Vec2::new(206.0, 22.0)),
                                        )
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        action = SidebarAction::SaveChainRecipe;
                                    }
                                    if ui
                                        .add_enabled(
                                            !busy && has_image,
                                            egui::Button::new("Load Chain JSON…")
                                                .min_size(Vec2::new(206.0, 22.0)),
                                        )
                                        .clicked()
                                    {
                                        ui.close_menu();
                                        action = SidebarAction::LoadChainRecipe;
                                    }
                                },
                            );
                            let mrect = menu_resp.response.rect;
                            theme::paint_down_caret(
                                ui.painter(),
                                egui::pos2(mrect.right() - 8.0, mrect.center().y),
                                TEXT_DIM,
                            );
                            theme::with_hint(
                                menu_resp.response,
                                hints_enabled,
                                "Chain Presets, DNA & Roll Crust",
                                "Apply curated Era presets, save your stack, copy/load CRUST2 DNA codes, randomize with Roll Crust, or import/export JSON.",
                            );
                        });
                    });

                    ui.add_space(4.0);
                    chain_list(ui, history, busy, hints_enabled, &mut action);
                });
        });

    action
}

fn generations_and_target_kb_controls(
    ui: &mut Ui,
    generations: &mut u8,
    target_kb: &mut Option<u32>,
    hints_enabled: bool,
) {
    let glbl = ui.label(theme::dim("Generations"));
    theme::with_hint(
        glbl,
        hints_enabled,
        "Generations Multiplier",
        "Repeats the selected operation N times in sequence while streaming every generation live to the stage.",
    );
    theme::segmented_bar(
        ui,
        generations,
        &[(1u8, "×1"), (3u8, "×3"), (6u8, "×6"), (12u8, "×12")],
        24.0,
    );

    ui.add_space(6.0);
    let klbl = ui.label(theme::dim("Target KB Cap"));
    theme::with_hint(
        klbl,
        hints_enabled,
        "Target KB Budget Squeeze",
        "Appends a binary-search JPEG quality squeeze to crush the final payload under the selected kilobyte ceiling.",
    );
    theme::segmented_bar(
        ui,
        target_kb,
        &[
            (None, "Auto"),
            (Some(60), "60K"),
            (Some(25), "25K"),
            (Some(12), "12K"),
        ],
        24.0,
    );
}

fn mode_selector(ui: &mut Ui, mode: &mut AppMode) -> egui::Response {
    #[cfg(feature = "caption")]
    let items: &[(AppMode, &str)] = &[
        (AppMode::Lifecycle, "Life"),
        (AppMode::CustomRoute, "Route"),
        (AppMode::DeepFry, "Fry"),
        (AppMode::Caption, "Caption"),
    ];
    #[cfg(not(feature = "caption"))]
    let items: &[(AppMode, &str)] = &[
        (AppMode::Lifecycle, "Life"),
        (AppMode::CustomRoute, "Route"),
        (AppMode::DeepFry, "Fry"),
    ];
    theme::segmented_bar(ui, mode, items, 28.0)
}

fn mix_and_region_controls(
    ui: &mut Ui,
    wet_mix: &mut u8,
    region_box_active: &mut bool,
    hints_enabled: bool,
) {
    // Row 1: Wet / Dry Mix (10%..=100%)
    ui.horizontal(|ui| {
        let lbl = ui.label(theme::dim("Wet Mix"));
        theme::with_hint(
            lbl,
            hints_enabled,
            "Wet / Dry Mix",
            "DAW-style linear blend between the previous step and processed output (10%–100%). Great for subtle 35%–55% Deep-Fry.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let col = if *wet_mix < 100 { DECAY_TEXT } else { TEXT_MID };
            ui.label(
                RichText::new(format!("{}%", *wet_mix))
                    .size(FS_SM)
                    .family(theme::medium_family())
                    .color(col),
            );
        });
    });
    let track_w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(track_w, 16.0), Sense::click_and_drag());
    if resp.clicked() || resp.dragged() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let t = ((pos.x - rect.left()) / rect.width().max(1.0)).clamp(0.0, 1.0);
            *wet_mix = (10.0 + t * 90.0).round().clamp(10.0, 100.0) as u8;
        }
    }
    let painter = ui.painter();
    let cy = rect.center().y;
    let frac = ((*wet_mix as f32 - 10.0) / 90.0).clamp(0.0, 1.0);
    let thumb_x = rect.left() + frac * (rect.width() - 6.0) + 3.0;
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left(), cy - 1.0),
            Pos2::new(rect.right(), cy + 1.0),
        ),
        0.0,
        LINE_STRONG,
    );
    painter.rect_filled(
        Rect::from_min_max(
            Pos2::new(rect.left(), cy - 1.0),
            Pos2::new(thumb_x, cy + 1.0),
        ),
        0.0,
        DECAY,
    );
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(thumb_x, cy), Vec2::new(5.0, 11.0)),
        0.0,
        TEXT,
    );

    ui.add_space(6.0);
    // Row 2: Spotlight Region Mask (Full vs Box)
    ui.horizontal(|ui| {
        let lbl = ui.label(theme::dim("Region"));
        theme::with_hint(
            lbl,
            hints_enabled,
            "Spotlight Region Mask",
            "Switch to Box to drag a spotlight rectangle on the canvas and restrict compression/fry inside it.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut mode_val = *region_box_active;
            ui.allocate_ui(Vec2::new(112.0, 22.0), |ui| {
                theme::segmented_bar(ui, &mut mode_val, &[(false, "Full"), (true, "Box")], 22.0);
            });
            *region_box_active = mode_val;
        });
    });
}

fn seed_row(ui: &mut Ui, seed: &mut u64, hints_enabled: bool) {
    ui.horizontal(|ui| {
        let lbl = ui.label(theme::dim("Seed"));
        theme::with_hint(
            lbl,
            hints_enabled,
            "Deterministic Seed",
            "Controls micro-jitter, crop variance, and noise patterns so any crust chain is 100% reproducible.",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_sized([58.0, 22.0], egui::Button::new("Random")).clicked() {
                *seed = rand::random::<u32>() as u64;
            }
            ui.add_sized(
                [84.0, 22.0],
                egui::DragValue::new(seed).speed(1).range(0..=u64::MAX),
            );
        });
    });
}

fn divider(ui: &mut Ui) {
    let y = ui.cursor().top();
    ui.painter()
        .hline(ui.max_rect().x_range(), y, Stroke::new(1.0_f32, LINE));
    ui.add_space(1.0);
}

fn chain_list(
    ui: &mut Ui,
    history: &OpStack,
    busy: bool,
    hints_enabled: bool,
    action: &mut SidebarAction,
) {
    let cursor = history.cursor();
    let all = history.all();
    let total = all.len();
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

    // Base original row
    let (base_rect, base_resp) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), Sense::click());
    if should_scroll && cursor == 0 {
        base_resp.scroll_to_me(Some(egui::Align::Max));
    }
    if cursor == 0 {
        ui.painter().rect_filled(base_rect, 0.0, BG_SURFACE);
        ui.painter().rect_filled(
            Rect::from_min_max(
                base_rect.min,
                egui::pos2(base_rect.left() + 2.0, base_rect.bottom()),
            ),
            0.0,
            TEXT,
        );
    } else if base_resp.hovered() {
        ui.painter().rect_filled(base_rect, 0.0, BG_CONTROL);
    }
    ui.painter().with_clip_rect(base_rect).text(
        egui::pos2(base_rect.left() + 10.0, base_rect.center().y),
        Align2::LEFT_CENTER,
        "00 · Original",
        FontId::new(FS, FontFamily::Proportional),
        if cursor == 0 { TEXT } else { TEXT_DIM },
    );
    if base_resp.clicked() && !busy {
        *action = SidebarAction::JumpTo(0);
    }

    for (i, op) in all.iter().enumerate() {
        let target = i + 1;
        let active = cursor == target;
        let redoable = target > cursor;
        let row_w = ui.available_width();
        let (rect, row_resp) = ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::click());
        if should_scroll && active {
            row_resp.scroll_to_me(Some(egui::Align::Max));
        }

        let pointer_in_row = ui
            .ctx()
            .pointer_hover_pos()
            .map(|p| rect.contains(p))
            .unwrap_or(false);

        if active {
            ui.painter().rect_filled(rect, 0.0, BG_SURFACE);
            ui.painter().rect_filled(
                Rect::from_min_max(rect.min, egui::pos2(rect.left() + 2.0, rect.bottom())),
                0.0,
                if op.enabled { TEXT } else { TEXT_OFF },
            );
        } else if pointer_in_row {
            ui.painter().rect_filled(rect, 0.0, BG_CONTROL);
        }

        let show_controls = pointer_in_row && !busy;
        let right_reserve = if show_controls { 84.0 } else { 44.0 };
        let label_clip = Rect::from_min_max(
            rect.min,
            egui::pos2(
                (rect.right() - right_reserve).max(rect.left() + 24.0),
                rect.max.y,
            ),
        );

        let text_color = if !op.enabled {
            TEXT_OFF
        } else if active {
            TEXT
        } else if redoable {
            TEXT_OFF
        } else {
            TEXT_MID
        };
        let label = format!("{:02} · {}", target, op.label);
        ui.painter().with_clip_rect(label_clip).text(
            egui::pos2(rect.left() + 10.0, rect.center().y),
            Align2::LEFT_CENTER,
            elide(&label, 24),
            FontId::new(FS, FontFamily::Proportional),
            text_color,
        );

        if show_controls {
            let mut ctrl_clicked = false;
            let btn_w = 19.0_f32;
            let btn_h = 20.0_f32;
            let start_x = rect.right() - btn_w * 4.0 - 4.0;
            let top_y = rect.center().y - btn_h * 0.5;

            // 1) Bypass vector dot (zero tofu)
            let byp_rect = Rect::from_min_size(egui::pos2(start_x, top_y), Vec2::new(btn_w, btn_h));
            let byp_resp = ui
                .interact(byp_rect, ui.id().with(("chain_byp", i)), Sense::click())
                .on_hover_text(if op.enabled {
                    "Bypass step"
                } else {
                    "Enable step"
                });
            if byp_resp.hovered() {
                ui.painter().rect_filled(byp_rect, 0.0, BG_SURFACE);
            }
            if op.enabled {
                ui.painter()
                    .circle_filled(byp_rect.center(), 3.2, DECAY_TEXT);
            } else {
                ui.painter()
                    .circle_stroke(byp_rect.center(), 3.2, Stroke::new(1.2_f32, TEXT_DIM));
            }
            if byp_resp.clicked() {
                *action = SidebarAction::ToggleBypass(i);
                ctrl_clicked = true;
            }

            // 2) Move Up
            let up_rect =
                Rect::from_min_size(egui::pos2(start_x + btn_w, top_y), Vec2::new(btn_w, btn_h));
            let up_resp = ui
                .interact(up_rect, ui.id().with(("chain_up", i)), Sense::click())
                .on_hover_text("Move step up");
            if i > 0 && up_resp.hovered() {
                ui.painter().rect_filled(up_rect, 0.0, BG_SURFACE);
            }
            ui.painter().text(
                up_rect.center(),
                Align2::CENTER_CENTER,
                "↑",
                FontId::new(11.0, FontFamily::Proportional),
                if i > 0 { TEXT_MID } else { TEXT_OFF },
            );
            if i > 0 && up_resp.clicked() {
                *action = SidebarAction::MoveUp(i);
                ctrl_clicked = true;
            }

            // 3) Move Down
            let dn_rect = Rect::from_min_size(
                egui::pos2(start_x + btn_w * 2.0, top_y),
                Vec2::new(btn_w, btn_h),
            );
            let dn_resp = ui
                .interact(dn_rect, ui.id().with(("chain_dn", i)), Sense::click())
                .on_hover_text("Move step down");
            if i + 1 < total && dn_resp.hovered() {
                ui.painter().rect_filled(dn_rect, 0.0, BG_SURFACE);
            }
            ui.painter().text(
                dn_rect.center(),
                Align2::CENTER_CENTER,
                "↓",
                FontId::new(11.0, FontFamily::Proportional),
                if i + 1 < total { TEXT_MID } else { TEXT_OFF },
            );
            if i + 1 < total && dn_resp.clicked() {
                *action = SidebarAction::MoveDown(i);
                ctrl_clicked = true;
            }

            // 4) Remove
            let rm_rect = Rect::from_min_size(
                egui::pos2(start_x + btn_w * 3.0, top_y),
                Vec2::new(btn_w, btn_h),
            );
            let rm_resp = ui
                .interact(rm_rect, ui.id().with(("chain_rm", i)), Sense::click())
                .on_hover_text("Remove step");
            if rm_resp.hovered() {
                ui.painter().rect_filled(rm_rect, 0.0, BG_SURFACE);
            }
            ui.painter().text(
                rm_rect.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::new(12.0, FontFamily::Proportional),
                if rm_resp.hovered() { TEXT } else { TEXT_DIM },
            );
            if rm_resp.clicked() {
                *action = SidebarAction::RemoveStep(i);
                ctrl_clicked = true;
            }

            if !ctrl_clicked && row_resp.clicked() {
                *action = SidebarAction::JumpTo(target);
            }
        } else {
            let (badge_text, badge_col) = if !op.enabled {
                ("BYP".to_string(), TEXT_OFF)
            } else if let Some(delta) = op.delta_ssim2 {
                if delta <= -0.05 {
                    (format!("{:.1}", delta), DECAY_TEXT)
                } else {
                    (format!("{:+.1}", delta), TEXT_DIM)
                }
            } else {
                (String::new(), TEXT_DIM)
            };
            if !badge_text.is_empty() {
                ui.painter().text(
                    egui::pos2(rect.right() - 8.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    badge_text,
                    FontId::new(10.5, FontFamily::Monospace),
                    badge_col,
                );
            }
            if row_resp.clicked() && !busy {
                *action = SidebarAction::JumpTo(target);
            }
        }

        if hints_enabled {
            theme::with_hint(
                row_resp,
                true,
                "Editable DAW Chain Step",
                "Click to inspect this step and sync controls. Hover to bypass, reorder (↑/↓), or delete (×) — chain rebuilds automatically.",
            );
        }
    }
}

/// Compact horizontal scrubber used in the calm Bottom Studio Bar for Lifecycle stages / Route hops.
pub fn draw_scrubber(
    ui: &mut Ui,
    prefix: &str,
    value: &mut usize,
    max: usize,
    detail: &str,
    width: f32,
    playing: &mut bool,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let (play_rect, play_resp) = ui.allocate_exact_size(Vec2::new(22.0, 18.0), Sense::click());
        let p = ui.painter();
        let pfill = if *playing {
            DECAY_MUTED
        } else if play_resp.hovered() {
            BG_CONTROL
        } else {
            BG_SURFACE
        };
        let pstroke = if *playing { DECAY } else { LINE_STRONG };
        p.rect_filled(play_rect, 0.0, pfill);
        p.rect_stroke(
            play_rect,
            0.0,
            Stroke::new(1.0_f32, pstroke),
            StrokeKind::Inside,
        );
        if *playing {
            theme::paint_stop_icon(p, play_rect.center(), DECAY_TEXT);
        } else {
            theme::paint_play_icon(p, play_rect.center(), TEXT);
        }
        if play_resp
            .on_hover_text("Play / Pause live decay (Space)")
            .clicked()
        {
            *playing = !*playing;
        }
        ui.label(
            RichText::new(format!("{} {:02}/{:02}", prefix, *value, max))
                .size(11.0)
                .family(theme::medium_family())
                .color(TEXT_MID),
        );
        let track_w = width.clamp(80.0, 260.0);
        let (rect, response) =
            ui.allocate_exact_size(Vec2::new(track_w, 18.0), Sense::click_and_drag());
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
            LINE_STRONG,
        );
        painter.rect_filled(
            Rect::from_min_max(
                egui::pos2(rect.left(), cy - 1.0),
                egui::pos2(thumb_x, cy + 1.0),
            ),
            0.0,
            DECAY,
        );
        painter.rect_filled(
            Rect::from_center_size(egui::pos2(thumb_x, cy), Vec2::new(5.0, 12.0)),
            0.0,
            TEXT,
        );
        if !detail.is_empty() {
            ui.label(RichText::new(elide(detail, 32)).size(11.0).color(TEXT_DIM));
        }
    });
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

#[derive(Debug, Default, Clone, Copy)]
pub struct DqtInteraction {
    pub changed: bool,
    pub dragging: bool,
    pub finished: bool,
}

/// Always-open 4-section Swiss Forensic Inspector.
#[allow(clippy::too_many_arguments)]
pub fn draw_right_telemetry(
    ui: &mut Ui,
    baseline: Option<&ForensicReport>,
    baseline_label: &str,
    current: Option<&ForensicReport>,
    cumulative_ssim2: Option<f64>,
    source_only: bool,
    history: &OpStack,
    dqt_delta_mode: &mut bool,
    dqt_bias: &mut [f32; 64],
    hints_enabled: bool,
) -> (Option<usize>, DqtInteraction) {
    let Some(orig) = baseline else {
        ui.label(theme::dim(
            "Load an image or click Sample to inspect telemetry.",
        ));
        return (None, DqtInteraction::default());
    };
    let cur = current.unwrap_or(orig);
    let mut jumped_step: Option<usize> = None;
    let mut dqt_interaction = DqtInteraction::default();

    egui::ScrollArea::vertical()
        .id_salt("forensic_inspector_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            // ── 01 PERCEPTUAL ─────────────────────────────────────────────
            let display_ssim = if source_only {
                Some(100.0)
            } else {
                cumulative_ssim2.or(cur.ssimulacra2)
            };
            let (grade_label, is_degraded) = match display_ssim {
                Some(v) if v >= 85.0 => ("PRISTINE", false),
                Some(v) if v >= 70.0 => ("CLEAN", false),
                Some(v) if v >= 50.0 => ("WORN", true),
                Some(v) if v >= 30.0 => ("CRUSTY", true),
                Some(_) => ("DEEP-FRIED", true),
                None => ("UNSCORED", false),
            };

            ui.horizontal(|ui| {
                theme::section_label(ui, Some("01"), "Perceptual");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let pill_fill = if is_degraded { DECAY_MUTED } else { BG_SURFACE };
                    let pill_stroke = if is_degraded { DECAY } else { LINE_STRONG };
                    let pill_text = if is_degraded { DECAY_TEXT } else { TEXT_MID };
                    Frame::new()
                        .fill(pill_fill)
                        .stroke(Stroke::new(1.0_f32, pill_stroke))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(grade_label)
                                    .size(9.5)
                                    .family(theme::bold_family())
                                    .color(pill_text),
                            );
                        });
                });
            });
            ui.add_space(2.0);

            let hero_resp = ui
                .horizontal(|ui| {
                    let score_str = display_ssim
                        .map(|v| format!("{:.1}", v))
                        .unwrap_or_else(|| "—".to_string());
                    ui.label(
                        RichText::new(score_str)
                            .size(FS_HERO)
                            .family(theme::bold_family())
                            .color(if is_degraded { DECAY_TEXT } else { TEXT }),
                    );
                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.add_space(13.0);
                        ui.label(RichText::new("SSIMULACRA2").size(9.5).color(TEXT_DIM));
                    });
                })
                .response;

            theme::with_hint(
                hero_resp,
                hints_enabled,
                "SSIMULACRA2 Perceptual Score",
                "Measures human-perceived fidelity against the original (100 = identical, 70 = visible loss, <40 = heavy generational crust).",
            );

            let sub_text = if !source_only {
                match (cur.ssimulacra2, cumulative_ssim2) {
                    (Some(step_s), Some(cum_s)) if (step_s - cum_s).abs() > 0.05 => {
                        format!("Step {:.1} · Cumul {:.1}", step_s, cum_s)
                    }
                    _ => String::new(),
                }
            } else {
                String::new()
            };
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), 15.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if !sub_text.is_empty() {
                        ui.add(
                            egui::Label::new(
                                RichText::new(sub_text).size(FS_SM).color(TEXT_DIM),
                            )
                            .truncate(),
                        );
                    }
                },
            );

            ui.add_space(6.0);
            if let Some(step) = draw_decay_sparkline(ui, history, display_ssim, hints_enabled) {
                jumped_step = Some(step);
            }

            ui.add_space(12.0);
            divider(ui);
            ui.add_space(10.0);

            // ── 02 PAYLOAD ────────────────────────────────────────────────
            theme::section_label(ui, Some("02"), "Payload");
            ui.add_space(4.0);

            three_col_header(ui, if baseline_label == "Original" { "Orig" } else { "Prev" });
            if source_only {
                three_col_row(
                    ui,
                    "Dims",
                    &format!("{}×{}", orig.width, orig.height),
                    "—",
                    TEXT_OFF,
                );
                three_col_row(
                    ui,
                    "Size",
                    &format!("{:.1} KB", orig.file_bytes as f64 / 1024.0),
                    "—",
                    TEXT_OFF,
                );
                three_col_row(ui, "bpp", &format!("{:.2}", orig.bpp), "—", TEXT_OFF);
                three_col_row(
                    ui,
                    "B/px",
                    &format!("{:.2}", orig.bytes_per_px),
                    "—",
                    TEXT_OFF,
                );
            } else {
                three_col_row(
                    ui,
                    "Dims",
                    &format!("{}×{}", orig.width, orig.height),
                    &format!("{}×{}", cur.width, cur.height),
                    TEXT,
                );
                let delta_pct = if orig.file_bytes > 0 {
                    (cur.file_bytes as f64 - orig.file_bytes as f64) / orig.file_bytes as f64
                        * 100.0
                } else {
                    0.0
                };
                three_col_row(
                    ui,
                    "Size",
                    &format!("{:.1} KB", orig.file_bytes as f64 / 1024.0),
                    &format!(
                        "{:.1} KB ({:+.0}%)",
                        cur.file_bytes as f64 / 1024.0,
                        delta_pct
                    ),
                    TEXT,
                );
                three_col_row(
                    ui,
                    "bpp",
                    &format!("{:.2}", orig.bpp),
                    &format!("{:.2}", cur.bpp),
                    TEXT_MID,
                );
                three_col_row(
                    ui,
                    "B/px",
                    &format!("{:.2}", orig.bytes_per_px),
                    &format!("{:.2}", cur.bytes_per_px),
                    TEXT_MID,
                );
            }

            ui.add_space(12.0);
            divider(ui);
            ui.add_space(10.0);

            // ── 03 ENCODER & DQT ──────────────────────────────────────────
            ui.horizontal(|ui| {
                theme::section_label(ui, Some("03"), "Encoder & DQT");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::decay_toggle(ui, *dqt_delta_mode, "vs Q50")
                        .on_hover_text("Toggle DQT Delta vs standard Q50 Annex K table")
                        .clicked()
                    {
                        *dqt_delta_mode = !*dqt_delta_mode;
                    }
                });
            });
            ui.add_space(4.0);

            kv_row(ui, "Quality (Y/C)", &fmt_qf(cur), TEXT);
            kv_row(ui, "Scan Mode", fmt_scan(cur), TEXT_MID);
            let enc_raw = cur.encoder_fingerprint.as_deref().unwrap_or("Unknown");
            let enc_short = enc_raw
                .split(" (")
                .next()
                .unwrap_or(enc_raw);
            let enc_resp = kv_row(ui, "Encoder", enc_short, TEXT_DIM);
            theme::with_hint(
                enc_resp,
                hints_enabled,
                "Encoder Fingerprint (Read-Only)",
                "Identified from file quantization tables and headers. To interactively alter quantization, click or drag cells on the 8×8 Luma DQT grid below.",
            );
            ui.add_space(6.0);
            dqt_interaction =
                draw_dqt_heatmap(ui, cur.q_luma, *dqt_delta_mode, dqt_bias, hints_enabled);

            ui.add_space(12.0);
            divider(ui);
            ui.add_space(10.0);

            // ── 04 ARTIFACT SIGNATURE ─────────────────────────────────────
            theme::section_label(ui, Some("04"), "Artifact Signature");
            ui.add_space(4.0);

            let sharp_resp = kv_row(
                ui,
                "Sharpness",
                &format!("{:.1}", cur.laplacian_sharpness),
                TEXT,
            );
            theme::with_hint(
                sharp_resp,
                hints_enabled,
                "Laplacian Sharpness",
                "Variance of a 3×3 Laplacian filter. Drops with blur/resampling; spikes with unsharp-mask halos.",
            );

            let block_col = if cur.blockiness >= 1.35 {
                DECAY_TEXT
            } else {
                TEXT
            };
            let block_resp = kv_row(
                ui,
                "8px Blockiness",
                &format!("{:.2}", cur.blockiness),
                block_col,
            );
            theme::with_hint(
                block_resp,
                hints_enabled,
                "8px DCT Blockiness",
                "Ratio of pixel jump across 8px JPEG macroblock boundaries vs interior pixels. Values ≥ 1.35 indicate visible blocking.",
            );

            let peak_col = if cur.peak_blockiness >= 1.35 {
                DECAY_TEXT
            } else {
                TEXT
            };
            let peak_resp = kv_row(
                ui,
                "Peak Grid",
                &format!("{:.2} @ {}px", cur.peak_blockiness, cur.peak_block_period),
                peak_col,
            );
            theme::with_hint(
                peak_resp,
                hints_enabled,
                "Peak Block Period",
                "Detects stretched JPEG grids after rescaling (e.g. 12px period when an 8px grid is upscaled 1.5×).",
            );
        });
    (jumped_step, dqt_interaction)
}

fn draw_decay_sparkline(
    ui: &mut Ui,
    history: &OpStack,
    current_ssim: Option<f64>,
    hints_enabled: bool,
) -> Option<usize> {
    let mut points: Vec<(usize, f64)> = vec![(0, 100.0)];
    for (idx, op) in history.all().iter().enumerate() {
        if op.enabled {
            if let Some(s) = op.cumulative_ssim2.or(op.report.ssimulacra2) {
                points.push((idx + 1, s.clamp(0.0, 100.0)));
            }
        }
    }
    if points.len() == 1 {
        if let Some(s) = current_ssim {
            let clamped = s.clamp(0.0, 100.0);
            if (clamped - 100.0).abs() > 0.05 {
                points.push((history.cursor(), clamped));
            }
        }
    }

    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click_and_drag());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BG_CANVAS);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0_f32, LINE), StrokeKind::Inside);

    for threshold in [70.0_f32, 40.0_f32] {
        let y = rect.bottom() - (threshold / 100.0) * rect.height();
        painter.hline(
            rect.x_range(),
            y,
            Stroke::new(
                1.0_f32,
                Color32::from_rgba_unmultiplied(0x2d, 0x2d, 0x35, 110),
            ),
        );
    }

    let mut jumped: Option<usize> = None;
    if points.len() >= 2 {
        let n = (points.len() - 1) as f32;
        let coords: Vec<(usize, Pos2)> = points
            .iter()
            .enumerate()
            .map(|(i, &(step_idx, v))| {
                let x = rect.left() + 4.0 + (i as f32 / n) * (rect.width() - 8.0);
                let y = rect.bottom() - 3.0 - (v as f32 / 100.0) * (rect.height() - 6.0);
                (step_idx, Pos2::new(x, y))
            })
            .collect();

        // Subtle purple area fill under curve
        let fill_col = Color32::from_rgba_unmultiplied(0x7e, 0x5f, 0xbf, 36);
        for w in coords.windows(2) {
            let quad = vec![
                w[0].1,
                w[1].1,
                Pos2::new(w[1].1.x, rect.bottom() - 1.0),
                Pos2::new(w[0].1.x, rect.bottom() - 1.0),
            ];
            painter.add(egui::Shape::convex_polygon(quad, fill_col, Stroke::NONE));
            painter.line_segment([w[0].1, w[1].1], Stroke::new(1.5_f32, DECAY_TEXT));
        }

        // Active cursor playhead
        let cur_step = history.cursor();
        if let Some((_, pos)) = coords
            .iter()
            .find(|(s, _)| *s == cur_step)
            .or_else(|| coords.last())
        {
            painter.vline(
                pos.x,
                rect.y_range(),
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(0xe8, 0xe8, 0xea, 140),
                ),
            );
            painter.circle_filled(*pos, 2.5, TEXT);
        }

        if (resp.clicked() || resp.dragged()) && !history.all().is_empty() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let t =
                    ((pos.x - (rect.left() + 4.0)) / (rect.width() - 8.0).max(1.0)).clamp(0.0, 1.0);
                let idx = (t * n).round() as usize;
                if let Some(&(step_idx, _)) = coords.get(idx) {
                    if step_idx != cur_step {
                        jumped = Some(step_idx);
                    }
                }
            }
        }
    } else {
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Decay curve appears after step 1",
            FontId::new(9.5, FontFamily::Proportional),
            TEXT_OFF,
        );
    }

    theme::with_hint(
        resp,
        hints_enabled,
        "Decay Sparkline",
        "Plots cumulative SSIMULACRA2 loss across your Chain. Click or drag directly along the curve to jump to any step.",
    );
    jumped
}

fn draw_dqt_heatmap(
    ui: &mut Ui,
    q_luma: Option<u8>,
    delta_mode: bool,
    dqt_bias: &mut [f32; 64],
    hints_enabled: bool,
) -> DqtInteraction {
    let q = q_luma.unwrap_or(82);
    let table = build_luma_dqt(q, dqt_bias);
    let sum: u32 = table.iter().map(|&v| v as u32).sum();
    let mean = sum / 64;
    let has_custom = dqt_bias.iter().any(|&b| b > 0.001);

    let grid_side = 112.0_f32;
    let cell = grid_side / 8.0;
    let mut hovered_cell: Option<(usize, usize, u16, i32)> = None;
    let mut out = DqtInteraction::default();

    // Top row: 112x112 matrix on left + flush 112px telemetry column on right
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let (rect, resp) =
            ui.allocate_exact_size(Vec2::splat(grid_side), Sense::click_and_drag());
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, BG_CANVAS);

        let shift_held = ui.input(|i| i.modifiers.shift);
        let right_down = ui.input(|i| i.pointer.secondary_down());
        out.dragging = resp.dragged();
        if resp.drag_stopped() {
            out.finished = true;
        }
        if resp.clicked() || resp.dragged() || resp.secondary_clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                if rect.contains(pos) {
                    let col = (((pos.x - rect.left()) / cell).floor() as i32).clamp(0, 7);
                    let row = (((pos.y - rect.top()) / cell).floor() as i32).clamp(0, 7);
                    let erase = shift_held || right_down || resp.secondary_clicked();
                    for dr in -1i32..=1 {
                        for dc in -1i32..=1 {
                            let nr = row + dr;
                            let nc = col + dc;
                            if !(0..8).contains(&nr) || !(0..8).contains(&nc) {
                                continue;
                            }
                            let idx = (nr as usize) * 8 + (nc as usize);
                            let dist = dr.abs() + dc.abs();
                            let weight = match dist {
                                0 => 1.0_f32,
                                1 => 0.65_f32,
                                _ => 0.35_f32,
                            };
                            let next = if erase {
                                (dqt_bias[idx] - weight).max(0.0)
                            } else {
                                (dqt_bias[idx] + weight).min(1.0)
                            };
                            if (next - dqt_bias[idx]).abs() > 0.001 {
                                dqt_bias[idx] = next;
                                out.changed = true;
                            }
                        }
                    }
                    if resp.clicked() || resp.secondary_clicked() {
                        out.finished = true;
                    }
                }
            }
        }

        let hover_pos = resp.hover_pos();
        for row in 0..8usize {
            for col in 0..8usize {
                let idx = row * 8 + col;
                let val = table[idx];
                let diff = val as i32 - IJG_LUMA_BASE[idx] as i32;
                let norm = if delta_mode {
                    (diff.abs() as f32 / 140.0).clamp(0.0, 1.0)
                } else {
                    ((val as f32).ln() / 255.0_f32.ln()).clamp(0.0, 1.0)
                };
                let (r, g, b) = if delta_mode && diff < 0 {
                    (
                        (0x13 as f32 + norm * 50.0) as u8,
                        (0x13 as f32 + norm * 55.0) as u8,
                        (0x16 as f32 + norm * 65.0) as u8,
                    )
                } else if dqt_bias[idx] > 0.01 {
                    let boost = dqt_bias[idx].clamp(0.0, 1.0);
                    (
                        (0x4a as f32 + boost * (0xb6 - 0x4a) as f32) as u8,
                        (0x3a as f32 + boost * (0x98 - 0x3a) as f32) as u8,
                        (0x78 as f32 + boost * (0xf8 - 0x78) as f32) as u8,
                    )
                } else {
                    (
                        (0x14 as f32 + norm * (0x6e - 0x14) as f32) as u8,
                        (0x14 as f32 + norm * (0x5a - 0x14) as f32) as u8,
                        (0x18 as f32 + norm * (0x9e - 0x18) as f32) as u8,
                    )
                };
                let c_rect = Rect::from_min_size(
                    Pos2::new(
                        rect.left() + col as f32 * cell,
                        rect.top() + row as f32 * cell,
                    ),
                    Vec2::splat(cell - 1.0),
                );
                painter.rect_filled(c_rect, 0.0, Color32::from_rgb(r, g, b));
                if let Some(hp) = hover_pos {
                    if c_rect.contains(hp) {
                        hovered_cell = Some((col, row, val, diff));
                        painter.rect_stroke(
                            c_rect,
                            0.0,
                            Stroke::new(1.2_f32, TEXT),
                            StrokeKind::Inside,
                        );
                    }
                }
            }
        }
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, LINE_STRONG),
            StrokeKind::Outside,
        );

        theme::with_hint(
            resp,
            hints_enabled,
            "Playable 8×8 Luma DQT Matrix",
            "Drag across cells to crush specific DCT frequencies live (top-left = 8×8 blocks, bottom-right = blur/ringing). Right-click or Shift-drag to erase.",
        );

        // Right telemetry column locked to exact 112px height (flush top & bottom with grid)
        ui.allocate_ui_with_layout(
            Vec2::new(ui.available_width(), grid_side),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(if delta_mode {
                            "8×8 VS Q50"
                        } else {
                            "8×8 LUMA DQT"
                        })
                        .size(9.5)
                        .family(theme::bold_family())
                        .color(TEXT_DIM),
                    )
                    .truncate(),
                );
                ui.add_space(4.0);

                if let Some((u, v, div, diff)) = hovered_cell {
                    let kind = if u == 0 && v == 0 { "DC" } else { "AC" };
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("{} ({},{})", kind, u, v))
                                .size(14.0)
                                .family(theme::bold_family())
                                .color(TEXT),
                        )
                        .truncate(),
                    );
                    let div_str = if delta_mode {
                        format!("div {} ({:+})", div, diff)
                    } else {
                        format!("div = {}", div)
                    };
                    ui.add(
                        egui::Label::new(RichText::new(div_str).size(FS_SM).color(DECAY_TEXT))
                            .truncate(),
                    );
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("Mean {}", mean))
                                .size(14.0)
                                .family(theme::bold_family())
                                .color(if has_custom { DECAY_TEXT } else { TEXT }),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new(format!("DC {} · AC {}", table[0], table[63]))
                                .size(FS_SM)
                                .color(TEXT_DIM),
                        )
                        .truncate(),
                    );
                }

                // Bottom-anchored micro legend (flush with bottom of 8x8 matrix)
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add(
                        egui::Label::new(
                            RichText::new("R-click / Shift erase")
                                .size(9.5)
                                .color(TEXT_OFF),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("AC · Fine / Blur")
                                .size(9.5)
                                .color(TEXT_DIM),
                        )
                        .truncate(),
                    );
                    ui.add(
                        egui::Label::new(
                            RichText::new("DC · Coarse / Blocky")
                                .size(9.5)
                                .color(TEXT_DIM),
                        )
                        .truncate(),
                    );
                });
            },
        );
    });

    // Bottom row: full-width flush 3-segment Swiss action bar [ Blocky | Blur | Reset ]
    ui.add_space(8.0);
    let total_w = ui.available_width();
    let seg_h = 24.0_f32;
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, seg_h), Sense::hover());
    let seg_w = total_w / 3.0;
    let segments = [
        (
            "Blocky",
            true,
            "Crush low-frequency DCT cells (heavy 8×8 blocks)",
        ),
        (
            "Blur",
            true,
            "Crush high-frequency DCT cells (ringing & detail loss)",
        ),
        ("Reset", has_custom, "Reset custom DQT frequency bias"),
    ];
    for (idx, (label, enabled, tip)) in segments.iter().enumerate() {
        let seg_rect = Rect::from_min_size(
            Pos2::new(bar_rect.left() + idx as f32 * seg_w, bar_rect.top()),
            Vec2::new(seg_w, seg_h),
        );
        let sense = if *enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let sresp = ui
            .interact(seg_rect, ui.id().with(("dqt_seg", idx)), sense)
            .on_hover_text(*tip);
        let hovered = *enabled && sresp.hovered();
        let fill = if hovered {
            BG_CONTROL
        } else if idx == 2 && has_custom {
            DECAY_MUTED
        } else {
            BG_SURFACE
        };
        ui.painter().rect_filled(seg_rect, 0.0, fill);
        let fg = if !*enabled {
            TEXT_OFF
        } else if idx == 2 && has_custom {
            DECAY_TEXT
        } else if hovered {
            TEXT
        } else {
            TEXT_MID
        };
        ui.painter().text(
            seg_rect.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::new(FS_SM, FontFamily::Proportional),
            fg,
        );
        if idx > 0 {
            ui.painter().vline(
                seg_rect.left(),
                seg_rect.y_range(),
                Stroke::new(1.0_f32, LINE),
            );
        }
        if *enabled && sresp.clicked() {
            match idx {
                0 => {
                    *dqt_bias = [0.0; 64];
                    for r in 0..4 {
                        for c in 0..4 {
                            dqt_bias[r * 8 + c] = 1.0;
                        }
                    }
                }
                1 => {
                    *dqt_bias = [0.0; 64];
                    for r in 0..8 {
                        for c in 0..8 {
                            if r + c >= 3 {
                                dqt_bias[r * 8 + c] = 1.0;
                            }
                        }
                    }
                }
                _ => {
                    *dqt_bias = [0.0; 64];
                }
            }
            out.changed = true;
            out.finished = true;
        }
    }
    ui.painter().rect_stroke(
        bar_rect,
        0.0,
        Stroke::new(1.0_f32, LINE),
        StrokeKind::Inside,
    );

    out
}
fn kv_row(ui: &mut Ui, label: &str, value: &str, value_color: Color32) -> egui::Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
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
        value_color,
    );
    painter.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, LINE),
    );
    resp
}

fn three_col_header(ui: &mut Ui, baseline_label: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 18.0), Sense::hover());
    let painter = ui.painter();
    let baseline_right = rect.left() + rect.width() * 0.50;
    painter.text(
        egui::pos2(baseline_right, rect.center().y),
        Align2::RIGHT_CENTER,
        baseline_label,
        FontId::new(FS_SM, FontFamily::Proportional),
        TEXT_DIM,
    );
    painter.text(
        egui::pos2(rect.right(), rect.center().y),
        Align2::RIGHT_CENTER,
        "Curr",
        FontId::new(FS_SM, FontFamily::Proportional),
        TEXT_DIM,
    );
}

fn three_col_row(
    ui: &mut Ui,
    label: &str,
    baseline_value: &str,
    current_value: &str,
    current_color: Color32,
) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 22.0), Sense::hover());
    let painter = ui.painter();
    let baseline_right = rect.left() + rect.width() * 0.50;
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
}

fn fmt_qf(r: &ForensicReport) -> String {
    match (r.q_luma, r.q_chroma) {
        (Some(y), Some(c)) => format!("Y {} / C {}", y, c),
        (Some(y), None) => format!("Y {} / —", y),
        _ => "—".to_string(),
    }
}

fn fmt_scan(r: &ForensicReport) -> &'static str {
    match r.progressive {
        Some(true) => "Progressive",
        Some(false) => "Baseline",
        None => "—",
    }
}
