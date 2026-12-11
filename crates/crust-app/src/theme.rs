//! Flat, minimalist Swiss darkroom theme: pure black/gray chrome, muted dark purple strictly for decay.

use std::sync::Arc;

use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response,
    RichText, Shadow, Stroke, TextStyle, Ui, Visuals,
};

pub const BG_CANVAS: Color32 = Color32::from_rgb(0x05, 0x05, 0x05);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0c);
pub const BG_SURFACE: Color32 = Color32::from_rgb(0x13, 0x13, 0x16);
pub const BG_CONTROL: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x20);
pub const LINE: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x20);
pub const LINE_STRONG: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x35);
pub const TEXT: Color32 = Color32::from_rgb(0xe8, 0xe8, 0xea);
pub const TEXT_MID: Color32 = Color32::from_rgb(0xa3, 0xa3, 0xad);
pub const TEXT_DIM: Color32 = Color32::from_rgb(0x68, 0x68, 0x73);
pub const TEXT_OFF: Color32 = Color32::from_rgb(0x44, 0x44, 0x4d);

/// Muted dark purple reserved strictly for decay & degradation signals.
pub const DECAY: Color32 = Color32::from_rgb(0x7e, 0x5f, 0xbf);
pub const DECAY_TEXT: Color32 = Color32::from_rgb(0x9d, 0x82, 0xd6);
pub const DECAY_MUTED: Color32 = Color32::from_rgba_premultiplied(0x1c, 0x15, 0x2a, 0xff);
pub const DANGER: Color32 = Color32::from_rgb(0xc4, 0x4b, 0x4b);

pub const FS: f32 = 12.0;
pub const FS_SM: f32 = 10.5;
pub const FS_HERO: f32 = 28.0;
pub const WORDMARK_FS: f32 = 14.0;

pub const TOP_BAR_H: f32 = 40.0;
pub const BOTTOM_BAR_H: f32 = 38.0;
pub const FOOTER_H: f32 = 50.0;
pub const RAIL_W: f32 = 268.0;
pub const RAIL_W_COMPACT: f32 = 224.0;
pub const INSPECTOR_W: f32 = 280.0;
pub const INSPECTOR_BREAKPOINT: f32 = 1080.0;
pub const TOP_BAR_COMPACT_BREAKPOINT: f32 = 980.0;

pub fn medium_family() -> FontFamily {
    FontFamily::Name("plex-medium".into())
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("plex-bold".into())
}

pub fn dim(text: impl Into<String>) -> RichText {
    RichText::new(text).size(FS).color(TEXT_DIM)
}

pub fn section_label(ui: &mut Ui, num: Option<&str>, title: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        if let Some(n) = num {
            ui.label(
                RichText::new(n)
                    .size(FS_SM)
                    .family(medium_family())
                    .color(TEXT_OFF),
            );
        }
        ui.label(
            RichText::new(title.to_uppercase())
                .size(FS_SM)
                .family(bold_family())
                .color(TEXT_DIM),
        );
    });
}

/// Paints a crisp vector `(i)` info circle icon (zero Unicode tofu).
pub fn paint_info_icon(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    bg_fill: Color32,
    ring_color: Color32,
    fg_color: Color32,
) {
    painter.circle_filled(center, radius, bg_fill);
    painter.circle_stroke(center, radius, Stroke::new(1.0_f32, ring_color));
    // Dot of 'i'
    let dot_r = (radius * 0.16).max(0.9);
    painter.circle_filled(
        egui::pos2(center.x, center.y - radius * 0.42),
        dot_r,
        fg_color,
    );
    // Stem of 'i'
    let stem_w = (radius * 0.24).max(1.2);
    painter.line_segment(
        [
            egui::pos2(center.x, center.y - radius * 0.1),
            egui::pos2(center.x, center.y + radius * 0.48),
        ],
        Stroke::new(stem_w, fg_color),
    );
}

/// Top-bar icon toggle button for Hover-Hint Mode using a crisp vector `(i)` glyph.
pub fn info_icon_toggle(ui: &mut Ui, active: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 24.0), egui::Sense::click());
    let painter = ui.painter();
    let fill = if active {
        DECAY_MUTED
    } else if resp.hovered() {
        BG_CONTROL
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        DECAY
    } else if resp.hovered() {
        LINE_STRONG
    } else {
        LINE
    };
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    let fg = if active {
        DECAY_TEXT
    } else if resp.hovered() {
        TEXT
    } else {
        TEXT_MID
    };
    paint_info_icon(painter, rect.center(), 6.0, Color32::TRANSPARENT, fg, fg);
    resp
}

fn icon_button_frame(
    ui: &mut Ui,
    enabled: bool,
    danger_hover: bool,
) -> (egui::Rect, Response, Color32) {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 24.0), sense);
    let hovered = enabled && resp.hovered();
    let painter = ui.painter();
    let fill = if hovered {
        BG_CONTROL
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if hovered {
        if danger_hover {
            DANGER
        } else {
            LINE_STRONG
        }
    } else {
        LINE
    };
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, stroke),
        egui::StrokeKind::Inside,
    );
    let fg = if !enabled {
        TEXT_OFF
    } else if hovered {
        if danger_hover {
            DANGER
        } else {
            TEXT
        }
    } else {
        TEXT_MID
    };
    (rect, resp, fg)
}

/// Crisp vector Undo icon button (curved counter-clockwise arrow).
pub fn undo_icon_button(ui: &mut Ui, enabled: bool) -> Response {
    let (rect, resp, fg) = icon_button_frame(ui, enabled, false);
    let painter = ui.painter();
    let c = rect.center();
    let st = Stroke::new(1.35_f32, fg);
    // Arrow head pointing left at top-left
    painter.line_segment(
        [
            egui::pos2(c.x - 1.8, c.y - 4.8),
            egui::pos2(c.x - 4.8, c.y - 2.0),
        ],
        st,
    );
    painter.line_segment(
        [
            egui::pos2(c.x - 4.8, c.y - 2.0),
            egui::pos2(c.x - 1.8, c.y + 0.8),
        ],
        st,
    );
    // Curved tail going right then curving down-left
    let pts = vec![
        egui::pos2(c.x - 4.4, c.y - 2.0),
        egui::pos2(c.x + 1.8, c.y - 2.0),
        egui::pos2(c.x + 4.2, c.y - 0.8),
        egui::pos2(c.x + 4.6, c.y + 1.4),
        egui::pos2(c.x + 3.6, c.y + 3.4),
        egui::pos2(c.x + 1.4, c.y + 4.2),
        egui::pos2(c.x - 1.8, c.y + 4.2),
    ];
    painter.add(egui::Shape::line(pts, st));
    resp
}

/// Crisp vector Redo icon button (curved clockwise arrow).
pub fn redo_icon_button(ui: &mut Ui, enabled: bool) -> Response {
    let (rect, resp, fg) = icon_button_frame(ui, enabled, false);
    let painter = ui.painter();
    let c = rect.center();
    let st = Stroke::new(1.35_f32, fg);
    // Arrow head pointing right at top-right
    painter.line_segment(
        [
            egui::pos2(c.x + 1.8, c.y - 4.8),
            egui::pos2(c.x + 4.8, c.y - 2.0),
        ],
        st,
    );
    painter.line_segment(
        [
            egui::pos2(c.x + 4.8, c.y - 2.0),
            egui::pos2(c.x + 1.8, c.y + 0.8),
        ],
        st,
    );
    // Curved tail going left then curving down-right
    let pts = vec![
        egui::pos2(c.x + 4.4, c.y - 2.0),
        egui::pos2(c.x - 1.8, c.y - 2.0),
        egui::pos2(c.x - 4.2, c.y - 0.8),
        egui::pos2(c.x - 4.6, c.y + 1.4),
        egui::pos2(c.x - 3.6, c.y + 3.4),
        egui::pos2(c.x - 1.4, c.y + 4.2),
        egui::pos2(c.x + 1.8, c.y + 4.2),
    ];
    painter.add(egui::Shape::line(pts, st));
    resp
}

/// Crisp vector Trash icon button for clearing the loaded image.
pub fn trash_icon_button(ui: &mut Ui, enabled: bool) -> Response {
    let (rect, resp, fg) = icon_button_frame(ui, enabled, true);
    let painter = ui.painter();
    let c = rect.center();
    let st = Stroke::new(1.25_f32, fg);
    // Lid bar
    painter.line_segment(
        [
            egui::pos2(c.x - 5.0, c.y - 3.2),
            egui::pos2(c.x + 5.0, c.y - 3.2),
        ],
        st,
    );
    // Top handle
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(c.x - 2.0, c.y - 3.2),
            egui::pos2(c.x - 2.0, c.y - 5.2),
            egui::pos2(c.x + 2.0, c.y - 5.2),
            egui::pos2(c.x + 2.0, c.y - 3.2),
        ],
        st,
    ));
    // Bin body
    painter.add(egui::Shape::line(
        vec![
            egui::pos2(c.x - 3.8, c.y - 3.2),
            egui::pos2(c.x - 3.1, c.y + 5.0),
            egui::pos2(c.x + 3.1, c.y + 5.0),
            egui::pos2(c.x + 3.8, c.y - 3.2),
        ],
        st,
    ));
    // Inner ribs
    let rib = Stroke::new(1.0_f32, fg);
    painter.line_segment(
        [
            egui::pos2(c.x - 1.2, c.y - 1.0),
            egui::pos2(c.x - 1.0, c.y + 3.2),
        ],
        rib,
    );
    painter.line_segment(
        [
            egui::pos2(c.x + 1.2, c.y - 1.0),
            egui::pos2(c.x + 1.0, c.y + 3.2),
        ],
        rib,
    );
    resp
}

/// Shows a rich Swiss explanation tooltip AND paints a subtle `(i)` badge on the widget
/// when Hover-Hint Mode is enabled so users can immediately spot every hoverable control.
pub fn with_hint(response: Response, hints_enabled: bool, title: &str, body: &str) -> Response {
    if hints_enabled {
        let r = response.rect;
        if r.width() >= 12.0 && r.height() >= 10.0 {
            let badge_pos = if r.height() <= 21.0 {
                egui::pos2(r.right() + 7.0, r.center().y)
            } else {
                egui::pos2(r.right() - 1.0, r.top() + 1.0)
            };
            let painter = response.ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("crust_hint_badges"),
            ));
            let active_hover = response.hovered();
            paint_info_icon(
                &painter,
                badge_pos,
                4.3,
                if active_hover { DECAY } else { DECAY_MUTED },
                if active_hover { TEXT } else { DECAY_TEXT },
                if active_hover { TEXT } else { DECAY_TEXT },
            );
        }
        response.on_hover_ui(|ui| {
            ui.set_max_width(240.0);
            ui.label(
                RichText::new(title)
                    .size(11.0)
                    .family(bold_family())
                    .color(TEXT),
            );
            ui.add_space(2.0);
            ui.label(RichText::new(body).size(11.0).color(TEXT_MID));
        })
    } else {
        response
    }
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
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(FS_SM, FontFamily::Proportional),
    );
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

    style.spacing.item_spacing = egui::vec2(6.0, 6.0);
    style.spacing.button_padding = egui::vec2(8.0, 5.0);
    style.spacing.interact_size = egui::vec2(24.0, 24.0);
    style.spacing.icon_width = 12.0;
    style.spacing.icon_width_inner = 6.0;
    style.spacing.scroll = egui::style::ScrollStyle::thin();
    style.spacing.scroll.bar_width = 5.0;
    style.spacing.menu_margin = Margin::same(4);
    style.spacing.window_margin = Margin::ZERO;

    let mut visuals = Visuals::dark();
    visuals.panel_fill = BG_PANEL;
    visuals.window_fill = BG_PANEL;
    visuals.extreme_bg_color = BG_CANVAS;
    visuals.faint_bg_color = BG_SURFACE;
    visuals.code_bg_color = BG_SURFACE;
    visuals.window_corner_radius = CornerRadius::ZERO;
    visuals.menu_corner_radius = CornerRadius::ZERO;
    visuals.window_shadow = Shadow::NONE;
    visuals.popup_shadow = Shadow::NONE;
    visuals.window_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    visuals.window_highlight_topmost = false;
    visuals.selection.bg_fill = BG_CONTROL;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEXT);
    visuals.hyperlink_color = DECAY_TEXT;
    visuals.warn_fg_color = DECAY_TEXT;
    visuals.error_fg_color = DANGER;
    visuals.slider_trailing_fill = false;
    visuals.handle_shape = egui::style::HandleShape::Rect { aspect_ratio: 0.4 };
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
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_MID);
    visuals.widgets.inactive.corner_radius = CornerRadius::ZERO;
    visuals.widgets.inactive.expansion = 0.0;

    visuals.widgets.hovered.bg_fill = BG_CONTROL;
    visuals.widgets.hovered.weak_bg_fill = BG_CONTROL;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.hovered.corner_radius = CornerRadius::ZERO;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = BG_SURFACE;
    visuals.widgets.active.weak_bg_fill = BG_SURFACE;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.active.corner_radius = CornerRadius::ZERO;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = BG_SURFACE;
    visuals.widgets.open.weak_bg_fill = BG_SURFACE;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, LINE_STRONG);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);
    visuals.widgets.open.corner_radius = CornerRadius::ZERO;
    visuals.widgets.open.expansion = 0.0;

    style.visuals = visuals;
    ctx.set_style(style);
}

pub fn toggle(ui: &mut Ui, active: bool, label: &str) -> Response {
    let text = RichText::new(label)
        .size(11.5)
        .color(if active { TEXT } else { TEXT_DIM });
    let fill = if active {
        BG_SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, LINE_STRONG)
    } else {
        Stroke::NONE
    };
    let resp = ui.add(egui::Button::new(text).fill(fill).stroke(stroke));
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(resp.rect.left(), resp.rect.bottom() - 1.5),
                resp.rect.max,
            ),
            0.0,
            TEXT,
        );
    }
    resp
}

pub fn decay_toggle(ui: &mut Ui, active: bool, label: &str) -> Response {
    let text = RichText::new(label)
        .size(11.5)
        .color(if active { DECAY_TEXT } else { TEXT_DIM });
    let fill = if active {
        DECAY_MUTED
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, DECAY)
    } else {
        Stroke::new(1.0_f32, LINE)
    };
    ui.add(egui::Button::new(text).fill(fill).stroke(stroke))
}

pub fn tab_toggle(ui: &mut Ui, active: bool, label: &str) -> Response {
    let text = RichText::new(label)
        .size(11.5)
        .color(if active { TEXT } else { TEXT_MID });
    let fill = if active {
        BG_SURFACE
    } else {
        Color32::TRANSPARENT
    };
    let resp = ui.add(egui::Button::new(text).fill(fill).stroke(Stroke::new(
        1.0_f32,
        if active { LINE_STRONG } else { LINE },
    )));
    if active {
        ui.painter().rect_filled(
            egui::Rect::from_min_max(
                egui::pos2(resp.rect.left(), resp.rect.bottom() - 1.5),
                resp.rect.max,
            ),
            0.0,
            TEXT,
        );
    }
    resp
}

/// Quiet, authoritative darkroom CTA button (zero loud orange).
pub fn primary_button(label: impl Into<String>, enabled: bool) -> egui::Button<'static> {
    let (fill, ink, stroke) = if enabled {
        (BG_SURFACE, TEXT, Stroke::new(1.0_f32, LINE_STRONG))
    } else {
        (BG_PANEL, TEXT_OFF, Stroke::new(1.0_f32, LINE))
    };
    egui::Button::new(
        RichText::new(label)
            .size(FS)
            .family(medium_family())
            .color(ink),
    )
    .fill(fill)
    .stroke(stroke)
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

pub fn draw_hairline_badge(
    painter: &egui::Painter,
    anchor: egui::Pos2,
    align: Align2,
    text: &str,
    alpha: u8,
) {
    let font = FontId::new(10.0, bold_family());
    let text_col = Color32::from_rgba_unmultiplied(TEXT_MID.r(), TEXT_MID.g(), TEXT_MID.b(), alpha);
    let galley = painter.layout_no_wrap(text.to_string(), font, text_col);
    let pad = egui::vec2(7.0, 3.0);
    let size = galley.size() + pad * 2.0;
    let rect = match align {
        Align2::RIGHT_TOP => {
            egui::Rect::from_min_size(egui::pos2(anchor.x - size.x, anchor.y), size)
        }
        _ => egui::Rect::from_min_size(anchor, size),
    };
    painter.rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(0x05, 0x05, 0x05, (alpha as f32 * 0.85) as u8),
    );
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(0xff, 0xff, 0xff, (alpha as f32 * 0.14) as u8),
        ),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, text_col);
}

/// Crisp 1px vertical hairline divider for top/bottom studio bars.
pub fn vsep(ui: &mut Ui, height: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(5.0, height), egui::Sense::hover());
    ui.painter()
        .vline(rect.center().x, rect.y_range(), Stroke::new(1.0_f32, LINE));
}

/// Paints a crisp 6x3 vector down-caret inside the right side of a menu button (zero Unicode tofu).
pub fn paint_down_caret(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let pts = vec![
        egui::pos2(center.x - 3.0, center.y - 1.5),
        egui::pos2(center.x + 3.0, center.y - 1.5),
        egui::pos2(center.x, center.y + 2.0),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Paints a crisp 6x8 vector Play triangle (zero Unicode tofu).
pub fn paint_play_icon(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    let pts = vec![
        egui::pos2(center.x - 2.5, center.y - 4.0),
        egui::pos2(center.x + 3.5, center.y),
        egui::pos2(center.x - 2.5, center.y + 4.0),
    ];
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Paints a crisp 7x7 vector Stop square (zero Unicode tofu).
pub fn paint_stop_icon(painter: &egui::Painter, center: egui::Pos2, color: Color32) {
    painter.rect_filled(
        egui::Rect::from_center_size(center, egui::vec2(7.0, 7.0)),
        0.0,
        color,
    );
}

/// Flat Swiss bordered option card (replaces default circular radio buttons).
pub fn option_card(ui: &mut Ui, active: bool, title: &str, meta: &str) -> Response {
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 28.0), egui::Sense::click());
    let painter = ui.painter();
    let fill = if active {
        BG_SURFACE
    } else if resp.hovered() {
        BG_CONTROL
    } else {
        BG_CANVAS
    };
    let stroke_col = if active || resp.hovered() {
        LINE_STRONG
    } else {
        LINE
    };
    painter.rect_filled(rect, 0.0, fill);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, stroke_col),
        egui::StrokeKind::Inside,
    );
    if active {
        painter.rect_filled(
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + 2.0, rect.bottom())),
            0.0,
            TEXT,
        );
    }
    let meta_reserve = if meta.is_empty() { 8.0 } else { 72.0 };
    let title_clip = egui::Rect::from_min_max(
        rect.min,
        egui::pos2(
            (rect.right() - meta_reserve).max(rect.left() + 40.0),
            rect.max.y,
        ),
    );
    painter.with_clip_rect(title_clip).text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        FontId::new(
            11.5,
            if active {
                medium_family()
            } else {
                FontFamily::Proportional
            },
        ),
        if active { TEXT } else { TEXT_MID },
    );
    if !meta.is_empty() {
        painter.with_clip_rect(rect).text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            meta,
            FontId::new(10.0, FontFamily::Proportional),
            if active { TEXT_DIM } else { TEXT_OFF },
        );
    }
    resp
}

/// Full-width flat Swiss segmented control (evenly divides available width with zero overflow).
pub fn segmented_bar<T: Copy + PartialEq>(
    ui: &mut Ui,
    current: &mut T,
    items: &[(T, &str)],
    height: f32,
) -> Response {
    let n = items.len().max(1);
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, BG_CANVAS);
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0_f32, LINE),
        egui::StrokeKind::Inside,
    );

    let cell_w = rect.width() / n as f32;
    let hovered = resp.hover_pos().and_then(|p| {
        if rect.contains(p) {
            Some(
                ((p.x - rect.left()) / cell_w)
                    .floor()
                    .clamp(0.0, (n - 1) as f32) as usize,
            )
        } else {
            None
        }
    });

    for (i, &(val, label)) in items.iter().enumerate() {
        let cell = egui::Rect::from_min_size(
            egui::pos2(rect.left() + i as f32 * cell_w, rect.top()),
            egui::vec2(cell_w, rect.height()),
        );
        let active = *current == val;
        if active {
            painter.rect_filled(cell, 0.0, BG_SURFACE);
            painter.rect_filled(
                egui::Rect::from_min_max(egui::pos2(cell.left(), cell.bottom() - 1.5), cell.max),
                0.0,
                TEXT,
            );
        } else if hovered == Some(i) {
            painter.rect_filled(cell, 0.0, BG_CONTROL);
        }
        if i > 0 {
            painter.vline(cell.left(), cell.y_range(), Stroke::new(1.0_f32, LINE));
        }
        painter.with_clip_rect(cell).text(
            cell.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::new(
                11.0,
                if active {
                    medium_family()
                } else {
                    FontFamily::Proportional
                },
            ),
            if active { TEXT } else { TEXT_DIM },
        );
    }

    if resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let idx = ((pos.x - rect.left()) / cell_w)
                .floor()
                .clamp(0.0, (n - 1) as f32) as usize;
            *current = items[idx].0;
        }
    }
    resp
}
