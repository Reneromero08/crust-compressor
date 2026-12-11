use egui::{
    Color32, FontFamily, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, Vec2,
};

use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum InspectMode {
    #[default]
    Normal,
    Diff,
    Ela,
}

pub struct CanvasState {
    pub zoom: f32,
    pub pan: Vec2,
    pub split_compare: bool,
    pub quad_mode: bool,
    pub split_ratio: f32,
    pub pixel_peep: bool,
    pub show_dct_grid: bool,
    pub inspect_mode: InspectMode,
    pub region_box_active: bool,
    pub region_rect: [f32; 4],
    dragging_split: bool,
    dragging_region: u8, // 0 = none, 1 = move, 2 = resize BR corner
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            split_compare: false,
            quad_mode: false,
            split_ratio: 0.5,
            pixel_peep: false,
            show_dct_grid: false,
            inspect_mode: InspectMode::Normal,
            region_box_active: false,
            region_rect: [0.22, 0.18, 0.56, 0.64],
            dragging_split: false,
            dragging_region: 0,
        }
    }
}

impl CanvasState {
    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.split_ratio = 0.5;
        self.dragging_split = false;
        self.dragging_region = 0;
    }

    pub fn zoom_by(&mut self, factor: f32) {
        self.zoom = (self.zoom * factor).clamp(0.15, 16.0);
    }

    /// Draws the darkroom stage (Normal, Split, or 2×2 Quad Audition).
    /// Returns normalized `(u, v)` image coordinates ONLY when `alt_held` is true
    /// and the pointer hovers over the image (opt-in Pixel Probe).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        compare_tex: Option<&TextureHandle>,
        processed_tex: Option<&TextureHandle>,
        diff_tex: Option<&TextureHandle>,
        ela_tex: Option<&TextureHandle>,
        left_label: &str,
        right_label: &str,
        flash_original: bool,
        loupe_active: bool,
        alt_held: bool,
    ) -> (Option<(f32, f32)>, bool) {
        let available = ui.available_rect_before_wrap();
        let (rect, response) = ui.allocate_exact_size(available.size(), Sense::click_and_drag());

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, theme::BG_CANVAS);

        let active_tex = if flash_original {
            compare_tex.or(processed_tex)
        } else {
            processed_tex.or(compare_tex)
        };
        let Some(display_tex) = active_tex else {
            let on_wayland =
                cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some();
            if on_wayland {
                painter.text(
                    egui::pos2(rect.center().x, rect.center().y - 10.0),
                    egui::Align2::CENTER_CENTER,
                    "Click Open, Paste (Ctrl+V), or Sample",
                    FontId::new(theme::FS, FontFamily::Proportional),
                    theme::TEXT_DIM,
                );
                painter.text(
                    egui::pos2(rect.center().x, rect.center().y + 12.0),
                    egui::Align2::CENTER_CENTER,
                    "Native Wayland: file DnD unavailable — relaunch without CRUST_WAYLAND=1",
                    FontId::new(theme::FS_SM, FontFamily::Proportional),
                    theme::TEXT_OFF,
                );
            } else {
                painter.text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "Drop an image, paste (Ctrl/Cmd+V), click Open, or click Sample",
                    FontId::new(theme::FS, FontFamily::Proportional),
                    theme::TEXT_DIM,
                );
            }
            return (None, false);
        };

        // 2×2 Quad Audition Mode (Original | Processed / Diff | ELA)
        if self.quad_mode && !flash_original {
            draw_quad_stage(
                &painter,
                rect,
                compare_tex.unwrap_or(display_tex),
                processed_tex.unwrap_or(display_tex),
                diff_tex.unwrap_or(display_tex),
                ela_tex.unwrap_or(display_tex),
                left_label,
                right_label,
            );
            return (None, false);
        }

        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.0 {
                let factor = (1.0 + scroll * 0.0018).clamp(0.75, 1.35);
                self.zoom_by(factor);
            }
        }

        let tex_size = display_tex.size_vec2();
        if tex_size.x <= 0.0 || tex_size.y <= 0.0 {
            return (None, false);
        }
        let fit_scale = (rect.width() / tex_size.x).min(rect.height() / tex_size.y) * 0.96;
        let scaled_size = tex_size * fit_scale * self.zoom;
        let img_center = rect.center() + self.pan;
        let img_rect = Rect::from_center_size(img_center, scaled_size);

        let divider_x = img_rect.left() + img_rect.width() * self.split_ratio;
        let can_split = !flash_original
            && self.split_compare
            && compare_tex.is_some()
            && processed_tex.is_some();
        let near_divider = can_split
            && response
                .hover_pos()
                .map(|p| (p.x - divider_x).abs() <= 24.0)
                .unwrap_or(false);

        let mut region_changed = false;
        let spot_rect = Rect::from_min_size(
            Pos2::new(
                img_rect.left() + self.region_rect[0] * img_rect.width(),
                img_rect.top() + self.region_rect[1] * img_rect.height(),
            ),
            Vec2::new(
                self.region_rect[2] * img_rect.width(),
                self.region_rect[3] * img_rect.height(),
            ),
        );
        let br_corner = spot_rect.right_bottom();
        let can_region = self.region_box_active && !flash_original && !self.quad_mode;
        let near_region_br = can_region
            && response
                .hover_pos()
                .map(|p| (p - br_corner).length() <= 14.0)
                .unwrap_or(false);
        let inside_region = can_region
            && response
                .hover_pos()
                .map(|p| spot_rect.contains(p))
                .unwrap_or(false);

        if near_divider || (self.dragging_split && response.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        } else if near_region_br || self.dragging_region == 2 {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        } else if inside_region || self.dragging_region == 1 {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        } else if alt_held && response.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        if response.drag_started() {
            self.dragging_split = can_split
                && response
                    .interact_pointer_pos()
                    .map(|p| (p.x - divider_x).abs() <= 24.0)
                    .unwrap_or(false);
            self.dragging_region = 0;
            if !self.dragging_split && can_region {
                if let Some(p) = response.interact_pointer_pos() {
                    if (p - br_corner).length() <= 14.0 {
                        self.dragging_region = 2;
                    } else if spot_rect.contains(p) {
                        self.dragging_region = 1;
                    }
                }
            }
        }

        if response.dragged() {
            if self.dragging_split {
                if let Some(pos) = response.interact_pointer_pos() {
                    self.split_ratio =
                        ((pos.x - img_rect.left()) / img_rect.width()).clamp(0.02, 0.98);
                }
            } else if self.dragging_region == 1 {
                let d = response.drag_delta();
                let dx = d.x / img_rect.width().max(1.0);
                let dy = d.y / img_rect.height().max(1.0);
                self.region_rect[0] =
                    (self.region_rect[0] + dx).clamp(0.0, 1.0 - self.region_rect[2]);
                self.region_rect[1] =
                    (self.region_rect[1] + dy).clamp(0.0, 1.0 - self.region_rect[3]);
                region_changed = true;
            } else if self.dragging_region == 2 {
                if let Some(pos) = response.interact_pointer_pos() {
                    let u =
                        ((pos.x - img_rect.left()) / img_rect.width().max(1.0)).clamp(0.05, 1.0);
                    let v =
                        ((pos.y - img_rect.top()) / img_rect.height().max(1.0)).clamp(0.05, 1.0);
                    self.region_rect[2] =
                        (u - self.region_rect[0]).clamp(0.08, 1.0 - self.region_rect[0]);
                    self.region_rect[3] =
                        (v - self.region_rect[1]).clamp(0.08, 1.0 - self.region_rect[1]);
                    region_changed = true;
                }
            } else {
                self.pan += response.drag_delta();
            }
        }

        if response.drag_stopped() {
            if self.dragging_region != 0 {
                region_changed = true;
            }
            self.dragging_split = false;
            self.dragging_region = 0;
        }

        let full_uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
        let show_badges = response.hovered()
            || self.dragging_split
            || flash_original
            || self.inspect_mode != InspectMode::Normal;

        if can_split {
            if let (Some(compare), Some(proc)) = (compare_tex, processed_tex) {
                let split_x = img_rect.left() + img_rect.width() * self.split_ratio;

                let left_rect =
                    Rect::from_min_max(img_rect.min, Pos2::new(split_x, img_rect.max.y));
                let left_uv =
                    Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(self.split_ratio, 1.0));
                painter.image(compare.id(), left_rect, left_uv, Color32::WHITE);

                let right_rect =
                    Rect::from_min_max(Pos2::new(split_x, img_rect.min.y), img_rect.max);
                let right_uv =
                    Rect::from_min_max(Pos2::new(self.split_ratio, 0.0), Pos2::new(1.0, 1.0));
                painter.image(proc.id(), right_rect, right_uv, Color32::WHITE);

                // Swiss darkroom 1px white divider + centered 5x30 grab handle
                painter.line_segment(
                    [
                        Pos2::new(split_x, img_rect.top()),
                        Pos2::new(split_x, img_rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 140)),
                );
                let handle_rect = Rect::from_center_size(
                    Pos2::new(
                        split_x,
                        img_rect
                            .center()
                            .y
                            .clamp(rect.top() + 24.0, rect.bottom() - 24.0),
                    ),
                    Vec2::new(5.0, 30.0),
                );
                painter.rect_filled(handle_rect, 0.0, theme::TEXT);
                painter.rect_stroke(
                    handle_rect,
                    0.0,
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(0, 0, 0, 180)),
                    StrokeKind::Outside,
                );

                let visible = img_rect.intersect(rect);
                if show_badges && visible.width() >= 120.0 && visible.height() >= 32.0 {
                    theme::draw_hairline_badge(
                        &painter,
                        Pos2::new(visible.left() + 10.0, visible.top() + 10.0),
                        egui::Align2::LEFT_TOP,
                        left_label,
                        230,
                    );
                    theme::draw_hairline_badge(
                        &painter,
                        Pos2::new(visible.right() - 10.0, visible.top() + 10.0),
                        egui::Align2::RIGHT_TOP,
                        right_label,
                        230,
                    );
                }
            } else {
                painter.image(display_tex.id(), img_rect, full_uv, Color32::WHITE);
            }
        } else {
            painter.image(display_tex.id(), img_rect, full_uv, Color32::WHITE);
            let visible = img_rect.intersect(rect);
            if show_badges && visible.width() >= 120.0 && visible.height() >= 32.0 {
                if flash_original {
                    theme::draw_hairline_badge(
                        &painter,
                        Pos2::new(visible.left() + 10.0, visible.top() + 10.0),
                        egui::Align2::LEFT_TOP,
                        "ORIGINAL (HOLD \\)",
                        240,
                    );
                } else if self.inspect_mode != InspectMode::Normal {
                    theme::draw_hairline_badge(
                        &painter,
                        Pos2::new(visible.right() - 10.0, visible.top() + 10.0),
                        egui::Align2::RIGHT_TOP,
                        right_label,
                        240,
                    );
                }
            }
        }

        // 8x8 DCT block boundary grid
        if self.show_dct_grid && (fit_scale * self.zoom) >= 1.5 {
            let px_step_x = (img_rect.width() / tex_size.x) * 8.0;
            let px_step_y = (img_rect.height() / tex_size.y) * 8.0;
            if px_step_x >= 4.0 && px_step_y >= 4.0 {
                let grid_stroke = Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(0x9d, 0x82, 0xd6, 95),
                );
                let mut x = img_rect.left() + px_step_x;
                while x < img_rect.right() {
                    if x >= rect.left() && x <= rect.right() {
                        painter.line_segment(
                            [
                                Pos2::new(x, img_rect.top().max(rect.top())),
                                Pos2::new(x, img_rect.bottom().min(rect.bottom())),
                            ],
                            grid_stroke,
                        );
                    }
                    x += px_step_x;
                }
                let mut y = img_rect.top() + px_step_y;
                while y < img_rect.bottom() {
                    if y >= rect.top() && y <= rect.bottom() {
                        painter.line_segment(
                            [
                                Pos2::new(img_rect.left().max(rect.left()), y),
                                Pos2::new(img_rect.right().min(rect.right()), y),
                            ],
                            grid_stroke,
                        );
                    }
                    y += px_step_y;
                }
            }
        }

        // Spotlight Region Mask overlay (draggable box restricting compression/fry)
        if can_region {
            let sr = Rect::from_min_size(
                Pos2::new(
                    img_rect.left() + self.region_rect[0] * img_rect.width(),
                    img_rect.top() + self.region_rect[1] * img_rect.height(),
                ),
                Vec2::new(
                    self.region_rect[2] * img_rect.width(),
                    self.region_rect[3] * img_rect.height(),
                ),
            );
            let shade = Color32::from_rgba_unmultiplied(5, 5, 5, 110);
            // 4 surrounding dim bands
            painter.rect_filled(
                Rect::from_min_max(img_rect.min, Pos2::new(img_rect.max.x, sr.top())),
                0.0,
                shade,
            );
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(img_rect.min.x, sr.bottom()), img_rect.max),
                0.0,
                shade,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(img_rect.min.x, sr.top()),
                    Pos2::new(sr.left(), sr.bottom()),
                ),
                0.0,
                shade,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(sr.right(), sr.top()),
                    Pos2::new(img_rect.max.x, sr.bottom()),
                ),
                0.0,
                shade,
            );
            painter.rect_stroke(
                sr,
                0.0,
                Stroke::new(1.5_f32, theme::DECAY_TEXT),
                StrokeKind::Inside,
            );
            // Bottom-right resize handle
            let handle = Rect::from_min_max(
                Pos2::new(sr.right() - 8.0, sr.bottom() - 8.0),
                sr.right_bottom(),
            );
            painter.rect_filled(handle, 0.0, theme::DECAY_TEXT);
            theme::draw_hairline_badge(
                &painter,
                Pos2::new(sr.left() + 4.0, sr.top() + 4.0),
                egui::Align2::LEFT_TOP,
                "SPOTLIGHT",
                235,
            );
        }

        // Hold L -> 4x forensic loupe with 8x8 macroblock grid
        if loupe_active {
            if let Some(hover) = response.hover_pos() {
                if img_rect.contains(hover) {
                    let u = ((hover.x - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0);
                    let v = ((hover.y - img_rect.top()) / img_rect.height()).clamp(0.0, 1.0);
                    draw_loupe(&painter, rect, hover, display_tex, tex_size, u, v);
                }
            }
        }

        // Opt-in Alt Pixel Probe (only active when Alt is held)
        if alt_held {
            if let Some(hover) = response.hover_pos() {
                if img_rect.contains(hover) {
                    let u = ((hover.x - img_rect.left()) / img_rect.width()).clamp(0.0, 1.0);
                    let v = ((hover.y - img_rect.top()) / img_rect.height()).clamp(0.0, 1.0);
                    let cross = Stroke::new(
                        1.0_f32,
                        Color32::from_rgba_unmultiplied(0x9d, 0x82, 0xd6, 200),
                    );
                    painter.line_segment(
                        [
                            Pos2::new(hover.x - 8.0, hover.y),
                            Pos2::new(hover.x + 8.0, hover.y),
                        ],
                        cross,
                    );
                    painter.line_segment(
                        [
                            Pos2::new(hover.x, hover.y - 8.0),
                            Pos2::new(hover.x, hover.y + 8.0),
                        ],
                        cross,
                    );
                    return (Some((u, v)), region_changed);
                }
            }
        }

        (None, region_changed)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_quad_stage(
    painter: &egui::Painter,
    rect: Rect,
    orig: &TextureHandle,
    proc_tex: &TextureHandle,
    diff: &TextureHandle,
    ela: &TextureHandle,
    left_label: &str,
    right_label: &str,
) {
    let pad = 8.0_f32;
    let gap = 6.0_f32;
    let cell_w = ((rect.width() - pad * 2.0 - gap) * 0.5).max(40.0);
    let cell_h = ((rect.height() - pad * 2.0 - gap) * 0.5).max(40.0);
    let full_uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));

    let cells = [
        (0, 0, orig, left_label),
        (1, 0, proc_tex, right_label),
        (0, 1, diff, "DIFF"),
        (1, 1, ela, "ELA"),
    ];

    for (col, row, tex, label) in cells {
        let cell_rect = Rect::from_min_size(
            Pos2::new(
                rect.left() + pad + col as f32 * (cell_w + gap),
                rect.top() + pad + row as f32 * (cell_h + gap),
            ),
            Vec2::new(cell_w, cell_h),
        );
        painter.rect_filled(cell_rect, 0.0, theme::BG_PANEL);
        let ts = tex.size_vec2();
        if ts.x > 0.0 && ts.y > 0.0 {
            let s = (cell_rect.width() / ts.x).min(cell_rect.height() / ts.y) * 0.96;
            let fitted = Rect::from_center_size(cell_rect.center(), ts * s);
            painter.image(tex.id(), fitted, full_uv, Color32::WHITE);
        }
        painter.rect_stroke(
            cell_rect,
            0.0,
            Stroke::new(1.0_f32, theme::LINE),
            StrokeKind::Inside,
        );
        theme::draw_hairline_badge(
            painter,
            Pos2::new(cell_rect.left() + 6.0, cell_rect.top() + 6.0),
            egui::Align2::LEFT_TOP,
            label,
            225,
        );
    }
}

fn draw_loupe(
    painter: &egui::Painter,
    stage_rect: Rect,
    cursor: Pos2,
    tex: &TextureHandle,
    tex_size: Vec2,
    u: f32,
    v: f32,
) {
    let loupe_size = 144.0_f32;
    let src_span_px = 36.0_f32;
    let half_u = (src_span_px * 0.5 / tex_size.x).clamp(0.002, 0.5);
    let half_v = (src_span_px * 0.5 / tex_size.y).clamp(0.002, 0.5);

    let u0 = (u - half_u).clamp(0.0, (1.0 - half_u * 2.0).max(0.0));
    let v0 = (v - half_v).clamp(0.0, (1.0 - half_v * 2.0).max(0.0));
    let u1 = (u0 + half_u * 2.0).min(1.0);
    let v1 = (v0 + half_v * 2.0).min(1.0);

    let mut pos = Pos2::new(cursor.x + 18.0, cursor.y - loupe_size - 18.0);
    if pos.x + loupe_size > stage_rect.right() - 8.0 {
        pos.x = cursor.x - loupe_size - 18.0;
    }
    if pos.y < stage_rect.top() + 8.0 {
        pos.y = cursor.y + 18.0;
    }
    pos.x = pos.x.clamp(
        stage_rect.left() + 8.0,
        stage_rect.right() - loupe_size - 8.0,
    );
    pos.y = pos.y.clamp(
        stage_rect.top() + 8.0,
        stage_rect.bottom() - loupe_size - 8.0,
    );

    let loupe_rect = Rect::from_min_size(pos, Vec2::splat(loupe_size));
    painter.rect_filled(loupe_rect, 0.0, theme::BG_CANVAS);
    painter.image(
        tex.id(),
        loupe_rect,
        Rect::from_min_max(Pos2::new(u0, v0), Pos2::new(u1, v1)),
        Color32::WHITE,
    );

    // 8x8 macroblock grid inside the loupe
    let px_start_x = u0 * tex_size.x;
    let px_end_x = u1 * tex_size.x;
    let px_start_y = v0 * tex_size.y;
    let px_end_y = v1 * tex_size.y;
    let grid_stroke = Stroke::new(
        1.0_f32,
        Color32::from_rgba_unmultiplied(0x9d, 0x82, 0xd6, 115),
    );

    let mut gx = (px_start_x / 8.0).ceil() * 8.0;
    while gx < px_end_x {
        let frac = (gx - px_start_x) / (px_end_x - px_start_x).max(0.001);
        let sx = loupe_rect.left() + frac * loupe_size;
        painter.line_segment(
            [
                Pos2::new(sx, loupe_rect.top()),
                Pos2::new(sx, loupe_rect.bottom()),
            ],
            grid_stroke,
        );
        gx += 8.0;
    }
    let mut gy = (px_start_y / 8.0).ceil() * 8.0;
    while gy < px_end_y {
        let frac = (gy - px_start_y) / (px_end_y - px_start_y).max(0.001);
        let sy = loupe_rect.top() + frac * loupe_size;
        painter.line_segment(
            [
                Pos2::new(loupe_rect.left(), sy),
                Pos2::new(loupe_rect.right(), sy),
            ],
            grid_stroke,
        );
        gy += 8.0;
    }

    let c = loupe_rect.center();
    let cross = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 160));
    painter.line_segment(
        [Pos2::new(c.x - 6.0, c.y), Pos2::new(c.x + 6.0, c.y)],
        cross,
    );
    painter.line_segment(
        [Pos2::new(c.x, c.y - 6.0), Pos2::new(c.x, c.y + 6.0)],
        cross,
    );

    painter.rect_stroke(
        loupe_rect,
        0.0,
        Stroke::new(1.0_f32, theme::LINE_STRONG),
        StrokeKind::Outside,
    );
    theme::draw_hairline_badge(
        painter,
        Pos2::new(loupe_rect.left() + 4.0, loupe_rect.top() + 4.0),
        egui::Align2::LEFT_TOP,
        "4× LOUPE",
        220,
    );
}
