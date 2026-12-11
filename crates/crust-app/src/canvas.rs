use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2};

pub struct CanvasState {
    pub zoom: f32,
    pub pan: Vec2,
    pub split_compare: bool,
    pub split_ratio: f32,
    pub pixel_peep: bool,
    pub show_dct_grid: bool,
    dragging_split: bool,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vec2::ZERO,
            split_compare: false,
            split_ratio: 0.5,
            pixel_peep: false,
            show_dct_grid: false,
            dragging_split: false,
        }
    }
}

impl CanvasState {
    pub fn reset_view(&mut self) {
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
        self.split_ratio = 0.5;
        self.dragging_split = false;
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        compare_tex: Option<&TextureHandle>,
        processed_tex: Option<&TextureHandle>,
        left_label: &str,
        right_label: &str,
    ) {
        let available = ui.available_rect_before_wrap();
        let (rect, response) = ui.allocate_exact_size(available.size(), Sense::click_and_drag());

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::from_rgb(18, 19, 23));

        let active_tex = processed_tex.or(compare_tex);
        let Some(display_tex) = active_tex else {
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                "Drop an image here or click Open Image",
                egui::FontId::proportional(18.0),
                Color32::from_gray(145),
            );
            return;
        };

        if response.hovered() {
            let scroll = ui.input(|i| i.raw_scroll_delta.y);
            if scroll.abs() > 0.0 {
                let factor = (1.0 + scroll * 0.0018).clamp(0.75, 1.35);
                self.zoom = (self.zoom * factor).clamp(0.15, 16.0);
            }
        }

        let tex_size = display_tex.size_vec2();
        if tex_size.x <= 0.0 || tex_size.y <= 0.0 {
            return;
        }
        let fit_scale = (rect.width() / tex_size.x)
            .min(rect.height() / tex_size.y)
            .min(1.0)
            * 0.97;
        let scaled_size = tex_size * fit_scale * self.zoom;
        let img_center = rect.center() + self.pan;
        let img_rect = Rect::from_center_size(img_center, scaled_size);

        let divider_x = img_rect.left() + img_rect.width() * self.split_ratio;
        let can_split = self.split_compare && compare_tex.is_some() && processed_tex.is_some();
        let near_divider = can_split
            && response
                .hover_pos()
                .map(|p| (p.x - divider_x).abs() <= 26.0)
                .unwrap_or(false);

        if near_divider || (self.dragging_split && response.dragged()) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }

        // Latch the drag mode on press. Previously this was re-evaluated every
        // frame, so dragging the divider near an edge (or slipping off it) fell
        // through to image panning and moved the canvas instead.
        if response.drag_started() {
            self.dragging_split = can_split
                && response
                    .interact_pointer_pos()
                    .map(|p| (p.x - divider_x).abs() <= 26.0)
                    .unwrap_or(false);
        }

        if response.dragged() {
            if self.dragging_split {
                if let Some(pos) = response.interact_pointer_pos() {
                    self.split_ratio =
                        ((pos.x - img_rect.left()) / img_rect.width()).clamp(0.02, 0.98);
                }
            } else {
                self.pan += response.drag_delta();
            }
        }

        if response.drag_stopped() {
            self.dragging_split = false;
        }

        let full_uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));

        if self.split_compare {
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

                painter.line_segment(
                    [
                        Pos2::new(split_x, img_rect.top()),
                        Pos2::new(split_x, img_rect.bottom()),
                    ],
                    Stroke::new(2.0_f32, Color32::from_rgb(255, 195, 70)),
                );
                painter.text(
                    Pos2::new(img_rect.left() + 8.0, img_rect.top() + 8.0),
                    egui::Align2::LEFT_TOP,
                    left_label,
                    egui::FontId::monospace(11.0),
                    Color32::from_rgba_unmultiplied(255, 255, 255, 210),
                );
                painter.text(
                    Pos2::new(img_rect.right() - 8.0, img_rect.top() + 8.0),
                    egui::Align2::RIGHT_TOP,
                    right_label,
                    egui::FontId::monospace(11.0),
                    Color32::from_rgba_unmultiplied(255, 210, 90, 230),
                );
            } else {
                painter.image(display_tex.id(), img_rect, full_uv, Color32::WHITE);
            }
        } else {
            painter.image(display_tex.id(), img_rect, full_uv, Color32::WHITE);
        }

        if self.show_dct_grid && self.zoom >= 2.0 {
            let px_step_x = (img_rect.width() / tex_size.x) * 8.0;
            let px_step_y = (img_rect.height() / tex_size.y) * 8.0;
            if px_step_x >= 4.0 && px_step_y >= 4.0 {
                let grid_stroke =
                    Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(90, 220, 255, 55));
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

        painter.text(
            Pos2::new(rect.right() - 10.0, rect.bottom() - 8.0),
            egui::Align2::RIGHT_BOTTOM,
            format!("{:.0}%", self.zoom * 100.0),
            egui::FontId::monospace(11.0),
            Color32::from_gray(170),
        );
    }
}
