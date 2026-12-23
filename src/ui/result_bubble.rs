//! Sleek docked-below **Liquid Glass** Translation Popover (with mini WLOP avatar badge,
//! animated loading shimmer, dynamic snug height, Dictionary IPA card, & engine switcher)
//! plus optional Liquid Glass In-Place Translation Overlay.

use std::time::Duration;

use egui::{
    pos2, Align, Color32, ColorImage, ComboBox, Context, CornerRadius, Frame, Image, Key, Label,
    Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, TextureHandle, TextureOptions,
    Ui, Vec2, ViewportCommand,
};

use crate::models::{DictionaryEntry, ScreenRect, TranslationResult};
use crate::ui::theme::{
    decorate_liquid_glass_rect, liquid_glass_surface_shape, pill_badge, short_lang_tag,
    subcard_frame, ThemePalette,
};

/// Engine options offered in the on-the-fly re-translate dropdown.
const RETRANSLATE_ENGINES: &[(&str, &str)] = &[
    ("azure_translator", "Azure F0"),
    ("google_free", "Google Free"),
    ("lingva_free", "Lingva Free"),
    ("mymemory_free", "MyMemory"),
    ("ollama_local", "Ollama AI"),
];

/// Actions emitted by [`ResultBubbleState::render`].
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum BubbleAction {
    Speak {
        text: String,
        lang: String,
        audio_url: String,
    },
    ToggleFavorite(i64),
    Retranslate {
        text: String,
        engine: String,
    },
    ShowInPlace {
        result: TranslationResult,
        rect: ScreenRect,
    },
    CopyText(String),
    Close,
}

/// Active display state of [`ResultBubbleState`].
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BubbleMode {
    #[default]
    Hidden,
    Loading {
        source_preview: String,
    },
    Result {
        result: TranslationResult,
        history_id: Option<i64>,
        favorite: bool,
        capture_rect: Option<ScreenRect>,
    },
    Error {
        message: String,
        source_text: String,
    },
}

/// Computes the exact logical screen position to dock the translation popover cleanly
/// **directly underneath** `capture_rect` (so the original text stays 100% visible above it!).
///
/// Only flips directly above `capture_rect` when there is insufficient room below and more space
/// above. When `capture_rect` is `None` (Clipboard / Quick-Input), anchors cleanly beside `pet_pos`.
pub fn compute_docked_bubble_pos(
    capture_rect: Option<ScreenRect>,
    pet_pos: Pos2,
    bubble_size: Vec2,
    screen_bounds: ScreenRect,
) -> Pos2 {
    let margin = 10.0_f32;
    let gap = 8.0_f32;
    let min_x = screen_bounds.x as f32 + margin;
    let max_x =
        (screen_bounds.x as f32 + screen_bounds.width as f32 - bubble_size.x - margin).max(min_x);
    let min_y = screen_bounds.y as f32 + margin;
    let bottom = screen_bounds.y as f32 + screen_bounds.height as f32;
    let max_y = (bottom - bubble_size.y - margin).max(min_y);

    if let Some(r) = capture_rect {
        let rx = r.x as f32;
        let ry = r.y as f32;
        let r_bottom = ry + r.height as f32;

        // Align left edge with selection (or keep centered cleanly if selection is wider than bubble)
        let preferred_x = if r.width as f32 > bubble_size.x {
            rx + (r.width as f32 - bubble_size.x) * 0.5
        } else {
            rx
        };
        let x = preferred_x.clamp(min_x, max_x);

        let below_y = r_bottom + gap;
        let space_below = bottom - margin - below_y;
        let space_above = ry - gap - min_y;

        let y = if space_below >= bubble_size.y || space_below >= space_above {
            below_y.clamp(min_y, max_y)
        } else {
            (ry - bubble_size.y - gap).clamp(min_y, max_y)
        };
        pos2(x, y)
    } else {
        // Place neatly above-left of the floating companion
        let x = (pet_pos.x - bubble_size.x * 0.55).clamp(min_x, max_x);
        let above_y = pet_pos.y - bubble_size.y - 12.0;
        let y = if above_y >= min_y {
            above_y
        } else {
            (pet_pos.y + 128.0).clamp(min_y, max_y)
        };
        pos2(x, y)
    }
}

/// State & renderer for the sleek docked-below frosted-glass translation popover.
#[derive(Clone)]
pub struct ResultBubbleState {
    pub visible: bool,
    pub pinned: bool,
    pub mode: BubbleMode,
    pub source_expanded: bool,
    pub selected_engine: String,
    copied_notice_secs: f32,
    open_elapsed: f32,
    shimmer_time: f32,
    seen_focus: bool,
    anchor_rect: Option<ScreenRect>,
    measured_height: Option<f32>,
    last_close_btn_rect: Option<Rect>,
    last_pin_btn_rect: Option<Rect>,
    avatar_image: Option<ColorImage>,
    avatar_generation: u64,
    avatar_texture: Option<(u64, TextureHandle)>,
}

impl std::fmt::Debug for ResultBubbleState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResultBubbleState")
            .field("visible", &self.visible)
            .field("pinned", &self.pinned)
            .field("mode", &self.mode)
            .field("source_expanded", &self.source_expanded)
            .field("selected_engine", &self.selected_engine)
            .finish()
    }
}

impl Default for ResultBubbleState {
    fn default() -> Self {
        Self::new()
    }
}

impl ResultBubbleState {
    /// Creates a hidden [`ResultBubbleState`].
    pub fn new() -> Self {
        Self {
            visible: false,
            pinned: false,
            mode: BubbleMode::Hidden,
            source_expanded: false,
            selected_engine: "google_free".to_string(),
            copied_notice_secs: 0.0,
            open_elapsed: 0.0,
            shimmer_time: 0.0,
            seen_focus: false,
            anchor_rect: None,
            measured_height: None,
            last_close_btn_rect: None,
            last_pin_btn_rect: None,
            avatar_image: None,
            avatar_generation: 0,
            avatar_texture: None,
        }
    }

    /// Returns the last rendered screen rect of the header close (`×`) button.
    pub fn close_button_rect(&self) -> Option<Rect> {
        self.last_close_btn_rect
    }

    /// Returns the last rendered screen rect of the header pin (`Ghim`) button.
    pub fn pin_button_rect(&self) -> Option<Rect> {
        self.last_pin_btn_rect
    }

    /// Sets the mini circular avatar displayed inside the popover header (matching the active skin).
    pub fn set_avatar_image(&mut self, image: ColorImage) {
        self.avatar_image = Some(image);
        self.avatar_generation = self.avatar_generation.wrapping_add(1);
        self.avatar_texture = None;
    }

    /// Records the desktop selection rectangle this popover is docked underneath.
    pub fn set_anchor_rect(&mut self, rect: Option<ScreenRect>) {
        self.anchor_rect = rect;
    }

    /// Returns the desktop selection rectangle this popover is anchored to, if any.
    pub fn anchor_rect(&self) -> Option<ScreenRect> {
        self.anchor_rect
    }

    /// Shows a sleek compact shimmer loading popover while OCR/translation runs asynchronously.
    pub fn show_loading(&mut self, source_preview: impl Into<String>) {
        let was_visible = self.is_visible();
        self.visible = true;
        if !was_visible {
            self.open_elapsed = 0.0;
        }
        self.seen_focus = false;
        self.shimmer_time = 0.0;
        self.measured_height = None;
        self.mode = BubbleMode::Loading {
            source_preview: source_preview.into(),
        };
    }

    /// Displays a completed [`TranslationResult`] docked compactly under `capture_rect`.
    pub fn show_result(
        &mut self,
        result: TranslationResult,
        history_id: Option<i64>,
        favorite: bool,
        capture_rect: Option<ScreenRect>,
    ) {
        let was_visible = self.is_visible();
        self.visible = true;
        if !was_visible {
            self.open_elapsed = 0.0;
        }
        self.seen_focus = false;
        // When docked directly under snipped screen text, keep source collapsed by default so
        // the popover stays ultra-compact while the original text sits visibly right above it!
        self.source_expanded = capture_rect.is_none() && result.source_text.chars().count() <= 100;
        self.selected_engine = normalize_engine_id(&result.engine);
        self.copied_notice_secs = 0.0;
        self.anchor_rect = capture_rect;
        self.measured_height = None;
        self.mode = BubbleMode::Result {
            result,
            history_id,
            favorite,
            capture_rect,
        };
    }

    /// Displays a friendly error banner inside the popover.
    pub fn show_error(&mut self, message: impl Into<String>, source_text: impl Into<String>) {
        let was_visible = self.is_visible();
        self.visible = true;
        if !was_visible {
            self.open_elapsed = 0.0;
        }
        self.seen_focus = false;
        self.measured_height = None;
        self.mode = BubbleMode::Error {
            message: message.into(),
            source_text: source_text.into(),
        };
    }

    /// Synchronizes favorite toggle state if the displayed item matches `history_id`.
    pub fn set_favorite(&mut self, history_id: i64, favorite: bool) {
        if let BubbleMode::Result {
            history_id: Some(id),
            favorite: fav,
            ..
        } = &mut self.mode
        {
            if *id == history_id {
                *fav = favorite;
            }
        }
    }

    /// Hides the popover immediately (even if pinned).
    pub fn hide(&mut self) {
        self.visible = false;
        self.pinned = false;
        self.seen_focus = false;
        self.mode = BubbleMode::Hidden;
        self.anchor_rect = None;
        self.measured_height = None;
        self.last_close_btn_rect = None;
        self.last_pin_btn_rect = None;
    }

    /// Dismisses the popover only when it is not pinned.
    pub fn dismiss_if_unpinned(&mut self) -> bool {
        if !self.pinned {
            self.hide();
            true
        } else {
            false
        }
    }

    /// Returns whether the popover is currently visible.
    pub fn is_visible(&self) -> bool {
        self.visible && !matches!(self.mode, BubbleMode::Hidden)
    }

    /// Computes a snug, adaptive outer viewport size so short translations stay sleek & compact
    /// right beneath the captured text while rich Dictionary cards expand gracefully.
    pub fn preferred_size(&self) -> Vec2 {
        let base_w = if let Some(r) = self.anchor_rect {
            (r.width as f32 + 24.0).clamp(436.0, 540.0)
        } else {
            470.0
        };

        match &self.mode {
            BubbleMode::Hidden => Vec2::new(436.0, 120.0),
            BubbleMode::Loading { .. } => Vec2::new(base_w.min(440.0), 108.0),
            BubbleMode::Error { .. } => Vec2::new(base_w.min(460.0), 156.0),
            BubbleMode::Result { result, .. } => {
                let width = if result.dictionary.is_some() {
                    base_w.max(496.0)
                } else {
                    base_w
                };

                if let Some(measured) = self.measured_height {
                    return Vec2::new(width, measured.clamp(150.0, 468.0));
                }

                // Smart initial estimate before first layout measurement
                let mut est_h = 118.0_f32; // header + padding + footer
                let trans_lines =
                    ((result.translated_text.chars().count() as f32) / 48.0).ceil().max(1.0);
                est_h += trans_lines * 24.0;
                if self.source_expanded && !result.source_text.trim().is_empty() {
                    est_h += 54.0;
                } else if !result.source_text.trim().is_empty() {
                    est_h += 24.0;
                }
                if result.dictionary.is_some() {
                    est_h += 210.0;
                }
                if !result.alternatives.is_empty() {
                    est_h += 42.0;
                }
                Vec2::new(width, est_h.clamp(156.0, 468.0))
            }
        }
    }

    /// Renders the frosted-glass docked translation popover and returns any [`BubbleAction`]s.
    pub fn render(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
    ) -> Vec<BubbleAction> {
        let mut actions = Vec::new();
        if !self.is_visible() {
            return actions;
        }

        let dt = ctx.input(|i| {
            if i.unstable_dt > 0.0 && i.unstable_dt < 0.25 {
                i.unstable_dt
            } else {
                1.0 / 60.0
            }
        });
        self.open_elapsed += dt;
        self.shimmer_time += dt;
        let enter_t = ease_out_cubic((self.open_elapsed / 0.17).clamp(0.0, 1.0));

        if enter_t < 0.999 || matches!(self.mode, BubbleMode::Loading { .. }) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }

        if self.copied_notice_secs > 0.0 {
            self.copied_notice_secs = (self.copied_notice_secs - dt).max(0.0);
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hide();
            actions.push(BubbleAction::Close);
            return actions;
        }

        // Smoothly dismiss unpinned popover when user clicks outside onto another app/window
        let viewport_focused = ctx.input(|i| i.viewport().focused);
        if self.open_elapsed >= 0.30 {
            if viewport_focused == Some(true) {
                self.seen_focus = true;
            } else if viewport_focused == Some(false)
                && self.seen_focus
                && !self.pinned
                && !matches!(self.mode, BubbleMode::Loading { .. })
            {
                self.hide();
                actions.push(BubbleAction::Close);
                return actions;
            }
        }

        // Subtle smooth entrance glide (5px -> 0px)
        let glide = (1.0 - enter_t) * 5.0;
        if glide > 0.2 {
            ui.add_space(glide);
        }

        let avatar_tex = self.ensure_avatar_texture(ctx);
        let bg_slot = ui.painter().add(egui::Shape::Noop);

        let card_resp = Frame::NONE
            .outer_margin(Margin::same(3))
            .inner_margin(Margin::symmetric(14, 11))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width()).max(360.0));
                let mode_snapshot = self.mode.clone();

                match mode_snapshot {
                    BubbleMode::Hidden => {}
                    BubbleMode::Loading { source_preview } => {
                        self.render_header_simple(
                            ctx,
                            ui,
                            palette,
                            avatar_tex.as_ref(),
                            "Đang dịch...",
                            &mut actions,
                        );
                        ui.add_space(8.0);
                        render_shimmer_loading(ui, palette, self.shimmer_time, &source_preview);
                    }
                    BubbleMode::Error {
                        message,
                        source_text,
                    } => {
                        self.render_header_simple(
                            ctx,
                            ui,
                            palette,
                            avatar_tex.as_ref(),
                            "Không thể dịch",
                            &mut actions,
                        );
                        ui.add_space(7.0);
                        Frame::NONE
                            .fill(palette.danger_soft)
                            .stroke(Stroke::new(1.0_f32, palette.danger))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::same(9))
                            .show(ui, |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(message).size(13.0).color(palette.danger),
                                    )
                                    .wrap(),
                                );
                            });
                        if !source_text.trim().is_empty() {
                            ui.add_space(7.0);
                            ui.horizontal(|ui| {
                                if ui.button("⟳ Thử Google Free").clicked() {
                                    actions.push(BubbleAction::Retranslate {
                                        text: source_text.clone(),
                                        engine: "google_free".to_string(),
                                    });
                                }
                                if ui.button("Chép gốc").clicked() {
                                    actions.push(BubbleAction::CopyText(source_text));
                                }
                            });
                        }
                    }
                    BubbleMode::Result {
                        result,
                        history_id,
                        mut favorite,
                        capture_rect,
                    } => {
                        // 1. Sleek draggable header: mini avatar + lang pair + engine + latency | Pin + Close
                        let mut right_controls_min_x = f32::INFINITY;
                        let mut pointer_on_header_btn = false;

                        let header_resp = ui.horizontal(|ui| {
                            if let Some(tex) = &avatar_tex {
                                ui.add(Image::new(tex).fit_to_exact_size(Vec2::splat(22.0)));
                            }
                            let lang_pair = format!(
                                "{} → {}",
                                short_lang_tag(&result.source_lang),
                                short_lang_tag(&result.target_lang)
                            );
                            pill_badge(
                                ui,
                                &lang_pair,
                                palette.accent_violet_soft,
                                palette.accent_violet,
                            );

                            let (eng_bg, eng_fg, eng_label) =
                                palette.engine_badge(&result.engine, result.from_cache);
                            pill_badge(ui, &eng_label, eng_bg, eng_fg);

                            if result.is_code {
                                pill_badge(
                                    ui,
                                    "</> Code",
                                    palette.accent_teal_soft,
                                    palette.accent_teal,
                                );
                            }

                            if result.duration_ms > 0.0 && !result.from_cache {
                                ui.label(
                                    RichText::new(format!("{:.0}ms", result.duration_ms))
                                        .size(10.8)
                                        .color(palette.text_muted),
                                );
                            }

                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let glass_btn_bg = if palette.is_dark {
                                    Color32::from_rgba_unmultiplied(18, 30, 56, 186)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 210)
                                };
                                let glass_btn_rim = if palette.is_dark {
                                    Color32::from_rgba_unmultiplied(206, 232, 255, 78)
                                } else {
                                    palette.border
                                };
                                let close_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("×")
                                                .size(15.0)
                                                .color(palette.text_primary)
                                                .strong(),
                                        )
                                        .min_size(Vec2::new(28.0, 24.0))
                                        .fill(glass_btn_bg)
                                        .stroke(Stroke::new(0.95_f32, glass_btn_rim))
                                        .corner_radius(CornerRadius::same(11)),
                                    )
                                    .on_hover_text("Đóng (ESC)");
                                self.last_close_btn_rect = Some(close_resp.rect);
                                right_controls_min_x =
                                    right_controls_min_x.min(close_resp.rect.left());
                                pointer_on_header_btn |=
                                    close_resp.hovered() || close_resp.is_pointer_button_down_on();
                                if close_resp.clicked() {
                                    self.hide();
                                    actions.push(BubbleAction::Close);
                                }

                                let pin_fill = if self.pinned {
                                    Color32::from_rgba_unmultiplied(64, 152, 255, 224)
                                } else {
                                    glass_btn_bg
                                };
                                let pin_fg = if self.pinned {
                                    Color32::WHITE
                                } else {
                                    palette.text_primary
                                };
                                let pin_stroke = if self.pinned {
                                    Stroke::new(
                                        1.0_f32,
                                        Color32::from_rgba_unmultiplied(255, 255, 255, 140),
                                    )
                                } else {
                                    Stroke::new(0.95_f32, glass_btn_rim)
                                };
                                let pin_label = if self.pinned { "Đã ghim" } else { "Ghim" };
                                let pin_resp = ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(pin_label).size(11.3).color(pin_fg),
                                        )
                                        .min_size(Vec2::new(44.0, 24.0))
                                        .fill(pin_fill)
                                        .stroke(pin_stroke)
                                        .corner_radius(CornerRadius::same(11)),
                                    )
                                    .on_hover_text("Ghim thẻ kết quả trên màn hình");
                                self.last_pin_btn_rect = Some(pin_resp.rect);
                                right_controls_min_x =
                                    right_controls_min_x.min(pin_resp.rect.left());
                                pointer_on_header_btn |=
                                    pin_resp.hovered() || pin_resp.is_pointer_button_down_on();
                                if pin_resp.clicked() {
                                    self.pinned = !self.pinned;
                                }
                            });
                        });

                        // Drag ONLY the non-overlapping header area strictly to the left of [Ghim][×]
                        // so `Sense::drag()` NEVER steals clicks from the Close or Pin buttons!
                        let hdr_rect = header_resp.response.rect;
                        let drag_right = (right_controls_min_x - 8.0).min(hdr_rect.right());
                        if drag_right > hdr_rect.left() + 24.0 {
                            let drag_rect = Rect::from_min_max(
                                hdr_rect.min,
                                Pos2::new(drag_right, hdr_rect.max.y),
                            );
                            let drag_hdr = ui.interact(
                                drag_rect,
                                ui.id().with("pili_bubble_hdr_drag"),
                                Sense::click_and_drag(),
                            );
                            if drag_hdr.secondary_clicked() {
                                self.hide();
                                actions.push(BubbleAction::Close);
                            } else if drag_hdr.drag_started() && !pointer_on_header_btn {
                                self.pinned = true;
                                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                        }

                        ui.add_space(6.0);

                        // 2. Adaptive Scrollable Body — TRANSLATION FIRST right below screen text!
                        let body_max_h = 336.0_f32;
                        ScrollArea::vertical()
                            .id_salt("pili_result_bubble_body")
                            .max_height(body_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                Frame::NONE
                                    .inner_margin(Margin {
                                        left: 0,
                                        right: 8,
                                        top: 0,
                                        bottom: 2,
                                    })
                                    .show(ui, |ui| {
                                        // 2a. Hero translated text right at the top
                                        let translated = if result.translated_text.trim().is_empty()
                                        {
                                            "(Không có nội dung dịch)".to_string()
                                        } else {
                                            result.translated_text.clone()
                                        };
                                        ui.add(
                                            Label::new(
                                                RichText::new(translated)
                                                    .size(16.0)
                                                    .color(palette.text_primary)
                                                    .strong(),
                                            )
                                            .selectable(true)
                                            .wrap(),
                                        );

                                        // Phonetic / transliteration (skip if identical to Dictionary IPA)
                                        let translit = result.transliteration.trim();
                                        let duplicates_dict_phonetic = result
                                            .dictionary
                                            .as_ref()
                                            .is_some_and(|d| d.phonetic.trim() == translit);
                                        if !translit.is_empty() && !duplicates_dict_phonetic {
                                            ui.add_space(2.0);
                                            ui.add(
                                                Label::new(
                                                    RichText::new(translit)
                                                        .size(12.2)
                                                        .italics()
                                                        .color(palette.accent_teal),
                                                )
                                                .selectable(true)
                                                .wrap(),
                                            );
                                        }

                                        // 2b. Compact collapsible original/OCR text right underneath
                                        if !result.source_text.trim().is_empty() {
                                            ui.add_space(6.0);
                                            if self.source_expanded {
                                                subcard_frame(palette).show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new("▾ Văn bản gốc")
                                                                    .size(11.0)
                                                                    .color(palette.text_muted),
                                                            )
                                                            .frame(false),
                                                        )
                                                        .clicked()
                                                    {
                                                        self.source_expanded = false;
                                                        self.measured_height = None;
                                                    }
                                                    let src_rt = if result.is_code {
                                                        RichText::new(&result.source_text)
                                                            .monospace()
                                                            .size(12.2)
                                                            .color(palette.text_secondary)
                                                    } else {
                                                        RichText::new(&result.source_text)
                                                            .size(12.6)
                                                            .color(palette.text_secondary)
                                                    };
                                                    ui.add(
                                                        Label::new(src_rt).selectable(true).wrap(),
                                                    );
                                                });
                                            } else {
                                                let preview_line =
                                                    truncate_chars(&result.source_text.replace('\n', " "), 66);
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(format!(
                                                                "▸ Gốc: {preview_line}"
                                                            ))
                                                            .size(11.6)
                                                            .color(palette.text_muted),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text("Nhấn để mở toàn bộ văn bản gốc")
                                                    .clicked()
                                                {
                                                    self.source_expanded = true;
                                                    self.measured_height = None;
                                                }
                                            }
                                        }

                                        // 2c. Rich Dictionary Card (word + IPA + POS + definitions)
                                        if let Some(dict) = &result.dictionary {
                                            ui.add_space(8.0);
                                            render_dictionary_card(
                                                ui,
                                                palette,
                                                dict,
                                                &result.source_lang,
                                                &mut actions,
                                            );
                                        }

                                        // 2d. Alternative translation Liquid Glass chips
                                        if !result.alternatives.is_empty() {
                                            ui.add_space(7.0);
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    RichText::new("Nghĩa khác:")
                                                        .size(11.2)
                                                        .color(palette.text_muted),
                                                );
                                                let chip_fill = if palette.is_dark {
                                                    Color32::from_rgba_unmultiplied(
                                                        22, 36, 66, 194,
                                                    )
                                                } else {
                                                    Color32::from_rgba_unmultiplied(
                                                        255, 255, 255, 212,
                                                    )
                                                };
                                                let chip_rim = if palette.is_dark {
                                                    Color32::from_rgba_unmultiplied(
                                                        198, 228, 255, 72,
                                                    )
                                                } else {
                                                    palette.border
                                                };
                                                for alt in result.alternatives.iter().take(5) {
                                                    if ui
                                                        .add(
                                                            egui::Button::new(
                                                                RichText::new(alt)
                                                                    .size(11.6)
                                                                    .color(palette.text_primary),
                                                            )
                                                            .fill(chip_fill)
                                                            .stroke(Stroke::new(0.95_f32, chip_rim))
                                                            .corner_radius(CornerRadius::same(11)),
                                                        )
                                                        .on_hover_text("Nhấn để chép")
                                                        .clicked()
                                                    {
                                                        self.copied_notice_secs = 1.6;
                                                        actions.push(BubbleAction::CopyText(
                                                            alt.clone(),
                                                        ));
                                                    }
                                                }
                                            });
                                        }
                                    });
                            });

                        // Subtle Liquid Glass hairline divider
                        ui.add_space(6.0);
                        let (div_rect, _) = ui.allocate_exact_size(
                            Vec2::new(ui.available_width(), 1.0),
                            Sense::hover(),
                        );
                        ui.painter().line_segment(
                            [div_rect.left_center(), div_rect.right_center()],
                            Stroke::new(
                                1.0_f32,
                                if palette.is_dark {
                                    Color32::from_rgba_unmultiplied(210, 232, 255, 42)
                                } else {
                                    Color32::from_rgba_unmultiplied(150, 178, 218, 96)
                                },
                            ),
                        );
                        ui.add_space(6.0);

                        // 3. Sleek Compact Liquid Glass Footer Action Bar
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(5.5, 5.0);

                            if compact_footer_btn(ui, palette, "Chép", "Sao chép bản dịch", true) {
                                self.copied_notice_secs = 1.6;
                                actions.push(BubbleAction::CopyText(
                                    result.translated_text.clone(),
                                ));
                            }

                            if compact_footer_btn(
                                ui,
                                palette,
                                "Gốc",
                                "Sao chép văn bản gốc",
                                false,
                            ) {
                                self.copied_notice_secs = 1.6;
                                actions.push(BubbleAction::CopyText(result.source_text.clone()));
                            }

                            if compact_footer_btn(ui, palette, "🔊 Nghe", "Đọc phát âm", false) {
                                let audio_url = result
                                    .dictionary
                                    .as_ref()
                                    .map(|d| d.audio_url.clone())
                                    .unwrap_or_default();
                                actions.push(BubbleAction::Speak {
                                    text: result.source_text.clone(),
                                    lang: result.source_lang.clone(),
                                    audio_url,
                                });
                            }

                            if let Some(hid) = history_id {
                                let star_label = if favorite { "★ Đã lưu" } else { "☆ Lưu" };
                                let star_color = if favorite {
                                    palette.gold
                                } else {
                                    palette.text_primary
                                };
                                let star_fill = if favorite {
                                    Color32::from_rgba_unmultiplied(116, 86, 28, 178)
                                } else if palette.is_dark {
                                    Color32::from_rgba_unmultiplied(18, 30, 56, 188)
                                } else {
                                    Color32::from_rgba_unmultiplied(255, 255, 255, 212)
                                };
                                let star_rim = if favorite {
                                    Color32::from_rgba_unmultiplied(254, 218, 112, 155)
                                } else if palette.is_dark {
                                    Color32::from_rgba_unmultiplied(206, 232, 255, 76)
                                } else {
                                    palette.border
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(star_label).size(11.8).color(star_color),
                                        )
                                        .fill(star_fill)
                                        .stroke(Stroke::new(0.95_f32, star_rim))
                                        .corner_radius(CornerRadius::same(11)),
                                    )
                                    .on_hover_text("Lưu vào Sổ từ yêu thích")
                                    .clicked()
                                {
                                    favorite = !favorite;
                                    if let BubbleMode::Result {
                                        favorite: fav_ref, ..
                                    } = &mut self.mode
                                    {
                                        *fav_ref = favorite;
                                    }
                                    actions.push(BubbleAction::ToggleFavorite(hid));
                                }
                            }

                            if let Some(rect) = capture_rect {
                                if compact_footer_btn(
                                    ui,
                                    palette,
                                    "Dịch đè",
                                    "Hiển thị bản dịch đè lên vùng đã khoanh",
                                    false,
                                ) {
                                    actions.push(BubbleAction::ShowInPlace {
                                        result: result.clone(),
                                        rect,
                                    });
                                }
                            }

                            let prev_engine = self.selected_engine.clone();
                            ComboBox::from_id_salt("pili_bubble_retranslate_engine")
                                .width(104.0)
                                .selected_text(engine_display_name(&self.selected_engine))
                                .show_ui(ui, |ui| {
                                    for &(id, label) in RETRANSLATE_ENGINES {
                                        ui.selectable_value(
                                            &mut self.selected_engine,
                                            id.to_string(),
                                            label,
                                        );
                                    }
                                });
                            if self.selected_engine != prev_engine {
                                actions.push(BubbleAction::Retranslate {
                                    text: result.source_text.clone(),
                                    engine: self.selected_engine.clone(),
                                });
                            }

                            if self.copied_notice_secs > 0.0 {
                                ui.label(
                                    RichText::new("✔ Đã chép")
                                        .size(11.5)
                                        .color(palette.success)
                                        .strong(),
                                );
                            }
                        });
                    }
                }
            });

        // Commit genuine multi-layer Liquid Glass optical crystal slab behind card content
        let card_rect = card_resp.response.rect;
        ui.painter().set(
            bg_slot,
            liquid_glass_surface_shape(card_rect, 18.0, palette, enter_t, false),
        );

        // Track actual rendered card height cleanly so the outer viewport hugs content snugly!
        let actual_h = card_rect.height() + 12.0;
        if actual_h.is_finite() && actual_h > 40.0 {
            self.measured_height = Some(actual_h);
        }

        actions
    }

    fn ensure_avatar_texture(&mut self, ctx: &Context) -> Option<TextureHandle> {
        if let Some((gen, handle)) = &self.avatar_texture {
            if *gen == self.avatar_generation {
                return Some(handle.clone());
            }
        }
        let img = self.avatar_image.as_ref()?;
        let handle = ctx.load_texture(
            format!("pili_bubble_avatar_{}", self.avatar_generation),
            img.clone(),
            TextureOptions::LINEAR,
        );
        self.avatar_texture = Some((self.avatar_generation, handle.clone()));
        Some(handle)
    }

    fn render_header_simple(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
        avatar_tex: Option<&TextureHandle>,
        title: &str,
        actions: &mut Vec<BubbleAction>,
    ) {
        let mut close_left_x = f32::INFINITY;
        let mut close_hovered = false;
        let hdr = ui.horizontal(|ui| {
            if let Some(tex) = avatar_tex {
                ui.add(Image::new(tex).fit_to_exact_size(Vec2::splat(22.0)));
            }
            pill_badge(
                ui,
                title,
                palette.accent_violet_soft,
                palette.accent_violet,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let glass_btn_bg = if palette.is_dark {
                    Color32::from_rgba_unmultiplied(18, 30, 56, 186)
                } else {
                    Color32::from_rgba_unmultiplied(255, 255, 255, 210)
                };
                let glass_btn_rim = if palette.is_dark {
                    Color32::from_rgba_unmultiplied(206, 232, 255, 78)
                } else {
                    palette.border
                };
                let close_resp = ui
                    .add(
                        egui::Button::new(
                            RichText::new("×")
                                .size(15.0)
                                .color(palette.text_primary)
                                .strong(),
                        )
                        .min_size(Vec2::new(28.0, 24.0))
                        .fill(glass_btn_bg)
                        .stroke(Stroke::new(0.95_f32, glass_btn_rim))
                        .corner_radius(CornerRadius::same(11)),
                    )
                    .on_hover_text("Đóng (ESC)");
                self.last_close_btn_rect = Some(close_resp.rect);
                close_left_x = close_resp.rect.left();
                close_hovered = close_resp.hovered() || close_resp.is_pointer_button_down_on();
                if close_resp.clicked() {
                    self.hide();
                    actions.push(BubbleAction::Close);
                }
            });
        });

        let hdr_rect = hdr.response.rect;
        let drag_right = (close_left_x - 8.0).min(hdr_rect.right());
        if drag_right > hdr_rect.left() + 24.0 {
            let drag_rect =
                Rect::from_min_max(hdr_rect.min, Pos2::new(drag_right, hdr_rect.max.y));
            let drag_hdr = ui.interact(
                drag_rect,
                ui.id().with("pili_bubble_simple_drag"),
                Sense::click_and_drag(),
            );
            if drag_hdr.secondary_clicked() {
                self.hide();
                actions.push(BubbleAction::Close);
            } else if drag_hdr.drag_started() && !close_hovered {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }
    }
}

/// Renders a sleek animated 60fps Liquid Glass shimmer loading bar inside the compact docked popover.
fn render_shimmer_loading(ui: &mut Ui, palette: &ThemePalette, t: f32, source_preview: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.add_space(4.0);
        let subtitle = if source_preview.trim().is_empty() {
            "Đang đọc chữ & dịch ngay bên dưới..."
        } else {
            "Đang dịch mượt với AI & Free Engine..."
        };
        ui.label(
            RichText::new(subtitle)
                .size(13.0)
                .color(palette.text_secondary),
        );
    });
    ui.add_space(7.0);

    let avail_w = ui.available_width().max(200.0);
    for (idx, frac) in [(0, 0.94_f32), (1, 0.68_f32)] {
        let bar_size = Vec2::new(avail_w * frac, 10.0);
        let (rect, _) = ui.allocate_exact_size(bar_size, Sense::hover());
        let painter = ui.painter();
        let base_col = if palette.is_dark {
            Color32::from_rgba_unmultiplied(255, 255, 255, 20)
        } else {
            Color32::from_rgba_unmultiplied(190, 212, 240, 150)
        };
        painter.rect_filled(rect, CornerRadius::same(5), base_col);

        // Smooth sweeping Liquid Glass ice-white specular wave
        let phase = ((t * 1.35 + idx as f32 * 0.22).fract() * 1.4) - 0.2;
        let hi_w = rect.width() * 0.36;
        let hi_x = rect.left() + phase * rect.width();
        let hi_rect =
            Rect::from_min_size(Pos2::new(hi_x, rect.top()), Vec2::new(hi_w, rect.height()))
                .intersect(rect);
        if hi_rect.width() > 1.0 {
            let hi_col = if palette.is_dark {
                Color32::from_rgba_unmultiplied(166, 224, 255, 130)
            } else {
                Color32::from_rgba_unmultiplied(72, 160, 255, 105)
            };
            painter.rect_filled(hi_rect, CornerRadius::same(5), hi_col);
        }
        if idx == 0 {
            ui.add_space(5.0);
        }
    }
}

fn compact_footer_btn(
    ui: &mut Ui,
    palette: &ThemePalette,
    label: &str,
    tooltip: &str,
    primary: bool,
) -> bool {
    let fill = if primary {
        if palette.is_dark {
            Color32::from_rgba_unmultiplied(64, 152, 255, 236)
        } else {
            Color32::from_rgb(24, 126, 246)
        }
    } else if palette.is_dark {
        Color32::from_rgba_unmultiplied(18, 30, 56, 188)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 212)
    };
    let rim = if primary {
        Color32::from_rgba_unmultiplied(255, 255, 255, 145)
    } else if palette.is_dark {
        Color32::from_rgba_unmultiplied(206, 232, 255, 76)
    } else {
        palette.border
    };
    let fg = if primary {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(11.8).color(fg).strong())
            .fill(fill)
            .stroke(Stroke::new(0.95_f32, rim))
            .corner_radius(CornerRadius::same(11)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

fn render_dictionary_card(
    ui: &mut Ui,
    palette: &ThemePalette,
    dict: &DictionaryEntry,
    source_lang: &str,
    actions: &mut Vec<BubbleAction>,
) {
    let dict_bg = if palette.is_dark {
        Color32::from_rgba_unmultiplied(16, 27, 50, 186)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 206)
    };
    let dict_rim = if palette.is_dark {
        Color32::from_rgba_unmultiplied(198, 228, 255, 68)
    } else {
        Color32::from_rgba_unmultiplied(166, 198, 236, 185)
    };
    let dict_resp = Frame::NONE
        .fill(dict_bg)
        .stroke(Stroke::new(1.0_f32, dict_rim))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&dict.word)
                        .size(15.5)
                        .strong()
                        .color(palette.text_primary),
                );
                if !dict.phonetic.trim().is_empty() {
                    ui.label(
                        RichText::new(&dict.phonetic)
                            .size(13.0)
                            .color(palette.accent_teal),
                    );
                }
                if ui
                    .add(
                        egui::Button::new(RichText::new("🔊").size(12.2).color(Color32::WHITE))
                            .fill(palette.accent_violet_soft)
                            .stroke(Stroke::new(
                                0.9_f32,
                                Color32::from_rgba_unmultiplied(255, 255, 255, 96),
                            ))
                            .corner_radius(CornerRadius::same(10)),
                    )
                    .on_hover_text("Nghe phát âm chuẩn")
                    .clicked()
                {
                    actions.push(BubbleAction::Speak {
                        text: dict.word.clone(),
                        lang: source_lang.to_string(),
                        audio_url: dict.audio_url.clone(),
                    });
                }
            });

            for meaning in dict.meanings.iter().take(4) {
                ui.add_space(5.0);
                if !meaning.part_of_speech.trim().is_empty() {
                    pill_badge(
                        ui,
                        meaning.part_of_speech.trim(),
                        palette.accent_teal_soft,
                        palette.accent_teal,
                    );
                    ui.add_space(2.0);
                }

                for (idx, def) in meaning.definitions.iter().take(3).enumerate() {
                    ui.add(
                        Label::new(
                            RichText::new(format!("{}. {}", idx + 1, def))
                                .size(12.8)
                                .color(palette.text_primary),
                        )
                        .selectable(true)
                        .wrap(),
                    );
                }

                for ex in meaning.examples.iter().take(2) {
                    ui.add(
                        Label::new(
                            RichText::new(format!("   \"{ex}\""))
                                .size(12.0)
                                .italics()
                                .color(palette.text_muted),
                        )
                        .selectable(true)
                        .wrap(),
                    );
                }

                if !meaning.synonyms.is_empty() {
                    ui.add_space(3.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Đồng nghĩa:")
                                .size(11.3)
                                .color(palette.text_muted),
                        );
                        let syn_fill = if palette.is_dark {
                            Color32::from_rgba_unmultiplied(24, 38, 70, 198)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 215)
                        };
                        let syn_rim = if palette.is_dark {
                            Color32::from_rgba_unmultiplied(198, 228, 255, 68)
                        } else {
                            palette.border
                        };
                        for syn in meaning.synonyms.iter().take(5) {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(syn)
                                            .size(11.3)
                                            .color(palette.accent_violet),
                                    )
                                    .fill(syn_fill)
                                    .stroke(Stroke::new(0.9_f32, syn_rim))
                                    .corner_radius(CornerRadius::same(10)),
                                )
                                .on_hover_text("Nhấn để chép từ đồng nghĩa")
                                .clicked()
                            {
                                actions.push(BubbleAction::CopyText(syn.clone()));
                            }
                        }
                    });
                }
            }
        });
    decorate_liquid_glass_rect(ui.painter(), dict_resp.response.rect, 14.0, palette, 0.72);
}

/// Clean Liquid Glass overlay positioned directly over `capture_rect` showing auto-fitted translated text.
#[derive(Debug, Clone, Default)]
pub struct InPlaceOverlayState {
    pub visible: bool,
    pub text: String,
    pub rect: ScreenRect,
    pub source_lang: String,
    pub target_lang: String,
}

impl InPlaceOverlayState {
    /// Creates an inactive [`InPlaceOverlayState`].
    pub fn new() -> Self {
        Self::default()
    }

    /// Shows the translated text directly over `rect`.
    pub fn show(&mut self, result: &TranslationResult, rect: ScreenRect) {
        self.visible = true;
        self.text = result.translated_text.clone();
        self.rect = rect;
        self.source_lang = result.source_lang.clone();
        self.target_lang = result.target_lang.clone();
    }

    /// Hides the in-place overlay.
    pub fn hide(&mut self) {
        self.visible = false;
    }

    /// Returns whether the in-place overlay is visible.
    pub fn is_visible(&self) -> bool {
        self.visible
    }

    /// Computes a clean auto-fitted font size (`11.5..=22.0`) based on box area and text length.
    pub fn fitted_font_size(&self, avail_w: f32, avail_h: f32) -> f32 {
        let chars = self.text.chars().count().max(1) as f32;
        let area = (avail_w.max(60.0) * avail_h.max(28.0)) * 0.62;
        let approx = (area / (chars * 0.62)).sqrt();
        approx.clamp(11.5, 22.0)
    }

    /// Renders the Liquid Glass in-place overlay. Returns `true` when closed by click or ESC.
    pub fn render(&mut self, ctx: &Context, ui: &mut Ui, palette: &ThemePalette) -> bool {
        if !self.visible {
            return false;
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.hide();
            return true;
        }

        let full_rect = ui.available_rect_before_wrap();
        let font_size = self.fitted_font_size(full_rect.width(), full_rect.height());
        let bg_slot = ui.painter().add(egui::Shape::Noop);

        let mut closed = ctx.input(|i| i.pointer.secondary_clicked());
        let card_resp = Frame::NONE
            .outer_margin(Margin::same(2))
            .inner_margin(Margin::symmetric(11, 8))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let close_bg = if palette.is_dark {
                            Color32::from_rgba_unmultiplied(18, 30, 56, 196)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 255, 255, 215)
                        };
                        let close_rim = if palette.is_dark {
                            Color32::from_rgba_unmultiplied(206, 232, 255, 84)
                        } else {
                            palette.border
                        };
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×")
                                        .size(13.5)
                                        .color(palette.text_primary)
                                        .strong(),
                                )
                                .min_size(Vec2::new(24.0, 20.0))
                                .fill(close_bg)
                                .stroke(Stroke::new(0.9_f32, close_rim))
                                .corner_radius(CornerRadius::same(10)),
                            )
                            .on_hover_text("Đóng lớp phủ (Click / ESC)")
                            .clicked()
                        {
                            closed = true;
                        }
                    });
                });
                ScrollArea::vertical()
                    .id_salt("pili_inplace_scroll")
                    .show(ui, |ui| {
                        let lbl = ui.add(
                            Label::new(
                                RichText::new(&self.text)
                                    .size(font_size)
                                    .color(palette.text_primary),
                            )
                            .sense(Sense::click())
                            .wrap(),
                        );
                        if lbl.clicked() {
                            closed = true;
                        }
                    });
                if full_rect.height() >= 56.0 {
                    ui.with_layout(Layout::right_to_left(Align::BOTTOM), |ui| {
                        ui.label(
                            RichText::new("Click / ESC để đóng")
                                .size(10.5)
                                .color(palette.text_muted),
                        );
                    });
                }
            });

        if ctx.input(|i| i.pointer.primary_clicked()) {
            closed = true;
        }

        ui.painter().set(
            bg_slot,
            liquid_glass_surface_shape(card_resp.response.rect, 14.0, palette, 0.96, false),
        );

        if closed {
            self.hide();
        }
        closed
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn normalize_engine_id(engine: &str) -> String {
    let lower = engine.trim().to_ascii_lowercase();
    if lower.contains("azure") {
        "azure_translator".to_string()
    } else if lower.contains("lingva") {
        "lingva_free".to_string()
    } else if lower.contains("mymemory") {
        "mymemory_free".to_string()
    } else if lower.contains("ollama") {
        "ollama_local".to_string()
    } else {
        "google_free".to_string()
    }
}

fn engine_display_name(id: &str) -> &'static str {
    RETRANSLATE_ENGINES
        .iter()
        .find(|(k, _)| *k == id)
        .map(|(_, label)| *label)
        .unwrap_or("Google Free")
}
