//! Flash-free transparent live-desktop Snip-to-Translate overlay (plus frozen-image crop helper).
//!
//! In live mode (`begin_live`), the overlay floats transparently over the live desktop with a
//! soft animated fade-in tint and crystal-clear selection lens — zero screenshot freeze or flash!
//! Upon mouse release, it emits [`SnipEvent::SelectedRegion`] so the host closes the overlay
//! cleanly and silently captures only the selected rectangle.

use std::time::Duration;

use egui::{
    Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, FontId, Key, PointerButton,
    Pos2, Rect, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use image::DynamicImage;

use crate::models::ScreenRect;

/// Minimum selection edge length in logical UI pixels before a capture is accepted.
pub const MIN_SNIP_EXTENT_PX: f32 = 6.0;

/// Event returned by [`SnipOverlayState::render`] when the user completes or cancels a snip.
#[derive(Debug, Clone)]
pub enum SnipEvent {
    /// Emitted in flash-free live-desktop mode: overlay is now hidden, capture `rect` silently.
    SelectedRegion { rect: ScreenRect },
    /// Emitted in frozen-screenshot mode with pre-cropped image and desktop bounds.
    Captured {
        image: DynamicImage,
        rect: ScreenRect,
    },
    Cancelled,
}

/// Interactive state for the fullscreen Snip-to-Translate region selector.
#[derive(Default)]
pub struct SnipOverlayState {
    pub active: bool,
    live_mode: bool,
    screenshot: Option<DynamicImage>,
    screen_rect: ScreenRect,
    texture: Option<TextureHandle>,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,
    is_dragging: bool,
    open_elapsed: f32,
}

impl SnipOverlayState {
    /// Creates an inactive snip overlay state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Starts a flash-free transparent live-desktop snip session covering `screen_rect`
    /// (in logical UI points). Zero screenshot is captured before opening!
    pub fn begin_live(&mut self, screen_rect: ScreenRect) {
        self.active = true;
        self.live_mode = true;
        self.screenshot = None;
        self.screen_rect = screen_rect;
        self.texture = None;
        self.drag_start = None;
        self.drag_current = None;
        self.is_dragging = false;
        self.open_elapsed = 0.0;
    }

    /// Starts a snip session backed by a pre-captured screenshot and its desktop bounds.
    pub fn begin(&mut self, screenshot: DynamicImage, screen_rect: ScreenRect) {
        self.active = true;
        self.live_mode = false;
        self.screenshot = Some(screenshot);
        self.screen_rect = screen_rect;
        self.texture = None;
        self.drag_start = None;
        self.drag_current = None;
        self.is_dragging = false;
        self.open_elapsed = 0.0;
    }

    /// Cancels and clears the active snip overlay.
    pub fn cancel(&mut self) {
        self.active = false;
        self.live_mode = false;
        self.screenshot = None;
        self.texture = None;
        self.drag_start = None;
        self.drag_current = None;
        self.is_dragging = false;
        self.open_elapsed = 0.0;
    }

    /// Returns whether the overlay is currently active.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Returns whether the overlay is running in flash-free transparent live-desktop mode.
    pub fn is_live_mode(&self) -> bool {
        self.live_mode
    }

    /// Returns the logical desktop [`ScreenRect`] covered by the overlay.
    pub fn screen_rect(&self) -> ScreenRect {
        self.screen_rect
    }

    /// Returns the active normalized selection rectangle in UI coordinates, if dragging.
    pub fn current_selection_rect(&self) -> Option<Rect> {
        let start = self.drag_start?;
        let end = self.drag_current?;
        Some(Rect::from_two_pos(start, end))
    }

    /// Maps a logical UI selection rectangle inside `viewport_rect` onto desktop [`ScreenRect`]
    /// coordinates (used by flash-free live-desktop snip mode).
    pub fn map_selection_to_desktop(&self, selection: Rect, viewport_rect: Rect) -> Option<ScreenRect> {
        if viewport_rect.width() <= 0.0 || viewport_rect.height() <= 0.0 {
            return None;
        }
        let clipped = selection.intersect(viewport_rect);
        if clipped.width() < MIN_SNIP_EXTENT_PX || clipped.height() < MIN_SNIP_EXTENT_PX {
            return None;
        }

        let nx0 = ((clipped.min.x - viewport_rect.min.x) / viewport_rect.width()).clamp(0.0, 1.0);
        let ny0 = ((clipped.min.y - viewport_rect.min.y) / viewport_rect.height()).clamp(0.0, 1.0);
        let nx1 = ((clipped.max.x - viewport_rect.min.x) / viewport_rect.width()).clamp(0.0, 1.0);
        let ny1 = ((clipped.max.y - viewport_rect.min.y) / viewport_rect.height()).clamp(0.0, 1.0);

        let desk_w = if self.screen_rect.width > 0 {
            self.screen_rect.width as f32
        } else {
            viewport_rect.width()
        };
        let desk_h = if self.screen_rect.height > 0 {
            self.screen_rect.height as f32
        } else {
            viewport_rect.height()
        };

        Some(ScreenRect {
            x: self.screen_rect.x + (nx0 * desk_w).round() as i32,
            y: self.screen_rect.y + (ny0 * desk_h).round() as i32,
            width: ((nx1 - nx0) * desk_w).round().max(1.0) as u32,
            height: ((ny1 - ny0) * desk_h).round().max(1.0) as u32,
        })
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

        // Smooth 140ms cubic ease-out atmospheric fade-in (no jarring sudden blackout!)
        let dt = ctx.input(|i| {
            if i.unstable_dt > 0.0 && i.unstable_dt < 0.25 {
                i.unstable_dt
            } else {
                1.0 / 60.0
            }
        });
        self.open_elapsed += dt;
        let fade = ease_out_cubic((self.open_elapsed / 0.14).clamp(0.0, 1.0));
        if fade < 0.999 || self.is_dragging {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        ctx.set_cursor_icon(CursorIcon::Crosshair);

        // Cancel cleanly on ESC or right-click
        let esc_pressed = ctx.input(|i| i.key_pressed(Key::Escape));
        let right_clicked = ctx.input(|i| i.pointer.secondary_clicked());
        if esc_pressed || right_clicked {
            self.cancel();
            return Some(SnipEvent::Cancelled);
        }

        // Upload optional frozen screenshot texture only in non-live mode
        if !self.live_mode && self.texture.is_none() {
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

        // 1. Optional frozen screenshot backdrop (live mode stays 100% transparent over real desktop!)
        if let Some(tex) = &self.texture {
            painter.image(
                tex.id(),
                viewport_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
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

        let sel_opt = self
            .current_selection_rect()
            .map(|r| r.intersect(viewport_rect));

        // Soft midnight-sapphire veil: very light before drag, gentle focus tint outside selection
        let idle_dim = Color32::from_rgba_unmultiplied(10, 14, 28, (48.0 * fade).round() as u8);
        let focus_dim = Color32::from_rgba_unmultiplied(10, 14, 28, (76.0 * fade).round() as u8);

        // 3. Soft translucent backdrop with crystal-clear live cutout lens
        if let Some(sel) = sel_opt.filter(|r| r.width() >= 1.0 && r.height() >= 1.0) {
            // Top strip
            painter.rect_filled(
                Rect::from_min_max(viewport_rect.min, Pos2::new(viewport_rect.max.x, sel.min.y)),
                0.0,
                focus_dim,
            );
            // Bottom strip
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(viewport_rect.min.x, sel.max.y), viewport_rect.max),
                0.0,
                focus_dim,
            );
            // Left strip
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(viewport_rect.min.x, sel.min.y),
                    Pos2::new(sel.min.x, sel.max.y),
                ),
                0.0,
                focus_dim,
            );
            // Right strip
            painter.rect_filled(
                Rect::from_min_max(
                    Pos2::new(sel.max.x, sel.min.y),
                    Pos2::new(viewport_rect.max.x, sel.max.y),
                ),
                0.0,
                focus_dim,
            );

            // Imperceptible alpha=2 inside the cutout ensures Windows layered hit-test never drops
            // pointer drag events while keeping the live desktop underneath 100% bright & sharp!
            if self.live_mode {
                painter.rect_filled(sel, 0.0, Color32::from_rgba_unmultiplied(255, 255, 255, 2));
            }

            // Soft celestial outer bloom + crisp luminous glass border
            painter.rect_stroke(
                sel.expand(2.0),
                CornerRadius::same(5),
                Stroke::new(3.5_f32, Color32::from_rgba_unmultiplied(110, 178, 255, 76)),
                StrokeKind::Outside,
            );
            painter.rect_stroke(
                sel,
                CornerRadius::same(3),
                Stroke::new(1.4_f32, Color32::from_rgba_unmultiplied(186, 222, 255, 232)),
                StrokeKind::Outside,
            );

            // 4 sleek glowing L-shaped corner brackets (gold-tinted starlight)
            draw_l_brackets(
                &painter,
                sel,
                Color32::from_rgb(252, 218, 122),
            );

            // Compact frosted-glass dimension badge above selection
            let (disp_w, disp_h) = self.selection_display_dims(sel, viewport_rect, ctx);
            let dim_text = format!("{disp_w} × {disp_h}");
            let pill_y = if sel.min.y > viewport_rect.min.y + 34.0 {
                sel.min.y - 28.0
            } else {
                sel.min.y + 8.0
            };
            let pill_pos = Pos2::new(sel.min.x.max(viewport_rect.min.x + 8.0), pill_y);
            draw_floating_pill(
                &painter,
                pill_pos,
                Align2::LEFT_TOP,
                &dim_text,
                FontId::monospace(11.5),
                Color32::from_rgba_unmultiplied(14, 18, 34, 225),
                Color32::from_rgba_unmultiplied(134, 182, 255, 200),
                Color32::from_rgb(238, 244, 255),
            );

            // Subtle preview badge right below the box showing where the translation card will dock
            if sel.width() >= 64.0 && sel.height() >= 18.0 {
                let dock_below_ok = sel.max.y + 36.0 < viewport_rect.max.y;
                if dock_below_ok {
                    draw_floating_pill(
                        &painter,
                        Pos2::new(sel.min.x.max(viewport_rect.min.x + 8.0), sel.max.y + 8.0),
                        Align2::LEFT_TOP,
                        "↓ Thả chuột — bản dịch hiện ngay bên dưới",
                        FontId::proportional(11.5),
                        Color32::from_rgba_unmultiplied(16, 22, 42, 212),
                        Color32::from_rgba_unmultiplied(250, 212, 108, 165),
                        Color32::from_rgb(244, 236, 214),
                    );
                }
            }
        } else {
            painter.rect_filled(viewport_rect, 0.0, idle_dim);
        }

        // 4. Subtle top-center frosted hint pill (fades smoothly in)
        let hint_pos = Pos2::new(
            viewport_rect.center().x,
            viewport_rect.min.y + 18.0 + (1.0 - fade) * 8.0,
        );
        draw_floating_pill(
            &painter,
            hint_pos,
            Align2::CENTER_TOP,
            "Kéo chọn vùng chữ cần dịch  •  ESC hoặc Chuột phải để hủy",
            FontId::proportional(13.0),
            Color32::from_rgba_unmultiplied(15, 20, 38, (232.0 * fade).round() as u8),
            Color32::from_rgba_unmultiplied(128, 172, 255, (205.0 * fade).round() as u8),
            Color32::from_rgba_unmultiplied(240, 245, 255, (255.0 * fade).round() as u8),
        );

        // 5. Complete selection cleanly on mouse release (ignoring accidental tiny clicks < 6x6 px)
        if self.is_dragging && response.drag_stopped_by(PointerButton::Primary) {
            self.is_dragging = false;
            if let Some(sel) = sel_opt {
                if self.live_mode {
                    if let Some(rect) = self.map_selection_to_desktop(sel, viewport_rect) {
                        self.cancel();
                        return Some(SnipEvent::SelectedRegion { rect });
                    }
                } else if let Some((image, rect)) = self.crop_selection(sel, viewport_rect) {
                    self.cancel();
                    return Some(SnipEvent::Captured { image, rect });
                }
            }
            // Too tiny (< 6x6 px): clear selection and let the user drag again seamlessly
            self.drag_start = None;
            self.drag_current = None;
        }

        None
    }

    fn selection_display_dims(&self, sel: Rect, viewport_rect: Rect, ctx: &Context) -> (u32, u32) {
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
        let ppp = ctx.pixels_per_point().max(1.0);
        (
            (sel.width() * ppp).round().max(1.0) as u32,
            (sel.height() * ppp).round().max(1.0) as u32,
        )
    }
}

fn draw_l_brackets(painter: &egui::Painter, sel: Rect, color: Color32) {
    let arm_x = (sel.width() * 0.28).clamp(5.0, 15.0);
    let arm_y = (sel.height() * 0.28).clamp(5.0, 15.0);
    let stroke = Stroke::new(2.4_f32, color);

    let lt = sel.left_top();
    let rt = sel.right_top();
    let lb = sel.left_bottom();
    let rb = sel.right_bottom();

    painter.line_segment([lt, Pos2::new(lt.x + arm_x, lt.y)], stroke);
    painter.line_segment([lt, Pos2::new(lt.x, lt.y + arm_y)], stroke);

    painter.line_segment([rt, Pos2::new(rt.x - arm_x, rt.y)], stroke);
    painter.line_segment([rt, Pos2::new(rt.x, rt.y + arm_y)], stroke);

    painter.line_segment([lb, Pos2::new(lb.x + arm_x, lb.y)], stroke);
    painter.line_segment([lb, Pos2::new(lb.x, lb.y - arm_y)], stroke);

    painter.line_segment([rb, Pos2::new(rb.x - arm_x, rb.y)], stroke);
    painter.line_segment([rb, Pos2::new(rb.x, rb.y - arm_y)], stroke);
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
    let pad = Vec2::new(11.0, 5.5);
    let total = galley.size() + pad * 2.0;
    let rect = align.anchor_size(anchor, total);
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0_f32, border),
        StrokeKind::Outside,
    );
    painter.galley(rect.min + pad, galley, fg);
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}
