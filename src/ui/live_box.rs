//! Resizable/movable translucent Live Subtitle Box with hollow capture frame and dark subtitle bar.

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Color32, Context, CornerRadius, FontId, Frame, Key, Label, Layout, Margin,
    Pos2, Rect, RichText, ScrollArea, Sense, Slider, Stroke, StrokeKind, Ui, Vec2,
};

use crate::models::ScreenRect;
use crate::ui::theme::{liquid_glass_surface_shape, pill_badge, ThemePalette};

/// Actions emitted by [`LiveBoxState::render`].
#[derive(Debug, Clone, PartialEq)]
pub enum LiveBoxAction {
    CopySubtitle(String),
    Close,
}

/// State & renderer for the translucent hollow capture frame + live bottom subtitle bar.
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
    /// Creates a hidden [`LiveBoxState`] with sensible defaults.
    pub fn new() -> Self {
        Self {
            visible: false,
            paused: false,
            subtitle: String::new(),
            source_preview: String::new(),
            engine_label: String::new(),
            opacity: 0.90,
            subtitle_bar_height: 96.0,
            last_capture_time: None,
            inner_frame_local_rect: Rect::from_min_size(Pos2::new(6.0, 6.0), Vec2::new(540.0, 140.0)),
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
        let inset = 6.0;
        let hollow_h = (window_size.y - self.subtitle_bar_height - inset * 2.0).max(24.0);
        let hollow_w = (window_size.x - inset * 2.0).max(32.0);
        ScreenRect {
            x: (window_pos.x + inset).round() as i32,
            y: (window_pos.y + inset).round() as i32,
            width: hollow_w.round() as u32,
            height: hollow_h.round() as u32,
        }
    }

    /// Renders the hollow translucent capture frame above the sleek dark bottom subtitle bar.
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
        let bar_h = self.subtitle_bar_height.min((total_rect.height() * 0.55).max(76.0));
        let gap = 6.0;
        let bottom_clearance = 16.0;
        let hollow_h = (total_rect.height() - bar_h - gap - bottom_clearance).max(56.0);

        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = gap;

            // 1. Hollow Translucent Capture Zone
            let (hollow_rect, _resp) = ui.allocate_exact_size(
                Vec2::new(total_rect.width().max(260.0), hollow_h),
                Sense::hover(),
            );
            let inner_rect = hollow_rect.shrink(4.0);
            self.inner_frame_local_rect = Rect::from_min_size(
                Pos2::new(
                    (inner_rect.min.x - total_rect.min.x).max(0.0),
                    (inner_rect.min.y - total_rect.min.y).max(0.0),
                ),
                Vec2::new(inner_rect.width().max(16.0), inner_rect.height().max(16.0)),
            );

            let painter = ui.painter_at(hollow_rect);
            // Ultra-light translucent tint so underlying video/game/PDF remains crystal clear
            painter.rect_filled(
                inner_rect,
                CornerRadius::same(8),
                Color32::from_rgba_unmultiplied(12, 16, 28, 12),
            );

            // Dashed glowing Liquid Glass border (liquid-aqua when scanning, amber when paused)
            let (glow_col, dash_col) = if self.paused {
                (
                    Color32::from_rgba_unmultiplied(252, 211, 77, 70),
                    Color32::from_rgb(252, 218, 112),
                )
            } else {
                (
                    Color32::from_rgba_unmultiplied(116, 218, 255, 86),
                    Color32::from_rgb(154, 232, 255),
                )
            };
            painter.rect_stroke(
                inner_rect.expand(1.5),
                CornerRadius::same(11),
                Stroke::new(3.8_f32, glow_col),
                StrokeKind::Outside,
            );
            draw_dashed_rect(&painter, inner_rect, 10.0, 6.0, Stroke::new(1.9_f32, dash_col));

            // Inner size readout badge (top-left Liquid Glass capsule)
            let dims = format!(
                "{} × {} px",
                inner_rect.width().round() as u32,
                inner_rect.height().round() as u32
            );
            draw_overlay_tag(
                &painter,
                Pos2::new(inner_rect.min.x + 8.0, inner_rect.min.y + 8.0),
                Align2::LEFT_TOP,
                &dims,
                FontId::monospace(11.5),
                Color32::from_rgba_unmultiplied(14, 22, 40, 206),
                Color32::from_rgb(232, 244, 255),
            );

            // Live status pill (top-right Liquid Glass capsule)
            let (status_txt, status_bg, status_fg) = if self.paused {
                (
                    "⏸ Tạm dừng",
                    Color32::from_rgba_unmultiplied(68, 52, 18, 218),
                    Color32::from_rgb(254, 218, 112),
                )
            } else {
                (
                    "● Đang quét",
                    Color32::from_rgba_unmultiplied(16, 60, 56, 218),
                    Color32::from_rgb(134, 244, 184),
                )
            };
            draw_overlay_tag(
                &painter,
                Pos2::new(inner_rect.max.x - 8.0, inner_rect.min.y + 8.0),
                Align2::RIGHT_TOP,
                status_txt,
                FontId::proportional(11.8),
                status_bg,
                status_fg,
            );

            // 2. Sleek Liquid Glass Bottom Subtitle Slab
            let bar_alpha = self.opacity.clamp(0.45, 1.0);
            let bar_bg_slot = ui.painter().add(egui::Shape::Noop);
            let dark_glass = ThemePalette::dark();

            let bar_resp = Frame::NONE
                .outer_margin(Margin::symmetric(2, 1))
                .inner_margin(Margin::symmetric(13, 9))
                .show(ui, |ui| {
                    ui.set_min_width(total_rect.width().max(260.0) - 28.0);

                    // Controls row
                    ui.horizontal_wrapped(|ui| {
                        let pause_lbl = if self.paused {
                            "▶ Tiếp tục"
                        } else {
                            "⏸ Tạm dừng"
                        };
                        if ui.button(pause_lbl).clicked() {
                            self.paused = !self.paused;
                        }

                        if ui
                            .add_enabled(!self.subtitle.trim().is_empty(), egui::Button::new("Chép"))
                            .on_hover_text("Chép phụ đề hiện tại")
                            .clicked()
                        {
                            actions.push(LiveBoxAction::CopySubtitle(self.subtitle.clone()));
                        }

                        ui.label(
                            RichText::new("Độ mờ:")
                                .size(11.8)
                                .color(Color32::from_rgb(186, 206, 236)),
                        );
                        ui.add(
                            Slider::new(&mut self.opacity, 0.35..=1.0)
                                .show_value(false)
                                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                        );

                        if !self.engine_label.trim().is_empty() {
                            let (ebg, efg, elbl) = palette.engine_badge(&self.engine_label, false);
                            pill_badge(ui, &elbl, ebg, efg);
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("×")
                                            .size(14.5)
                                            .color(Color32::from_rgb(228, 238, 255))
                                            .strong(),
                                    )
                                    .fill(Color32::from_rgba_unmultiplied(18, 30, 56, 186))
                                    .stroke(Stroke::new(
                                        0.95_f32,
                                        Color32::from_rgba_unmultiplied(206, 232, 255, 78),
                                    ))
                                    .corner_radius(CornerRadius::same(11)),
                                )
                                .on_hover_text("Đóng khung phụ đề (ESC)")
                                .clicked()
                            {
                                self.hide();
                                actions.push(LiveBoxAction::Close);
                            }
                        });
                    });

                    ui.add_space(5.0);

                    // Live Vietnamese Subtitle Text Area
                    ScrollArea::vertical()
                        .id_salt("pili_live_subtitle_scroll")
                        .max_height((bar_h - 46.0).max(36.0))
                        .show(ui, |ui| {
                            if self.subtitle.trim().is_empty() {
                                ui.add(
                                    Label::new(
                                        RichText::new(
                                            "Đặt khung trong suốt lên vùng chữ cần dịch trực tiếp...",
                                        )
                                        .size(13.5)
                                        .italics()
                                        .color(Color32::from_rgb(172, 190, 222)),
                                    )
                                    .wrap(),
                                );
                            } else {
                                ui.add(
                                    Label::new(
                                        RichText::new(&self.subtitle)
                                            .size(16.0)
                                            .strong()
                                            .color(Color32::from_rgb(245, 249, 255)),
                                    )
                                    .selectable(true)
                                    .wrap(),
                                );
                            }
                        });
                });

            ui.painter().set(
                bar_bg_slot,
                liquid_glass_surface_shape(
                    bar_resp.response.rect,
                    16.0,
                    &dark_glass,
                    bar_alpha,
                    false,
                ),
            );
        });

        actions
    }
}

fn draw_dashed_rect(
    painter: &egui::Painter,
    rect: Rect,
    dash_len: f32,
    gap_len: f32,
    stroke: Stroke,
) {
    draw_dashed_segment(painter, rect.left_top(), rect.right_top(), dash_len, gap_len, stroke);
    draw_dashed_segment(painter, rect.right_top(), rect.right_bottom(), dash_len, gap_len, stroke);
    draw_dashed_segment(painter, rect.right_bottom(), rect.left_bottom(), dash_len, gap_len, stroke);
    draw_dashed_segment(painter, rect.left_bottom(), rect.left_top(), dash_len, gap_len, stroke);
}

fn draw_dashed_segment(
    painter: &egui::Painter,
    start: Pos2,
    end: Pos2,
    dash_len: f32,
    gap_len: f32,
    stroke: Stroke,
) {
    let delta = end - start;
    let total = delta.length();
    if total < 1.0 {
        return;
    }
    let dir = delta / total;
    let step = (dash_len + gap_len).max(2.0);
    let mut dist = 0.0;
    while dist < total {
        let a = start + dir * dist;
        let b = start + dir * (dist + dash_len).min(total);
        painter.line_segment([a, b], stroke);
        dist += step;
    }
}

fn draw_overlay_tag(
    painter: &egui::Painter,
    anchor: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    bg: Color32,
    fg: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_string(), font, fg);
    let pad = Vec2::new(9.0, 4.5);
    let rect = align.anchor_size(anchor, galley.size() + pad * 2.0);
    let cr = CornerRadius::same(11);
    painter.rect_filled(rect, cr, bg);
    painter.rect_stroke(
        rect,
        cr,
        Stroke::new(0.95_f32, Color32::from_rgba_unmultiplied(220, 238, 255, 92)),
        StrokeKind::Inside,
    );
    if rect.width() > 20.0 {
        painter.line_segment(
            [
                Pos2::new(rect.left() + 8.0, rect.top() + 1.0),
                Pos2::new(rect.right() - 8.0, rect.top() + 1.0),
            ],
            Stroke::new(1.1_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 130)),
        );
    }
    painter.galley(rect.min + pad, galley, fg);
}
