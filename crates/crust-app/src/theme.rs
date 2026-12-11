//! Flat, minimalist Swiss theme: one sans-serif family, one accent, strict grid.

use std::sync::Arc;

use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response,
    RichText, Shadow, Stroke, TextStyle, Ui, Visuals,
};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x18, 0x18, 0x18);
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x24, 0x24, 0x24);
pub const LINE: Color32 = Color32::from_rgb(0x2e, 0x2e, 0x2e);
pub const TEXT: Color32 = Color32::from_rgb(0xf0, 0xf0, 0xf0);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x8a, 0x8a, 0x8a);
pub const TEXT_OFF: Color32 = Color32::from_rgb(0x55, 0x55, 0x55);
pub const ACCENT: Color32 = Color32::from_rgb(0xe8, 0x9b, 0x2d);
pub const ACCENT_INK: Color32 = Color32::from_rgb(0x11, 0x11, 0x11);
pub const DANGER: Color32 = Color32::from_rgb(0xd9, 0x44, 0x3a);

pub const FS: f32 = 12.0;
pub const WORDMARK_FS: f32 = 14.0;

pub const TOP_BAR_H: f32 = 40.0;
pub const HEADER_H: f32 = 32.0;
pub const STATUS_H: f32 = 24.0;
pub const FOOTER_H: f32 = 52.0;
pub const RAIL_W: f32 = 240.0;
pub const RAIL_W_COMPACT: f32 = 216.0;
pub const INSPECTOR_W: f32 = 240.0;
pub const INSPECTOR_BREAKPOINT: f32 = 1120.0;
pub const TOP_BAR_COMPACT_BREAKPOINT: f32 = 1100.0;

pub fn medium_family() -> FontFamily {
    FontFamily::Name("plex-medium".into())
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("plex-bold".into())
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text).size(FS).color(TEXT_DIM)
}

pub fn apply(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let proportional_fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    fonts.font_data.insert(
        "plex-regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBMPlexSans-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "plex-medium".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBMPlexSans-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "plex-bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBMPlexSans-Bold.ttf"
        ))),
    );

    let mut sans = vec!["plex-regular".to_owned()];
    sans.extend(proportional_fallback.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Proportional, sans.clone());
    fonts.families.insert(FontFamily::Monospace, sans);

    let mut medium_family_fonts = vec!["plex-medium".to_owned()];
    medium_family_fonts.extend(proportional_fallback.iter().cloned());
    fonts.families.insert(medium_family(), medium_family_fonts);

    let mut bold_family_fonts = vec!["plex-bold".to_owned()];
    bold_family_fonts.extend(proportional_fallback.iter().cloned());
    fonts.families.insert(bold_family(), bold_family_fonts);

    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.animation_time = 0.0;
    style
        .text_styles
        .insert(TextStyle::Small, FontId::new(FS, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(FS, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(FS, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(FS, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::new(FS, medium_family()));

    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(8.0, 6.0);
    style.spacing.interact_size = egui::vec2(24.0, 24.0);
    style.spacing.icon_width = 12.0;
    style.spacing.icon_width_inner = 6.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.spacing.scroll.bar_width = 6.0;
    style.spacing.menu_margin = Margin::same(4);
    style.spacing.window_margin = Margin::ZERO;

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = BG_CONTROL;
    visuals.code_bg_color = BG_CONTROL;
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    visuals.window_shadow = Shadow::NONE;
    visuals.popup_shadow = Shadow::NONE;
    visuals.window_stroke = Stroke::new(1.0_f32, LINE);
    visuals.window_highlight_topmost = false;
    visuals.selection.bg_fill = BG_CONTROL;
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.hyperlink_color = ACCENT;
    visuals.warn_fg_color = ACCENT;
    visuals.error_fg_color = DANGER;
    visuals.slider_trailing_fill = false;
    visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.5 };
    visuals.striped = false;
    visuals.indent_has_left_vline = false;
    visuals.collapsing_header_frame = false;
    visuals.button_frame = true;
    visuals.image_loading_spinners = false;
    visuals.interact_cursor = None;

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::ZERO;
    visuals.widgets.noninteractive.expansion = 0.0;

    visuals.widgets.inactive.bg_fill = BG_PANEL;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.inactive.corner_radius = CornerRadius::ZERO;
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = BG_CONTROL;
    visuals.widgets.hovered.weak_bg_fill = BG_CONTROL;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::ZERO;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = BG_CONTROL;
    visuals.widgets.active.weak_bg_fill = BG_CONTROL;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::ZERO;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = BG_CONTROL;
    visuals.widgets.open.weak_bg_fill = BG_CONTROL;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, LINE);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::ZERO;
    visuals.widgets.open.expansion = 0.0;

    style.visuals = visuals;
    ctx.set_style(style);
}

pub fn panel_header(ui: &mut Ui, title: &str) {
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, HEADER_H), egui::Sense::hover());
    ui.painter().text(
        egui::pos2(rect.left() + 16.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(FS, medium_family()),
        TEXT,
    );
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0_f32, LINE),
    );
}

pub fn toggle(ui: &mut Ui, active: bool, label: &str) -> Response {
    let text = RichText::new(label)
        .size(FS)
        .color(if active { TEXT } else { TEXT_DIM });
    let fill = if active {
        BG_CONTROL
    } else {
        Color32::TRANSPARENT
    };
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, LINE)),
    )
}

pub fn tab_toggle(ui: &mut Ui, active: bool, label: &str) -> Response {
    let response = toggle(ui, active, label);
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(response.rect.left(), response.rect.bottom() - 2.0),
                response.rect.max,
            ),
            0.0,
            ACCENT,
        );
    }
    response
}

pub fn accent_button(label: impl Into<String>, enabled: bool) -> egui::Button<'static> {
    let (fill, ink) = if enabled {
        (ACCENT, ACCENT_INK)
    } else {
        (BG_CONTROL, TEXT_OFF)
    };
    egui::Button::new(
        RichText::new(label)
            .size(FS)
            .family(medium_family())
            .color(ink),
    )
    .fill(fill)
    .stroke(Stroke::NONE)
}

pub fn danger_button(label: impl Into<String>) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label)
            .size(FS)
            .family(medium_family())
            .color(TEXT),
    )
    .fill(DANGER)
    .stroke(Stroke::NONE)
}
