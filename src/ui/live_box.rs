//! Resizable/movable translucent Live Subtitle Box with delicate L-bracket hollow capture
//! frame and sleek floating 3-mode frosted glass subtitle bar.

use std::f32::consts::{FRAC_PI_2, PI};
use std::time::{Duration, Instant};

use egui::epaint::PathShape;
use egui::{
    Align, Align2, Color32, Context, CornerRadius, FontId, Key, Label, Layout, Pos2, Rect,
    RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

use crate::models::ScreenRect;
use crate::ui::icons::PiliIcon;
use crate::ui::theme::{
    font_bold, font_italic, font_regular, icon_button, liquid_glass_surface_shape, ThemePalette,
    UiThemeMode,
};

/// Transparent outer margin around the floating bottom subtitle bar so its 6-layer feathered
/// shadow never clips at viewport borders.
const BAR_SHADOW_PAD_X: f32 = 12.0;
const BAR_SHADOW_PAD_BOTTOM: f32 = 14.0;
const FRAME_BAR_GAP: f32 = 8.0;

/// Actions emitted by [`LiveBoxState::render`].
#[derive(Debug, Clone, PartialEq)]
pub enum LiveBoxAction {
    CopySubtitle(String),
    Close,
}

/// State & renderer for the translucent L-bracket capture frame + sleek floating subtitle bar.
#[derive(Debug, Clone)]
pub struct LiveBoxState {
    pub visible: bool,
    pub paused: bool,
    pub subtitle: String,
    pub source_preview: String,
    pub engine_label: String,
    pub opacity: f32,
    pub subtitle_bar_height: f32,
    pub last_capture_time: Option<Instant>,
    inner_frame_local_rect: Rect,
}

impl Default for LiveBoxState {
    fn default() -> Self {
        Self::new()
    }
}

impl LiveBoxState {
    /// Creates a hidden [`LiveBoxState`] with sleek flagship defaults.
    pub fn new() -> Self {
        Self {
            visible: false,
            paused: false,
            subtitle: String::new(),
            source_preview: String::new(),
            engine_label: String::new(),
            opacity: 0.94,
            subtitle_bar_height: 68.0,
            last_capture_time: None,
            inner_frame_local_rect: Rect::from_min_size(Pos2::new(12.0, 8.0), Vec2::new(540.0, 160.0)),
        }
    }

    /// Shows the Live Subtitle Box and resumes scanning.
    pub fn show(&mut self) {
        self.visible = true;
        self.paused = false;
        self.last_capture_time = None;
    }

    /// Hides the Live Subtitle Box.
    pub fn hide(&mut self) {
        self.visible = false;
    }

    /// Toggles visibility of the Live Subtitle Box.
    pub fn toggle(&mut self) {
        if self.visible {
            self.hide();
        } else {
            self.show();
        }
    }

    /// Updates the displayed live subtitle text and metadata.
    pub fn set_subtitle(
        &mut self,
        translated: impl Into<String>,
        source: impl Into<String>,
        engine: impl Into<String>,
    ) {
        self.subtitle = translated.into();
        self.source_preview = source.into();
        self.engine_label = engine.into();
    }

    /// Returns `true` when the live box is visible, active (not paused), and due for a fresh scan.
    pub fn should_tick(&self, interval_ms: u64) -> bool {
        self.should_tick_at(Instant::now(), interval_ms)
    }

    /// Deterministic timestamp variant of [`Self::should_tick`] for testing and simulation.
    pub fn should_tick_at(&self, now: Instant, interval_ms: u64) -> bool {
        if !self.visible || self.paused {
            return false;
        }
        let min_gap = Duration::from_millis(interval_ms.max(100));
        match self.last_capture_time {
            None => true,
            Some(prev) => now.saturating_duration_since(prev) >= min_gap,
        }
    }

    /// Records that a live capture/OCR tick was just triggered.
    pub fn mark_captured(&mut self) {
        self.last_capture_time = Some(Instant::now());
    }

    /// Records a capture tick at an explicit timestamp (useful for deterministic tests).
    pub fn mark_captured_at(&mut self, at: Instant) {
        self.last_capture_time = Some(at);
    }

    /// Returns the exact inner hollow capture rectangle in virtual desktop coordinates,
    /// offset by the host viewport's outer `window_pos`.
    pub fn capture_rect(&self, window_pos: Pos2) -> ScreenRect {
        let local = self.inner_frame_local_rect;
        ScreenRect {
            x: (window_pos.x + local.min.x).round() as i32,
            y: (window_pos.y + local.min.y).round() as i32,
            width: local.width().round().max(16.0) as u32,
            height: local.height().round().max(16.0) as u32,
        }
    }

    /// Computes the inner capture rectangle directly from explicit window bounds.
    pub fn capture_rect_for_window(&self, window_pos: Pos2, window_size: Vec2) -> ScreenRect {
        let inset_x = BAR_SHADOW_PAD_X;
        let inset_top = 8.0;
        let reserved_bottom = self.subtitle_bar_height + FRAME_BAR_GAP + BAR_SHADOW_PAD_BOTTOM;
        let hollow_h = (window_size.y - reserved_bottom - inset_top).max(24.0);
        let hollow_w = (window_size.x - inset_x * 2.0).max(32.0);
        ScreenRect {
            x: (window_pos.x + inset_x).round() as i32,
            y: (window_pos.y + inset_top).round() as i32,
            width: hollow_w.round() as u32,
            height: hollow_h.round() as u32,
        }
    }

    /// Renders the crystal-clear L-bracket capture zone above the sleek floating 3-mode
    /// Live Subtitle Bar (`• LIVE` badge | live caption | `Pause/Play`, `Copy`, `Close` icons).
    pub fn render(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
    ) -> Vec<LiveBoxAction> {
        let mut actions = Vec::new();
        if !self.visible {
            return actions;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hide();
            actions.push(LiveBoxAction::Close);
            return actions;
        }

        let total_rect = ui.available_rect_before_wrap();
        let bar_w = (total_rect.width() - BAR_SHADOW_PAD_X * 2.0).max(260.0);

        // Compute adaptive bar height (~46px for 1 sleek line, ~64px for 2 lines)
        let badge_w_est = if self.paused { 94.0 } else { 62.0 };
        let controls_w = 82.0_f32;
        let text_avail_w = (bar_w - 22.0 - badge_w_est - controls_w - 18.0).max(120.0);
        let estimated_text_h = if self.subtitle.trim().is_empty() {
            19.0
        } else {
            let galley = ui.painter().layout(
                self.subtitle.clone(),
                font_regular(14.0),
                palette.text_primary,
                text_avail_w,
            );
            galley.size().y.clamp(19.0, 42.0)
        };
        let bar_h = (estimated_text_h + 22.0)
            .clamp(46.0, 66.0)
            .min((total_rect.height() * 0.45).max(46.0));
        self.subtitle_bar_height = bar_h;

        let top_pad = 6.0_f32;
        let raw_hollow_h =
            total_rect.height() - top_pad - bar_h - FRAME_BAR_GAP - BAR_SHADOW_PAD_BOTTOM;
        let hollow_h = raw_hollow_h.max(0.0);

        // Reserve full area so parent containers measure cleanly
        ui.allocate_rect(total_rect, Sense::hover());

        // 1. Hollow Transparent Capture Zone with Delicate L-Shaped Corner Brackets
        let inner_rect = Rect::from_min_size(
            Pos2::new(total_rect.left() + BAR_SHADOW_PAD_X, total_rect.top() + top_pad),
            Vec2::new(bar_w, hollow_h),
        );
        if hollow_h >= 16.0 {
            self.inner_frame_local_rect = Rect::from_min_size(
                Pos2::new(
                    (inner_rect.min.x - total_rect.min.x).max(0.0),
                    (inner_rect.min.y - total_rect.min.y).max(0.0),
                ),
                Vec2::new(inner_rect.width().max(16.0), inner_rect.height().max(16.0)),
            );
        }

        let painter = ui.painter();
        let visible_capture_h = ui.clip_rect().intersect(inner_rect).height();
        let draw_capture_frame = raw_hollow_h >= 28.0 && visible_capture_h >= 28.0;

        if draw_capture_frame {
            // Whisper-transparent interior so underlying video/game/PDF stays razor sharp
            painter.rect_filled(
                inner_rect,
                CornerRadius::same(8),
                Color32::from_rgba_premultiplied(0, 0, 0, 4),
            );

            // Whisper-thin perimeter guide hairline
            let bracket_col = if self.paused {
                palette.warning
            } else {
                match palette.mode {
                    UiThemeMode::Obsidian => Color32::from_rgb(206, 216, 232),
                    UiThemeMode::Porcelain => palette.accent,
                    UiThemeMode::Sakura => palette.accent_rose,
                }
            };
            let [br, bg, bb, _] = bracket_col.to_srgba_unmultiplied();
            let guide_col = Color32::from_rgba_unmultiplied(br, bg, bb, 44);
            painter.rect_stroke(
                inner_rect,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, guide_col),
                StrokeKind::Inside,
            );

            // Crisp rounded L-shaped corner brackets matching `concept_c_snip_and_live.png`
            let arm_len = 18.0_f32
                .min(inner_rect.width() * 0.2)
                .min(inner_rect.height() * 0.3);
            draw_corner_brackets(
                painter,
                inner_rect.expand(1.5),
                arm_len,
                5.5,
                Stroke::new(2.0_f32, bracket_col),
            );

            // Tiny minimal floating dimension pill (`612 × 214`) in top-left
            let dims = format!(
                "{} × {}",
                inner_rect.width().round() as u32,
                inner_rect.height().round() as u32
            );
            draw_dimension_pill(
                painter,
                Pos2::new(inner_rect.left() + 10.0, inner_rect.top() + 8.0),
                &dims,
                palette,
            );
        }

        // 2. Sleek Narrow Floating Frosted Glass Subtitle Bar
        let bar_top = if raw_hollow_h >= 28.0 {
            inner_rect.bottom() + FRAME_BAR_GAP
        } else {
            (total_rect.bottom() - BAR_SHADOW_PAD_BOTTOM - bar_h).max(total_rect.top() + top_pad)
        };
        let bar_rect = Rect::from_min_size(
            Pos2::new(total_rect.left() + BAR_SHADOW_PAD_X, bar_top),
            Vec2::new(bar_w, bar_h),
        );
        let bar_alpha = self.opacity.clamp(0.55, 1.0);
        painter.add(liquid_glass_surface_shape(
            bar_rect,
            14.0,
            palette,
            bar_alpha,
            false,
        ));

        let content_rect = bar_rect.shrink2(Vec2::new(11.0, 6.0));

        // 2a. Left: Subtle Tinted `• LIVE` (or `• TẠM DỪNG`) Badge
        let (badge_label, badge_bg, dot_col, text_col) = if self.paused {
            (
                "TẠM DỪNG",
                palette.warning_soft,
                palette.warning,
                palette.warning,
            )
        } else {
            match palette.mode {
                UiThemeMode::Obsidian => (
                    "LIVE",
                    Color32::from_rgb(22, 46, 40),
                    palette.accent_mint,
                    palette.accent_mint,
                ),
                UiThemeMode::Porcelain => (
                    "LIVE",
                    Color32::from_rgb(254, 226, 226),
                    Color32::from_rgb(239, 68, 68),
                    Color32::from_rgb(185, 28, 28),
                ),
                UiThemeMode::Sakura => (
                    "LIVE",
                    palette.tag_bg,
                    Color32::from_rgb(224, 108, 130),
                    palette.tag_fg,
                ),
            }
        };
        let badge_galley =
            painter.layout_no_wrap(badge_label.to_string(), font_bold(10.6), text_col);
        let badge_w = badge_galley.size().x + 24.0;
        let badge_h = 23.0;
        let badge_rect = Rect::from_min_size(
            Pos2::new(content_rect.left(), content_rect.center().y - badge_h * 0.5),
            Vec2::new(badge_w, badge_h),
        );
        painter.rect_filled(badge_rect, CornerRadius::same(10), badge_bg);
        let dot_pos = Pos2::new(badge_rect.left() + 9.5, badge_rect.center().y);
        painter.circle_filled(dot_pos, 3.0, dot_col);
        painter.galley(
            Pos2::new(
                badge_rect.left() + 17.0,
                badge_rect.center().y - badge_galley.size().y * 0.5,
            ),
            badge_galley,
            text_col,
        );

        // 2b. Right: 3 Quiet Unboxed Vector Icons (`Pause/Play`, `Copy`, `Close`)
        let controls_rect = Rect::from_min_size(
            Pos2::new(
                content_rect.right() - controls_w,
                content_rect.center().y - 13.0,
            ),
            Vec2::new(controls_w, 26.0),
        );
        let mut ctrl_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(controls_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        ctrl_ui.spacing_mut().item_spacing.x = 2.0;

        let (pause_icon, pause_tip) = if self.paused {
            (PiliIcon::Play, "Tiếp tục quét phụ đề Live")
        } else {
            (PiliIcon::Pause, "Tạm dừng quét phụ đề Live")
        };
        if icon_button(
            &mut ctrl_ui,
            pause_icon,
            26.0,
            14.5,
            self.paused,
            pause_tip,
            palette,
        )
        .clicked()
        {
            self.paused = !self.paused;
        }

        let has_subtitle = !self.subtitle.trim().is_empty();
        if icon_button(
            &mut ctrl_ui,
            PiliIcon::Copy,
            26.0,
            14.5,
            false,
            if has_subtitle {
                "Chép phụ đề hiện tại"
            } else {
                "Chưa có phụ đề để chép"
            },
            palette,
        )
        .clicked()
            && has_subtitle
        {
            actions.push(LiveBoxAction::CopySubtitle(self.subtitle.clone()));
        }

        if icon_button(
            &mut ctrl_ui,
            PiliIcon::Close,
            26.0,
            14.2,
            false,
            "Đóng khung phụ đề Live (ESC)",
            palette,
        )
        .clicked()
        {
            self.hide();
            actions.push(LiveBoxAction::Close);
        }

        // 2c. Center: Crisp 1–2 Line Live Vietnamese Caption (pixel-centered vertically!)
        let text_left = badge_rect.right() + 10.0;
        let text_right = (controls_rect.left() - 8.0).max(text_left + 40.0);
        let text_rect = Rect::from_min_max(
            Pos2::new(text_left, content_rect.top()),
            Pos2::new(text_right, content_rect.bottom()),
        );
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        text_ui.set_clip_rect(text_rect);

        let is_empty_sub = self.subtitle.trim().is_empty();
        let measured_h = if is_empty_sub {
            text_ui
                .painter()
                .layout(
                    "Đặt khung lên vùng chữ cần dịch trực tiếp...".to_string(),
                    font_italic(13.0),
                    palette.text_muted,
                    text_rect.width(),
                )
                .size()
                .y
        } else {
            text_ui
                .painter()
                .layout(
                    self.subtitle.clone(),
                    font_regular(14.0),
                    palette.text_primary,
                    text_rect.width(),
                )
                .size()
                .y
        };

        let render_caption = |ui: &mut Ui| {
            if is_empty_sub {
                ui.add(
                    Label::new(
                        RichText::new("Đặt khung lên vùng chữ cần dịch trực tiếp...")
                            .font(font_italic(13.0))
                            .color(palette.text_muted),
                    )
                    .wrap(),
                );
            } else {
                ui.add(
                    Label::new(
                        RichText::new(&self.subtitle)
                            .font(font_regular(14.0))
                            .line_height(Some(19.5))
                            .color(palette.text_primary),
                    )
                    .selectable(true)
                    .wrap(),
                );
            }
        };

        if measured_h <= text_rect.height() + 2.0 {
            let pad_top = ((text_rect.height() - measured_h) * 0.5).max(0.0);
            if pad_top > 0.5 {
                text_ui.add_space(pad_top);
            }
            render_caption(&mut text_ui);
        } else {
            ScrollArea::vertical()
                .id_salt("pili_live_subtitle_scroll")
                .max_height(text_rect.height())
                .auto_shrink([false, true])
                .show(&mut text_ui, |ui| {
                    ui.set_width(text_rect.width());
                    render_caption(ui);
                });
        }

        actions
    }
}

/// Draws four crisp, gently rounded L-shaped corner brackets around `rect`
/// (matching the refined Screen Snip & Live Lens style in `concept_c_snip_and_live.png`).
fn draw_corner_brackets(
    painter: &egui::Painter,
    rect: Rect,
    arm: f32,
    corner_r: f32,
    stroke: Stroke,
) {
    let r = corner_r.min(arm * 0.45).max(1.5);
    let steps = 5usize;

    // Helper for each corner arc + 2 straight arms
    let push_corner = |p_start: Pos2, arc_center: Pos2, a0: f32, a1: f32, p_end: Pos2| {
        let mut pts = Vec::with_capacity(steps + 3);
        pts.push(p_start);
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let ang = a0 + (a1 - a0) * t;
            pts.push(Pos2::new(
                arc_center.x + r * ang.cos(),
                arc_center.y + r * ang.sin(),
            ));
        }
        pts.push(p_end);
        painter.add(Shape::Path(PathShape::line(pts, stroke)));
    };

    // Top-left (NW)
    push_corner(
        Pos2::new(rect.left(), rect.top() + arm),
        Pos2::new(rect.left() + r, rect.top() + r),
        PI,
        PI + FRAC_PI_2,
        Pos2::new(rect.left() + arm, rect.top()),
    );
    // Top-right (NE)
    push_corner(
        Pos2::new(rect.right() - arm, rect.top()),
        Pos2::new(rect.right() - r, rect.top() + r),
        -FRAC_PI_2,
        0.0,
        Pos2::new(rect.right(), rect.top() + arm),
    );
    // Bottom-right (SE)
    push_corner(
        Pos2::new(rect.right(), rect.bottom() - arm),
        Pos2::new(rect.right() - r, rect.bottom() - r),
        0.0,
        FRAC_PI_2,
        Pos2::new(rect.right() - arm, rect.bottom()),
    );
    // Bottom-left (SW)
    push_corner(
        Pos2::new(rect.left() + arm, rect.bottom()),
        Pos2::new(rect.left() + r, rect.bottom() - r),
        FRAC_PI_2,
        PI,
        Pos2::new(rect.left(), rect.bottom() - arm),
    );
}

/// Paints a minimal frosted glass dimension pill (`612 × 214`) in the top-left of the capture frame.
fn draw_dimension_pill(painter: &egui::Painter, anchor: Pos2, text: &str, palette: &ThemePalette) {
    let fg = palette.text_secondary;
    let galley = painter.layout_no_wrap(text.to_string(), FontId::monospace(11.2), fg);
    let pad = Vec2::new(9.0, 4.0);
    let rect = Align2::LEFT_TOP.anchor_size(anchor, galley.size() + pad * 2.0);
    let cr = CornerRadius::same(8);

    // Soft micro shadow so the pill separates crisply over bright or dark video frames
    painter.rect_filled(
        rect.translate(Vec2::new(0.0, 1.5)),
        cr,
        Color32::from_rgba_unmultiplied(0, 0, 0, if palette.is_dark { 48 } else { 18 }),
    );
    painter.rect_filled(rect, cr, palette.surface_tint);
    painter.rect_stroke(rect, cr, Stroke::new(0.9_f32, palette.border), StrokeKind::Inside);
    painter.galley(rect.min + pad, galley, fg);
}
