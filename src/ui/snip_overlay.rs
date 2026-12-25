//! Flash-free transparent live-desktop Snip-to-Translate overlay (plus frozen-image crop helper).
//!
//! In live mode (`begin_live`), the overlay floats transparently over the live desktop with a
//! soft animated fade-in tint and crystal-clear selection lens — zero screenshot freeze or flash!
//! Upon mouse release, it emits [`SnipEvent::SelectedRegion`] so the host closes the overlay
//! cleanly and silently captures only the selected rectangle.

use std::time::Duration;

use egui::{
    Align2, Color32, ColorImage, Context, CornerRadius, CursorIcon, FontId, Key, PointerButton,
    Pos2, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use image::DynamicImage;

use crate::models::ScreenRect;
use crate::platform::win32_snip::LiquidSnipTheme;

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
pub struct SnipOverlayState {
    pub active: bool,
    live_mode: bool,
    theme_name: String,
    screenshot: Option<DynamicImage>,
    screen_rect: ScreenRect,
    texture: Option<TextureHandle>,
    drag_start: Option<Pos2>,
    drag_current: Option<Pos2>,
    is_dragging: bool,
    open_elapsed: f32,
}

impl Default for SnipOverlayState {
    fn default() -> Self {
        Self {
            active: false,
            live_mode: false,
            theme_name: "obsidian".to_string(),
            screenshot: None,
            screen_rect: ScreenRect::default(),
            texture: None,
            drag_start: None,
            drag_current: None,
            is_dragging: false,
            open_elapsed: 0.0,
        }
    }
}

impl SnipOverlayState {
    /// Creates an inactive snip overlay state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Updates the active theme mode (`"obsidian"`, `"porcelain"`, `"sakura"`).
    pub fn set_theme(&mut self, theme: &str) {
        self.theme_name = theme.to_string();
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

        let theme = LiquidSnipTheme::from_theme_name(&self.theme_name);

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

        let idle_dim = scale_rgba(theme.idle_veil, fade);
        let focus_dim = scale_rgba(theme.focus_veil, fade);
        let hairline = rgba_to_color32(theme.hairline_border);
        let bracket_col = rgba_to_color32(theme.bracket_color);
        let pill_bg = scale_rgba(theme.pill_bg, fade);
        let pill_border = scale_rgba(theme.pill_border, fade);
        let pill_shadow = scale_rgba(theme.pill_shadow, fade);
        let pill_fg = Color32::from_rgb(theme.pill_text[0], theme.pill_text[1], theme.pill_text[2]);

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

            // Crisp hairline frame right along the cutout edge
            painter.rect_stroke(
                sel,
                CornerRadius::same(2),
                Stroke::new(1.5_f32, hairline),
                StrokeKind::Outside,
            );

            // 4 delicate offset L-shaped corner brackets
            draw_l_brackets(&painter, sel, bracket_col);

            // Compact frosted `W × H` dimension pill above top-left of selection
            let (disp_w, disp_h) = self.selection_display_dims(sel, viewport_rect, ctx);
            let dim_text = format!("{disp_w} × {disp_h}");
            let pill_y = if sel.min.y > viewport_rect.min.y + 38.0 {
                sel.min.y - 34.0
            } else {
                sel.min.y + 10.0
            };
            let pill_pos = Pos2::new(sel.min.x.max(viewport_rect.min.x + 8.0), pill_y);
            draw_floating_pill(
                &painter,
                pill_pos,
                Align2::LEFT_TOP,
                &dim_text,
                FontId::proportional(12.5),
                pill_bg,
                pill_border,
                pill_shadow,
                pill_fg,
                CornerRadius::same(8),
            );

            // Sleek floating `✦ Dịch ngay · Esc` HUD bar below bottom-right of selection
            if sel.width() >= 96.0 && sel.height() >= 22.0 {
                let hud_y = if sel.max.y + 48.0 < viewport_rect.max.y {
                    sel.max.y + 12.0
                } else {
                    (sel.min.y - 44.0).max(viewport_rect.min.y + 8.0)
                };
                draw_action_hud_bar(
                    &painter,
                    Pos2::new(sel.max.x.min(viewport_rect.max.x - 8.0), hud_y),
                    &theme,
                    fade,
                );
            }
        } else {
            painter.rect_filled(viewport_rect, 0.0, idle_dim);

            // 4. Subtle top-center frosted hint pill (shown cleanly while idle before dragging)
            let hint_pos = Pos2::new(
                viewport_rect.center().x,
                viewport_rect.min.y + 20.0 + (1.0 - fade) * 8.0,
            );
            draw_floating_pill(
                &painter,
                hint_pos,
                Align2::CENTER_TOP,
                "Kéo khoanh vùng chữ cần dịch  ·  Esc hoặc Chuột phải để hủy",
                FontId::proportional(13.0),
                pill_bg,
                pill_border,
                pill_shadow,
                Color32::from_rgba_unmultiplied(
                    theme.pill_text[0],
                    theme.pill_text[1],
                    theme.pill_text[2],
                    (255.0 * fade).round() as u8,
                ),
                CornerRadius::same(14),
            );
        }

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

fn rgba_to_color32(rgba: [u8; 4]) -> Color32 {
    Color32::from_rgba_unmultiplied(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn scale_rgba(rgba: [u8; 4], factor: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(
        rgba[0],
        rgba[1],
        rgba[2],
        (rgba[3] as f32 * factor).clamp(0.0, 255.0).round() as u8,
    )
}

fn draw_l_brackets(painter: &egui::Painter, sel: Rect, color: Color32) {
    let outer = sel.expand(4.0);
    let arm_x = (sel.width() * 0.22).clamp(10.0, 17.0);
    let arm_y = (sel.height() * 0.22).clamp(10.0, 17.0);
    let r = 4.5_f32.min(arm_x * 0.45).min(arm_y * 0.45);
    let stroke = Stroke::new(1.8_f32, color);

    let lt = outer.left_top();
    let rt = outer.right_top();
    let lb = outer.left_bottom();
    let rb = outer.right_bottom();

    // Top-left rounded L-bracket
    painter.add(Shape::line(
        vec![
            Pos2::new(lt.x, lt.y + arm_y),
            Pos2::new(lt.x, lt.y + r),
            Pos2::new(lt.x + r * 0.3, lt.y + r * 0.3),
            Pos2::new(lt.x + r, lt.y),
            Pos2::new(lt.x + arm_x, lt.y),
        ],
        stroke,
    ));
    // Top-right rounded L-bracket
    painter.add(Shape::line(
        vec![
            Pos2::new(rt.x - arm_x, rt.y),
            Pos2::new(rt.x - r, rt.y),
            Pos2::new(rt.x - r * 0.3, rt.y + r * 0.3),
            Pos2::new(rt.x, rt.y + r),
            Pos2::new(rt.x, rt.y + arm_y),
        ],
        stroke,
    ));
    // Bottom-left rounded L-bracket
    painter.add(Shape::line(
        vec![
            Pos2::new(lb.x, lb.y - arm_y),
            Pos2::new(lb.x, lb.y - r),
            Pos2::new(lb.x + r * 0.3, lb.y - r * 0.3),
            Pos2::new(lb.x + r, lb.y),
            Pos2::new(lb.x + arm_x, lb.y),
        ],
        stroke,
    ));
    // Bottom-right rounded L-bracket
    painter.add(Shape::line(
        vec![
            Pos2::new(rb.x - arm_x, rb.y),
            Pos2::new(rb.x - r, rb.y),
            Pos2::new(rb.x - r * 0.3, rb.y - r * 0.3),
            Pos2::new(rb.x, rb.y - r),
            Pos2::new(rb.x, rb.y - arm_y),
        ],
        stroke,
    ));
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
    shadow: Color32,
    fg: Color32,
    radius: CornerRadius,
) {
    let galley = painter.layout_no_wrap(text.to_string(), font, fg);
    let pad = Vec2::new(11.0, 5.5);
    let total = galley.size() + pad * 2.0;
    let rect = align.anchor_size(anchor, total);

    painter.rect_filled(rect.translate(Vec2::new(0.0, 2.0)).expand(1.5), radius, shadow);
    painter.rect_filled(rect, radius, bg);
    painter.rect_stroke(rect, radius, Stroke::new(1.0_f32, border), StrokeKind::Inside);
    painter.galley(rect.min + pad, galley, fg);
}

fn draw_action_hud_bar(
    painter: &egui::Painter,
    right_top: Pos2,
    theme: &LiquidSnipTheme,
    fade: f32,
) {
    let font = FontId::proportional(12.5);
    let action_fg = Color32::from_rgb(
        theme.hud_accent_text[0],
        theme.hud_accent_text[1],
        theme.hud_accent_text[2],
    );
    let muted_fg = Color32::from_rgb(
        theme.pill_muted_text[0],
        theme.pill_muted_text[1],
        theme.pill_muted_text[2],
    );
    let sparkle_col = Color32::from_rgb(
        theme.hud_sparkle[0],
        theme.hud_sparkle[1],
        theme.hud_sparkle[2],
    );

    let action_galley = painter.layout_no_wrap("Dịch ngay".to_string(), font.clone(), action_fg);
    let esc_galley = painter.layout_no_wrap("·  Esc".to_string(), font, muted_fg);

    let sparkle_w = 14.0_f32;
    let inner_pad = Vec2::new(10.0, 5.0);
    let inner_size = Vec2::new(
        sparkle_w + action_galley.size().x + inner_pad.x * 2.0,
        action_galley.size().y + inner_pad.y * 2.0,
    );
    let outer_pad = Vec2::new(5.0, 5.0);
    let esc_gap = 10.0_f32;
    let esc_right = 12.0_f32;
    let total_size = Vec2::new(
        outer_pad.x + inner_size.x + esc_gap + esc_galley.size().x + esc_right,
        inner_size.y + outer_pad.y * 2.0,
    );

    let outer_rect = Align2::RIGHT_TOP.anchor_size(right_top, total_size);
    let outer_cr = CornerRadius::same(11);
    painter.rect_filled(
        outer_rect.translate(Vec2::new(0.0, 2.0)).expand(1.5),
        outer_cr,
        scale_rgba(theme.pill_shadow, fade),
    );
    painter.rect_filled(outer_rect, outer_cr, scale_rgba(theme.pill_bg, fade));
    painter.rect_stroke(
        outer_rect,
        outer_cr,
        Stroke::new(1.0_f32, scale_rgba(theme.pill_border, fade)),
        StrokeKind::Inside,
    );

    let inner_rect = Rect::from_min_size(outer_rect.min + outer_pad, inner_size);
    painter.rect_filled(
        inner_rect,
        CornerRadius::same(7),
        scale_rgba(theme.hud_accent_pill_bg, fade),
    );

    // Crisp vector 4-point sparkle diamond inside the inner accent pill
    let sc = Pos2::new(inner_rect.min.x + inner_pad.x + 5.0, inner_rect.center().y);
    draw_vector_sparkle(painter, sc, 4.5, sparkle_col);
    draw_vector_sparkle(painter, Pos2::new(sc.x + 4.8, sc.y - 3.6), 2.1, sparkle_col);

    painter.galley(
        Pos2::new(
            inner_rect.min.x + inner_pad.x + sparkle_w,
            inner_rect.center().y - action_galley.size().y * 0.5,
        ),
        action_galley,
        action_fg,
    );
    painter.galley(
        Pos2::new(
            inner_rect.max.x + esc_gap,
            outer_rect.center().y - esc_galley.size().y * 0.5,
        ),
        esc_galley,
        muted_fg,
    );
}

fn draw_vector_sparkle(painter: &egui::Painter, center: Pos2, r: f32, color: Color32) {
    let k = r * 0.28;
    let vertical = vec![
        Pos2::new(center.x, center.y - r),
        Pos2::new(center.x + k, center.y),
        Pos2::new(center.x, center.y + r),
        Pos2::new(center.x - k, center.y),
    ];
    let horizontal = vec![
        Pos2::new(center.x - r, center.y),
        Pos2::new(center.x, center.y - k),
        Pos2::new(center.x + r, center.y),
        Pos2::new(center.x, center.y + k),
    ];
    painter.add(Shape::convex_polygon(vertical, color, Stroke::NONE));
    painter.add(Shape::convex_polygon(horizontal, color, Stroke::NONE));
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}
