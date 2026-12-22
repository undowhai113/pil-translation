//! Fullscreen Snip-to-Translate region selection overlay with exact HiDPI crop mapping.

use egui::{
    Align2, Color32, ColorImage, Context, CornerRadius, FontId, Key, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use image::DynamicImage;

use crate::models::ScreenRect;

/// Minimum selection edge length in logical UI pixels before a capture is accepted.
pub const MIN_SNIP_EXTENT_PX: f32 = 6.0;

/// Event returned by [`SnipOverlayState::render`] when the user completes or cancels a snip.
#[derive(Debug, Clone)]
pub enum SnipEvent {
    Captured {
        image: DynamicImage,
        rect: ScreenRect,
    },
    Cancelled,
}

/// Interactive state for the fullscreen frozen-screenshot snipping overlay.
#[derive(Default)]
pub struct SnipOverlayState {
    pub active: bool,
    screenshot: Option<DynamicImage>,
    screen_rect: ScreenRect,
    texture: Option<TextureHandle>,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,
    is_dragging: bool,
}

impl SnipOverlayState {
    /// Creates an inactive snip overlay state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a new snip session using a frozen desktop screenshot and its virtual screen bounds.
    pub fn begin(&mut self, screenshot: DynamicImage, screen_rect: ScreenRect) {
        self.active = true;
        self.screenshot = Some(screenshot);
        self.screen_rect = screen_rect;
        self.texture = None;
        self.drag_start = None;
        self.drag_current = None;
        self.is_dragging = false;
    }

    /// Cancels and clears the active snip overlay.
    pub fn cancel(&mut self) {
        self.active = false;
        self.screenshot = None;
        self.texture = None;
        self.drag_start = None;
        self.drag_current = None;
        self.is_dragging = false;
    }

    /// Returns whether the overlay is currently active.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Returns the desktop [`ScreenRect`] covered by the frozen screenshot.
    pub fn screen_rect(&self) -> ScreenRect {
        self.screen_rect
    }

    /// Returns the active normalized selection rectangle in UI coordinates, if dragging.
    pub fn current_selection_rect(&self) -> Option<Rect> {
        let start = self.drag_start?;
        let end = self.drag_current?;
        Some(Rect::from_two_pos(start, end))
    }

    /// Maps a logical UI selection rectangle inside `viewport_rect` accurately onto the original
    /// high-DPI [`DynamicImage`] pixel buffer and virtual desktop [`ScreenRect`].
    ///
    /// Returns `None` if no screenshot is loaded or the selection is smaller than 6x6 logical px.
    pub fn crop_selection(
        &self,
        selection: Rect,
        viewport_rect: Rect,
    ) -> Option<(DynamicImage, ScreenRect)> {
        let img = self.screenshot.as_ref()?;
        if viewport_rect.width() <= 0.0 || viewport_rect.height() <= 0.0 {
            return None;
        }
        let clipped = selection.intersect(viewport_rect);
        if clipped.width() < MIN_SNIP_EXTENT_PX || clipped.height() < MIN_SNIP_EXTENT_PX {
            return None;
        }

        let img_w = img.width();
        let img_h = img.height();
        if img_w == 0 || img_h == 0 {
            return None;
        }

        let nx0 = ((clipped.min.x - viewport_rect.min.x) / viewport_rect.width()).clamp(0.0, 1.0);
        let ny0 = ((clipped.min.y - viewport_rect.min.y) / viewport_rect.height()).clamp(0.0, 1.0);
        let nx1 = ((clipped.max.x - viewport_rect.min.x) / viewport_rect.width()).clamp(0.0, 1.0);
        let ny1 = ((clipped.max.y - viewport_rect.min.y) / viewport_rect.height()).clamp(0.0, 1.0);

        let px0 = ((nx0 * img_w as f32).floor() as u32).min(img_w - 1);
        let py0 = ((ny0 * img_h as f32).floor() as u32).min(img_h - 1);
        let px1 = ((nx1 * img_w as f32).ceil() as u32).clamp(px0 + 1, img_w);
        let py1 = ((ny1 * img_h as f32).ceil() as u32).clamp(py0 + 1, img_h);

        let crop_w = (px1 - px0).max(1);
        let crop_h = (py1 - py0).max(1);
        let cropped = img.crop_imm(px0, py0, crop_w, crop_h);

        let desk_w = if self.screen_rect.width > 0 {
            self.screen_rect.width
        } else {
            img_w
        };
        let desk_h = if self.screen_rect.height > 0 {
            self.screen_rect.height
        } else {
            img_h
        };
        let rect = ScreenRect {
            x: self.screen_rect.x + (nx0 * desk_w as f32).round() as i32,
            y: self.screen_rect.y + (ny0 * desk_h as f32).round() as i32,
            width: ((nx1 - nx0) * desk_w as f32).round().max(1.0) as u32,
            height: ((ny1 - ny0) * desk_h as f32).round().max(1.0) as u32,
        };

        Some((cropped, rect))
    }

    /// Renders the fullscreen snipping UI and emits [`SnipEvent`] upon completion or cancellation.
    pub fn render(&mut self, ctx: &Context, ui: &mut Ui) -> Option<SnipEvent> {
        if !self.active {
            return None;
        }

        // Cancel on ESC or right-click
        let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
        let right_clicked = ctx.input(|i| i.pointer.secondary_clicked());
        if esc_pressed || right_clicked {
            self.cancel();
            return Some(SnipEvent::Cancelled);
        }

        // Ensure frozen screenshot texture is uploaded once
        if self.texture.is_none() {
            if let Some(img) = &self.screenshot {
                let rgba = img.to_rgba8();
                let color_img = ColorImage::from_rgba_unmultiplied(
                    [rgba.width() as usize, rgba.height() as usize],
                    rgba.as_raw(),
                );
                self.texture = Some(ctx.load_texture(
                    "pili_snip_backdrop",
                    color_img,
                    TextureOptions::LINEAR,
                ));
            }
        }

        let viewport_rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(viewport_rect, Sense::click_and_drag());
        let painter = ui.painter_at(viewport_rect);

        // 1. Frozen screenshot background
        if let Some(tex) = &self.texture {
            painter.image(
                tex.id(),
                viewport_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            painter.rect_filled(viewport_rect, 0.0, Color32::from_rgb(16, 18, 28));
        }

        // 2. Pointer drag tracking
        if response.drag_started_by(PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                self.drag_start = Some(pos);
                self.drag_current = Some(pos);
                self.is_dragging = true;
            }
        } else if self.is_dragging && response.dragged_by(PointerButton::Primary) {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                self.drag_current = Some(pos);
            }
        }

        let dim = Color32::from_rgba_unmultiplied(12, 16, 28, 130);
        let sel_opt = self
            .current_selection_rect()
            .map(|r| r.intersect(viewport_rect));

        // 3. Dim backdrop with bright un-dimmed cutout inside selection
        if let Some(sel) = sel_opt.filter(|r| r.width() >= 1.0 && r.height() >= 1.0) {
            // Top strip
            painter.rect_filled(
                Rect::from_min_max(viewport_rect.min, Pos2::new(viewport_rect.max.x, sel.min.y)),
                0.0,
                dim,
            );
            // Bottom strip
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(viewport_rect.min.x, sel.max.y), viewport_rect.max),
                0.0,
                dim,
            );
            // Left strip
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(viewport_rect.min.x, sel.min.y),
                    Pos2::new(sel.min.x, sel.max.y),
                ),
                0.0,
                dim,
            );
            // Right strip
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(sel.max.x, sel.min.y),
                    Pos2::new(viewport_rect.max.x, sel.max.y),
                ),
                0.0,
                dim,
            );

            // Glowing violet accent border (soft outer halo + crisp inner stroke)
            painter.rect_stroke(
                sel.expand(2.0),
                CornerRadius::same(3),
                Stroke::new(4.0_f32, Color32::from_rgba_unmultiplied(167, 139, 250, 90)),
                StrokeKind::Outside,
            );
            painter.rect_stroke(
                sel,
                CornerRadius::same(2),
                Stroke::new(2.0_f32, Color32::from_rgb(167, 139, 250)),
                StrokeKind::Outside,
            );

            // 4 crisp corner handles
            let handle_r = 4.5;
            for corner in [
                sel.left_top(),
                sel.right_top(),
                sel.left_bottom(),
                sel.right_bottom(),
            ] {
                let h_rect = Rect::from_center_size(corner, Vec2::splat(handle_r * 2.0));
                painter.rect_filled(h_rect, CornerRadius::same(2), Color32::WHITE);
                painter.rect_stroke(
                    h_rect,
                    CornerRadius::same(2),
                    Stroke::new(1.5_f32, Color32::from_rgb(124, 58, 237)),
                    StrokeKind::Outside,
                );
            }

            // Live `WxH px` dimension pill (shows actual high-DPI pixels)
            let (px_w, px_h) = self.selection_pixel_dims(sel, viewport_rect);
            let dim_text = format!("{px_w} × {px_h} px");
            let pill_y = if sel.min.y > viewport_rect.min.y + 34.0 {
                sel.min.y - 26.0
            } else {
                sel.min.y + 8.0
            };
            let pill_pos = Pos2::new(sel.min.x.max(viewport_rect.min.x + 8.0), pill_y);
            draw_floating_pill(
                &painter,
                pill_pos,
                Align2::LEFT_TOP,
                &dim_text,
                FontId::monospace(12.0),
                Color32::from_rgba_unmultiplied(20, 22, 36, 230),
                Color32::from_rgb(167, 139, 250),
                Color32::from_rgb(240, 244, 255),
            );
        } else {
            painter.rect_filled(viewport_rect, 0.0, dim);
        }

        // 4. Top-center Vietnamese hint pill
        let hint_pos = Pos2::new(viewport_rect.center().x, viewport_rect.min.y + 22.0);
        draw_floating_pill(
            &painter,
            hint_pos,
            Align2::CENTER_TOP,
            "Kéo chuột để khoanh vùng cần dịch • ESC / Chuột phải để hủy",
            FontId::proportional(13.5),
            Color32::from_rgba_unmultiplied(20, 22, 36, 238),
            Color32::from_rgb(139, 92, 246),
            Color32::from_rgb(241, 245, 255),
        );

        // 5. Complete capture on mouse release (ignoring tiny drags < 6x6 px)
        if self.is_dragging && response.drag_stopped_by(PointerButton::Primary) {
            self.is_dragging = false;
            if let Some(sel) = sel_opt {
                if let Some((image, rect)) = self.crop_selection(sel, viewport_rect) {
                    self.cancel();
                    return Some(SnipEvent::Captured { image, rect });
                }
            }
            // Too tiny (< 6x6 px): clear selection and let the user try again seamlessly
            self.drag_start = None;
            self.drag_current = None;
        }

        None
    }

    fn selection_pixel_dims(&self, sel: Rect, viewport_rect: Rect) -> (u32, u32) {
        if let Some(img) = &self.screenshot {
            if viewport_rect.width() > 0.0 && viewport_rect.height() > 0.0 {
                let sx = img.width() as f32 / viewport_rect.width();
                let sy = img.height() as f32 / viewport_rect.height();
                return (
                    (sel.width() * sx).round().max(1.0) as u32,
                    (sel.height() * sy).round().max(1.0) as u32,
                );
            }
        }
        (sel.width().round().max(1.0) as u32, sel.height().round().max(1.0) as u32)
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_floating_pill(
    painter: &egui::Painter,
    anchor: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    bg: Color32,
    border: Color32,
    fg: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_string(), font, fg);
    let pad = Vec2::new(12.0, 6.0);
    let total = galley.size() + pad * 2.0;
    let rect = align.anchor_size(anchor, total);
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.1_f32, border),
        StrokeKind::Outside,
    );
    painter.galley(rect.min + pad, galley, fg);
}
