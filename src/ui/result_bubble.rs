//! Flagship 3-mode docked **Frosted Glass** Translation Popover (`Obsidian Frost`,
//! `Porcelain Milk`, and `Sakura Atelier` with top speech caret), editorial Dictionary view,
//! unboxed geometric vector icon actions, and translucent In-Place Translation Overlay.

use std::time::Duration;

use egui::{
    pos2, Align, Color32, ColorImage, Context, CornerRadius, CursorIcon, Frame, Key, Label, Layout,
    Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, Ui, Vec2, ViewportCommand,
};

use crate::models::{DictionaryEntry, ScreenRect, TranslationResult};
use crate::ui::icons::PiliIcon;
use crate::ui::theme::{
    font_bold, font_italic, font_regular, icon_button, liquid_glass_card_with_caret_shape,
    liquid_glass_surface_shape, short_lang_tag, ThemePalette, UiThemeMode,
};

/// Transparent outer margin around the floating card so the 6-layer Gaussian drop shadow
/// (and Sakura's top speech caret) never clip at the viewport edge.
const SHADOW_PAD_X: f32 = 14.0;
const SHADOW_PAD_TOP: f32 = 14.0;
const SHADOW_PAD_TOP_CARET: f32 = 18.0;
const SHADOW_PAD_BOTTOM: f32 = 16.0;

/// Engine options offered in the quiet on-the-fly re-translate popup menu.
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

/// State & renderer for the flagship 3-mode docked frosted-glass translation popover.
#[derive(Clone)]
pub struct ResultBubbleState {
    pub visible: bool,
    pub pinned: bool,
    pub mode: BubbleMode,
    pub source_expanded: bool,
    pub selected_engine: String,
    engine_menu_open: bool,
    copied_notice_secs: f32,
    open_elapsed: f32,
    shimmer_time: f32,
    seen_focus: bool,
    anchor_rect: Option<ScreenRect>,
    measured_height: Option<f32>,
    last_close_btn_rect: Option<Rect>,
    last_pin_btn_rect: Option<Rect>,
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
            engine_menu_open: false,
            copied_notice_secs: 0.0,
            open_elapsed: 0.0,
            shimmer_time: 0.0,
            seen_focus: false,
            anchor_rect: None,
            measured_height: None,
            last_close_btn_rect: None,
            last_pin_btn_rect: None,
        }
    }

    /// Returns the last rendered screen rect of the close (`×`) icon button.
    pub fn close_button_rect(&self) -> Option<Rect> {
        self.last_close_btn_rect
    }

    /// Returns the last rendered screen rect of the pin icon button.
    pub fn pin_button_rect(&self) -> Option<Rect> {
        self.last_pin_btn_rect
    }

    /// Kept for backwards compatibility with `PiliApp`; the redesigned minimalist popover
    /// omits the avatar thumbnail to keep the card airy and uncluttered.
    pub fn set_avatar_image(&mut self, _image: ColorImage) {}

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
        self.engine_menu_open = false;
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
        // Keep original source collapsed by default so the floating popover stays pure & airy;
        // users can toggle source preview anytime with one quiet click!
        self.source_expanded = false;
        self.engine_menu_open = false;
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
        self.engine_menu_open = false;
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
        self.engine_menu_open = false;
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

    /// Computes a snug, adaptive outer viewport size (including transparent 14px shadow margin
    /// so the 6-layer feathered ambient shadow & Sakura caret never clip at HWND borders).
    pub fn preferred_size(&self) -> Vec2 {
        let shadow_w = SHADOW_PAD_X * 2.0;
        let shadow_h = SHADOW_PAD_TOP_CARET + SHADOW_PAD_BOTTOM;
        let base_w = if let Some(r) = self.anchor_rect {
            (r.width as f32 + shadow_w + 18.0).clamp(454.0, 560.0)
        } else {
            484.0
        };

        match &self.mode {
            BubbleMode::Hidden => Vec2::new(454.0, 148.0),
            BubbleMode::Loading { .. } => Vec2::new(base_w.min(456.0), 132.0),
            BubbleMode::Error { .. } => Vec2::new(base_w.min(474.0), 178.0),
            BubbleMode::Result { result, .. } => {
                let width = if result.dictionary.is_some() {
                    base_w.max(514.0)
                } else {
                    base_w
                };

                if let Some(measured) = self.measured_height {
                    return Vec2::new(width, measured.clamp(144.0, 510.0));
                }

                // Accurate multi-line estimate before first egui measurement
                let mut est_h = shadow_h + 114.0;
                let chars_per_line = ((width - shadow_w - 40.0) / 8.8).max(34.0);
                let trans_lines = result
                    .translated_text
                    .lines()
                    .map(|line| {
                        ((line.chars().count() as f32) / chars_per_line)
                            .ceil()
                            .max(1.0)
                    })
                    .sum::<f32>()
                    .max(1.0);
                est_h += trans_lines * 26.0;
                if self.source_expanded && !result.source_text.trim().is_empty() {
                    est_h += 58.0;
                }
                if result.dictionary.is_some() {
                    est_h += 210.0;
                }
                if !result.alternatives.is_empty() {
                    est_h += 38.0;
                }
                Vec2::new(width, est_h.clamp(170.0, 510.0))
            }
        }
    }

    /// Renders the 3-mode frosted-glass docked translation popover and returns any [`BubbleAction`]s.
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

        // Dismiss unpinned popover when user clicks outside onto another window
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

        // Subtle smooth entrance glide (4px -> 0px)
        let glide = (1.0 - enter_t) * 4.0;
        if glide > 0.2 {
            ui.add_space(glide);
        }

        let is_sakura = palette.mode == UiThemeMode::Sakura;
        let top_pad = if is_sakura {
            SHADOW_PAD_TOP_CARET
        } else {
            SHADOW_PAD_TOP
        };
        let bg_slot = ui.painter().add(egui::Shape::Noop);

        let card_resp = Frame::NONE
            .outer_margin(Margin {
                left: SHADOW_PAD_X as i8,
                right: SHADOW_PAD_X as i8,
                top: top_pad as i8,
                bottom: SHADOW_PAD_BOTTOM as i8,
            })
            .inner_margin(Margin::symmetric(20, 16))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width()).max(340.0));
                let mode_snapshot = self.mode.clone();

                match mode_snapshot {
                    BubbleMode::Hidden => {}
                    BubbleMode::Loading { source_preview } => {
                        self.render_header_simple(ctx, ui, palette, "Đang dịch...", &mut actions);
                        ui.add_space(10.0);
                        render_shimmer_loading(ui, palette, self.shimmer_time, &source_preview);
                    }
                    BubbleMode::Error {
                        message,
                        source_text,
                    } => {
                        self.render_header_simple(ctx, ui, palette, "Không thể dịch", &mut actions);
                        ui.add_space(10.0);
                        Frame::NONE
                            .fill(palette.danger_soft)
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 9))
                            .show(ui, |ui| {
                                ui.add(
                                    Label::new(
                                        RichText::new(message)
                                            .font(font_regular(13.2))
                                            .color(palette.danger),
                                    )
                                    .wrap(),
                                );
                            });
                        if !source_text.trim().is_empty() {
                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if tonal_pill_button(
                                    ui,
                                    "Thử Google Free",
                                    palette.tag_bg,
                                    palette.tag_fg,
                                ) {
                                    actions.push(BubbleAction::Retranslate {
                                        text: source_text.clone(),
                                        engine: "google_free".to_string(),
                                    });
                                }
                                if tonal_pill_button(
                                    ui,
                                    "Chép gốc",
                                    palette.tag_bg,
                                    palette.text_secondary,
                                ) {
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
                        if is_sakura {
                            self.render_sakura_result(
                                ctx,
                                ui,
                                palette,
                                &result,
                                history_id,
                                &mut favorite,
                                capture_rect,
                                &mut actions,
                            );
                        } else {
                            self.render_obsidian_or_porcelain_result(
                                ctx,
                                ui,
                                palette,
                                &result,
                                history_id,
                                &mut favorite,
                                capture_rect,
                                &mut actions,
                            );
                        }
                    }
                }
            });

        // Paint flagship frosted glass card (+ seamless top speech caret on Sakura Atelier!)
        let card_rect = card_resp.response.rect;
        let card_shape = if is_sakura {
            liquid_glass_card_with_caret_shape(
                card_rect,
                18.0,
                Some(card_rect.center().x),
                palette,
                enter_t,
            )
        } else {
            liquid_glass_surface_shape(card_rect, 16.0, palette, enter_t, false)
        };
        ui.painter().set(bg_slot, card_shape);

        // Keep viewport height snugly fitted to card + shadow breathing room
        let actual_h = card_rect.height() + top_pad + SHADOW_PAD_BOTTOM + 6.0;
        if actual_h.is_finite() && actual_h > 48.0 {
            self.measured_height = Some(actual_h);
        }

        actions
    }

    /// **Concept A (Obsidian Frost) & Concept B (Porcelain Milk)** layout:
    /// - Top quiet meta line (`EN → VI · Azure` muted on Obsidian; soft sky-mist pill on Porcelain)
    /// - Spacious editorial multi-line translation / rich Dictionary body
    /// - Crisp `1px` hairline divider
    /// - Whisper-quiet unboxed vector icon footer (`Copy`, `Speaker`, `Pin`, `Star`, optional `Layers` / `Eye` on left; `Close` isolated on far right)
    #[allow(clippy::too_many_arguments)]
    fn render_obsidian_or_porcelain_result(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
        result: &TranslationResult,
        history_id: Option<i64>,
        favorite: &mut bool,
        capture_rect: Option<ScreenRect>,
        actions: &mut Vec<BubbleAction>,
    ) {
        // 1. Quiet Top Meta Row (acts as draggable handle strictly outside the meta click area)
        let mut meta_right_x = ui.min_rect().left();
        let mut pointer_on_meta_btn = false;

        let hdr_resp = ui.horizontal(|ui| {
            let lang_pair = format!(
                "{} → {}",
                short_lang_tag(&result.source_lang),
                short_lang_tag(&result.target_lang)
            );
            let eng_short = short_engine_label(&result.engine, result.from_cache);
            let meta_text = if result.is_code {
                format!("{lang_pair} · {eng_short} · </>")
            } else {
                format!("{lang_pair} · {eng_short}")
            };

            let meta_resp = if palette.mode == UiThemeMode::Porcelain {
                // Concept B: tiny soft sky-mist borderless pill
                let galley = ui.painter().layout_no_wrap(
                    meta_text.clone(),
                    font_regular(12.0),
                    palette.tag_fg,
                );
                let pill_size = Vec2::new(galley.size().x + 18.0, 22.0);
                let (rect, resp) = ui.allocate_exact_size(pill_size, Sense::click());
                let resp = resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Nhấn để đổi engine dịch lại");
                let bg = if resp.hovered() || self.engine_menu_open {
                    palette.accent_soft
                } else {
                    palette.tag_bg
                };
                ui.painter().rect_filled(rect, CornerRadius::same(11), bg);
                ui.painter().galley(
                    Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
                    galley,
                    palette.tag_fg,
                );
                resp
            } else {
                // Concept A: whisper-quiet muted text on Obsidian
                let text_col = if self.engine_menu_open {
                    palette.text_primary
                } else {
                    palette.text_secondary
                };
                let galley =
                    ui.painter()
                        .layout_no_wrap(meta_text.clone(), font_regular(12.4), text_col);
                let (rect, resp) = ui.allocate_exact_size(
                    Vec2::new(galley.size().x + 4.0, 20.0),
                    Sense::click(),
                );
                let resp = resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text("Nhấn để đổi engine dịch lại");
                let col = if resp.hovered() || self.engine_menu_open {
                    palette.text_primary
                } else {
                    palette.text_secondary
                };
                ui.painter().galley(
                    Pos2::new(rect.left(), rect.center().y - galley.size().y * 0.5),
                    ui.painter()
                        .layout_no_wrap(meta_text, font_regular(12.4), col),
                    col,
                );
                resp
            };

            meta_right_x = meta_resp.rect.right();
            pointer_on_meta_btn |= meta_resp.hovered() || meta_resp.is_pointer_button_down_on();
            if meta_resp.clicked() {
                self.engine_menu_open = !self.engine_menu_open;
                self.measured_height = None;
            }

            if self.copied_notice_secs > 0.0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new("Đã chép")
                            .font(font_bold(11.4))
                            .color(palette.success),
                    );
                });
            }
        });

        // Header drag zone strictly to the right of the clickable meta badge
        let hdr_rect = hdr_resp.response.rect;
        let drag_left = (meta_right_x + 8.0).min(hdr_rect.right());
        if hdr_rect.right() - drag_left > 24.0 {
            let drag_rect =
                Rect::from_min_max(Pos2::new(drag_left, hdr_rect.top()), hdr_rect.max);
            let drag_hdr = ui.interact(
                drag_rect,
                ui.id().with("pili_bubble_hdr_drag"),
                Sense::click_and_drag(),
            );
            if drag_hdr.secondary_clicked() {
                self.hide();
                actions.push(BubbleAction::Close);
            } else if drag_hdr.drag_started() && !pointer_on_meta_btn {
                self.pinned = true;
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        // Optional inline quiet engine switcher strip (only visible when user clicks the meta label)
        if self.engine_menu_open {
            ui.add_space(6.0);
            self.render_engine_switcher_strip(ui, palette, &result.source_text, actions);
        }

        ui.add_space(10.0);

        // 2. Spacious Editorial Translation / Dictionary Body
        self.render_result_body(ui, palette, result, false, actions);

        // 3. Subtle 1px Hairline Divider
        ui.add_space(14.0);
        paint_hairline(ui, palette);
        ui.add_space(8.0);

        // 4. Whisper-Quiet Unboxed Icon Footer
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;

            // Copy translation
            if icon_button(
                ui,
                PiliIcon::Copy,
                28.0,
                15.5,
                false,
                "Sao chép bản dịch",
                palette,
            )
            .clicked()
            {
                self.copied_notice_secs = 1.6;
                actions.push(BubbleAction::CopyText(result.translated_text.clone()));
            }

            // Speak / TTS
            if icon_button(
                ui,
                PiliIcon::Speaker,
                28.0,
                15.5,
                false,
                "Đọc phát âm",
                palette,
            )
            .clicked()
            {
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

            // Pin / Unpin (records pin_button_rect for tests & accessibility)
            let pin_icon = if self.pinned {
                PiliIcon::PinFilled
            } else {
                PiliIcon::Pin
            };
            let pin_tip = if self.pinned {
                "Bỏ ghim thẻ"
            } else {
                "Ghim thẻ kết quả trên màn hình"
            };
            let pin_resp = icon_button(ui, pin_icon, 28.0, 15.5, self.pinned, pin_tip, palette);
            self.last_pin_btn_rect = Some(pin_resp.rect);
            if pin_resp.clicked() {
                self.pinned = !self.pinned;
            }

            // Favorite Star (when backed by history record)
            if let Some(hid) = history_id {
                let star_icon = if *favorite {
                    PiliIcon::StarFilled
                } else {
                    PiliIcon::Star
                };
                let star_tip = if *favorite {
                    "Bỏ khỏi Sổ từ yêu thích"
                } else {
                    "Lưu vào Sổ từ yêu thích"
                };
                if icon_button(ui, star_icon, 28.0, 15.5, *favorite, star_tip, palette).clicked() {
                    *favorite = !*favorite;
                    if let BubbleMode::Result {
                        favorite: fav_ref, ..
                    } = &mut self.mode
                    {
                        *fav_ref = *favorite;
                    }
                    actions.push(BubbleAction::ToggleFavorite(hid));
                }
            }

            // Subtle optional In-Place overlay icon (only when captured from screen region)
            if let Some(rect) = capture_rect {
                if icon_button(
                    ui,
                    PiliIcon::Layers,
                    26.0,
                    14.5,
                    false,
                    "Hiển thị dịch đè lên vùng đã khoanh",
                    palette,
                )
                .clicked()
                {
                    actions.push(BubbleAction::ShowInPlace {
                        result: result.clone(),
                        rect,
                    });
                }
            }

            // Tiny subtle source-preview toggle when user wants to peek original OCR/clipboard text
            if !result.source_text.trim().is_empty() {
                let eye_icon = if self.source_expanded {
                    PiliIcon::EyeOff
                } else {
                    PiliIcon::Eye
                };
                let eye_tip = if self.source_expanded {
                    "Ẩn văn bản gốc"
                } else {
                    "Xem văn bản gốc"
                };
                if icon_button(
                    ui,
                    eye_icon,
                    26.0,
                    14.5,
                    self.source_expanded,
                    eye_tip,
                    palette,
                )
                .clicked()
                {
                    self.source_expanded = !self.source_expanded;
                    self.measured_height = None;
                }
            }

            // Close (`×`) cleanly isolated on the far right (records close_button_rect)
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close_resp = icon_button(
                    ui,
                    PiliIcon::Close,
                    28.0,
                    15.0,
                    false,
                    "Đóng (ESC)",
                    palette,
                );
                self.last_close_btn_rect = Some(close_resp.rect);
                if close_resp.clicked() {
                    self.hide();
                    actions.push(BubbleAction::Close);
                }
            });
        });
    }

    /// **Concept C (Sakura Atelier)** layout:
    /// - Single clean header row: soft blush pill `EN → VI` on left + unboxed cocoa-taupe hairline
    ///   icons (`Copy`, `Speaker`, `Pin`, `Heart`, `Close`) cleanly spaced on right!
    /// - Directly below: warm cocoa-ink `16.5px` crisp multi-line Vietnamese translation!
    #[allow(clippy::too_many_arguments)]
    fn render_sakura_result(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
        result: &TranslationResult,
        history_id: Option<i64>,
        favorite: &mut bool,
        capture_rect: Option<ScreenRect>,
        actions: &mut Vec<BubbleAction>,
    ) {
        let mut left_controls_max_x = ui.min_rect().left();
        let mut right_controls_min_x = f32::INFINITY;
        let mut pointer_on_hdr_btn = false;

        let hdr_resp = ui.horizontal(|ui| {
            // Left: soft blush borderless pill `EN → VI` (clicking peeks source / engine options)
            let lang_pair = format!(
                "{} → {}",
                short_lang_tag(&result.source_lang),
                short_lang_tag(&result.target_lang)
            );
            let eng_short = short_engine_label(&result.engine, result.from_cache);
            let galley = ui
                .painter()
                .layout_no_wrap(lang_pair, font_bold(11.6), palette.tag_fg);
            let pill_size = Vec2::new(galley.size().x + 20.0, 24.0);
            let (rect, pill_resp) = ui.allocate_exact_size(pill_size, Sense::click());
            let pill_resp = pill_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(format!("{eng_short} · Nhấn để xem bản gốc / đổi engine"));
            let bg = if pill_resp.hovered() || self.source_expanded {
                Color32::from_rgb(245, 210, 218)
            } else {
                palette.tag_bg
            };
            ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
            ui.painter().galley(
                Pos2::new(rect.left() + 10.0, rect.center().y - galley.size().y * 0.5),
                galley,
                palette.tag_fg,
            );
            left_controls_max_x = pill_resp.rect.right();
            pointer_on_hdr_btn |= pill_resp.hovered() || pill_resp.is_pointer_button_down_on();
            if pill_resp.clicked() {
                self.source_expanded = !self.source_expanded;
                self.measured_height = None;
            }

            if self.copied_notice_secs > 0.0 {
                ui.add_space(4.0);
                let note = ui.label(
                    RichText::new("Đã chép")
                        .font(font_bold(11.2))
                        .color(palette.accent_mint),
                );
                left_controls_max_x = left_controls_max_x.max(note.rect.right());
            }

            // Right: unboxed hairline icons (visual left-to-right: Copy, Speaker, Pin, Heart, Close)
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 3.0;

                // 5. Close (`×`) on far right
                let close_resp = icon_button(
                    ui,
                    PiliIcon::Close,
                    27.0,
                    14.8,
                    false,
                    "Đóng (ESC)",
                    palette,
                );
                self.last_close_btn_rect = Some(close_resp.rect);
                right_controls_min_x = right_controls_min_x.min(close_resp.rect.left());
                pointer_on_hdr_btn |=
                    close_resp.hovered() || close_resp.is_pointer_button_down_on();
                if close_resp.clicked() {
                    self.hide();
                    actions.push(BubbleAction::Close);
                }

                // 4. Heart favorite icon (Sakura signature!)
                if let Some(hid) = history_id {
                    let heart_icon = if *favorite {
                        PiliIcon::HeartFilled
                    } else {
                        PiliIcon::Heart
                    };
                    let heart_tip = if *favorite {
                        "Bỏ khỏi Sổ từ yêu thích"
                    } else {
                        "Lưu vào Sổ từ yêu thích"
                    };
                    let heart_resp =
                        icon_button(ui, heart_icon, 27.0, 15.0, *favorite, heart_tip, palette);
                    right_controls_min_x = right_controls_min_x.min(heart_resp.rect.left());
                    pointer_on_hdr_btn |=
                        heart_resp.hovered() || heart_resp.is_pointer_button_down_on();
                    if heart_resp.clicked() {
                        *favorite = !*favorite;
                        if let BubbleMode::Result {
                            favorite: fav_ref, ..
                        } = &mut self.mode
                        {
                            *fav_ref = *favorite;
                        }
                        actions.push(BubbleAction::ToggleFavorite(hid));
                    }
                }

                // 3. Pin icon
                let pin_icon = if self.pinned {
                    PiliIcon::PinFilled
                } else {
                    PiliIcon::Pin
                };
                let pin_tip = if self.pinned {
                    "Bỏ ghim thẻ"
                } else {
                    "Ghim thẻ kết quả trên màn hình"
                };
                let pin_resp =
                    icon_button(ui, pin_icon, 27.0, 15.0, self.pinned, pin_tip, palette);
                self.last_pin_btn_rect = Some(pin_resp.rect);
                right_controls_min_x = right_controls_min_x.min(pin_resp.rect.left());
                pointer_on_hdr_btn |= pin_resp.hovered() || pin_resp.is_pointer_button_down_on();
                if pin_resp.clicked() {
                    self.pinned = !self.pinned;
                }

                // 2. Speaker icon
                let speak_resp = icon_button(
                    ui,
                    PiliIcon::Speaker,
                    27.0,
                    15.0,
                    false,
                    "Đọc phát âm",
                    palette,
                );
                right_controls_min_x = right_controls_min_x.min(speak_resp.rect.left());
                pointer_on_hdr_btn |=
                    speak_resp.hovered() || speak_resp.is_pointer_button_down_on();
                if speak_resp.clicked() {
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

                // 1. Copy icon
                let copy_resp = icon_button(
                    ui,
                    PiliIcon::Copy,
                    27.0,
                    15.0,
                    false,
                    "Sao chép bản dịch",
                    palette,
                );
                right_controls_min_x = right_controls_min_x.min(copy_resp.rect.left());
                pointer_on_hdr_btn |=
                    copy_resp.hovered() || copy_resp.is_pointer_button_down_on();
                if copy_resp.clicked() {
                    self.copied_notice_secs = 1.6;
                    actions.push(BubbleAction::CopyText(result.translated_text.clone()));
                }
            });
        });

        // Header drag strip strictly between the left blush pill and the right icon row
        let hdr_rect = hdr_resp.response.rect;
        let drag_left = left_controls_max_x + 8.0;
        let drag_right = (right_controls_min_x - 8.0).min(hdr_rect.right());
        if drag_right - drag_left > 16.0 {
            let drag_rect = Rect::from_min_max(
                Pos2::new(drag_left, hdr_rect.top()),
                Pos2::new(drag_right, hdr_rect.bottom()),
            );
            let drag_hdr = ui.interact(
                drag_rect,
                ui.id().with("pili_bubble_sakura_hdr_drag"),
                Sense::click_and_drag(),
            );
            if drag_hdr.secondary_clicked() {
                self.hide();
                actions.push(BubbleAction::Close);
            } else if drag_hdr.drag_started() && !pointer_on_hdr_btn {
                self.pinned = true;
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }
        }

        ui.add_space(12.0);

        // Warm cocoa-ink multi-line translation body directly below the header
        self.render_result_body(ui, palette, result, true, actions);

        // When user taps the blush pill to inspect source, also offer quiet In-Place & engine options
        if self.source_expanded {
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
                if let Some(rect) = capture_rect {
                    if tonal_pill_button(ui, "Dịch đè", palette.tag_bg, palette.tag_fg) {
                        actions.push(BubbleAction::ShowInPlace {
                            result: result.clone(),
                            rect,
                        });
                    }
                }
                self.render_engine_switcher_strip(ui, palette, &result.source_text, actions);
            });
        }
    }

    /// Renders the scrollable translation text, editorial dictionary layout, borderless
    /// tonal alternative chips, and optional expanded source text.
    fn render_result_body(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        result: &TranslationResult,
        is_sakura: bool,
        actions: &mut Vec<BubbleAction>,
    ) {
        let body_max_h = 330.0_f32;
        ScrollArea::vertical()
            .id_salt("pili_result_bubble_body")
            .max_height(body_max_h)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if let Some(dict) = &result.dictionary {
                    render_editorial_dictionary(ui, palette, result, dict, actions);
                } else {
                    // Clean spacious multi-line translation preserving EVERY `\n` break!
                    let translated = if result.translated_text.trim().is_empty() {
                        "(Không có nội dung dịch)".to_string()
                    } else {
                        result.translated_text.clone()
                    };
                    let font_sz = if is_sakura { 16.5 } else { 17.0 };
                    let line_h = if is_sakura { 24.5 } else { 25.5 };
                    ui.add(
                        Label::new(
                            RichText::new(translated)
                                .font(font_regular(font_sz))
                                .line_height(Some(line_h))
                                .color(palette.text_primary),
                        )
                        .selectable(true)
                        .wrap(),
                    );

                    // Optional transliteration / phonetic line
                    let translit = result.transliteration.trim();
                    if !translit.is_empty() {
                        ui.add_space(4.0);
                        ui.add(
                            Label::new(
                                RichText::new(translit)
                                    .font(font_italic(13.0))
                                    .color(palette.accent_mint),
                            )
                            .selectable(true)
                            .wrap(),
                        );
                    }
                }

                // Borderless tonal alternative synonym tags (deduped against dictionary synonyms)
                let extra_alts: Vec<&String> = result
                    .alternatives
                    .iter()
                    .filter(|alt| {
                        let t = alt.trim();
                        if t.is_empty() {
                            return false;
                        }
                        if let Some(dict) = &result.dictionary {
                            !dict.meanings.iter().any(|m| {
                                m.synonyms.iter().any(|s| s.trim().eq_ignore_ascii_case(t))
                            })
                        } else {
                            true
                        }
                    })
                    .take(5)
                    .collect();
                if !extra_alts.is_empty() {
                    ui.add_space(10.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                        for alt in extra_alts {
                            if tonal_pill_button(ui, alt, palette.tag_bg, palette.tag_fg) {
                                self.copied_notice_secs = 1.6;
                                actions.push(BubbleAction::CopyText(alt.clone()));
                            }
                        }
                    });
                }

                // Optional expanded original / OCR text (clean hairline separation, zero clunky box!)
                if self.source_expanded && !result.source_text.trim().is_empty() {
                    ui.add_space(10.0);
                    paint_hairline(ui, palette);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Văn bản gốc")
                                .font(font_bold(11.0))
                                .color(palette.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Chép gốc")
                                            .font(font_regular(11.0))
                                            .color(palette.text_secondary),
                                    )
                                    .frame(false),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                self.copied_notice_secs = 1.6;
                                actions.push(BubbleAction::CopyText(result.source_text.clone()));
                            }
                        });
                    });
                    ui.add_space(3.0);
                    let src_rt = if result.is_code {
                        RichText::new(&result.source_text)
                            .monospace()
                            .size(12.4)
                            .color(palette.text_secondary)
                    } else {
                        RichText::new(&result.source_text)
                            .font(font_regular(12.8))
                            .line_height(Some(19.0))
                            .color(palette.text_secondary)
                    };
                    ui.add(Label::new(src_rt).selectable(true).wrap());
                }
            });
    }

    /// Quiet inline borderless engine chip row shown only when the user clicks the engine label.
    fn render_engine_switcher_strip(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        source_text: &str,
        actions: &mut Vec<BubbleAction>,
    ) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
            for &(id, label) in RETRANSLATE_ENGINES {
                let active = self.selected_engine == id;
                let (bg, fg) = if active {
                    (palette.segmented_active_bg, palette.segmented_active_fg)
                } else {
                    (palette.tag_bg, palette.text_secondary)
                };
                if tonal_pill_button(ui, label, bg, fg) {
                    self.engine_menu_open = false;
                    self.measured_height = None;
                    if self.selected_engine != id {
                        self.selected_engine = id.to_string();
                        actions.push(BubbleAction::Retranslate {
                            text: source_text.to_string(),
                            engine: id.to_string(),
                        });
                    }
                }
            }
        });
    }

    fn render_header_simple(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
        title: &str,
        actions: &mut Vec<BubbleAction>,
    ) {
        let mut close_left_x = f32::INFINITY;
        let mut close_hovered = false;
        let hdr = ui.horizontal(|ui| {
            ui.label(
                RichText::new(title)
                    .font(font_bold(12.5))
                    .color(palette.text_secondary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close_resp = icon_button(
                    ui,
                    PiliIcon::Close,
                    26.0,
                    14.5,
                    false,
                    "Đóng (ESC)",
                    palette,
                );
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

/// Editorial Dictionary Card rendered directly on the frosted glass surface (zero nested bordered boxes!):
/// bold headword + inline mint/teal/sage IPA + italic part-of-speech + borderless synonym tags +
/// clean numbered definitions and subtle bilingual/italic example quotes.
fn render_editorial_dictionary(
    ui: &mut Ui,
    palette: &ThemePalette,
    result: &TranslationResult,
    dict: &DictionaryEntry,
    actions: &mut Vec<BubbleAction>,
) {
    // 1. Hero headword + inline IPA + italic part-of-speech
    let primary_pos = dict
        .meanings
        .first()
        .map(|m| m.part_of_speech.trim())
        .unwrap_or("");
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let headword = if dict.word.trim().is_empty() {
            result.translated_text.trim()
        } else {
            dict.word.trim()
        };
        ui.label(
            RichText::new(headword)
                .font(font_bold(20.0))
                .color(palette.text_primary),
        );
        if !dict.phonetic.trim().is_empty() {
            ui.label(
                RichText::new(dict.phonetic.trim())
                    .font(font_regular(13.5))
                    .color(palette.accent_mint),
            );
        }
        if !primary_pos.is_empty() {
            ui.label(
                RichText::new(abbreviate_pos(primary_pos))
                    .font(font_italic(12.5))
                    .color(palette.text_muted),
            );
        }
    });

    // 2. Main Vietnamese/English translation line directly underneath when distinct from headword
    let trans_trimmed = result.translated_text.trim();
    if !trans_trimmed.is_empty() && !trans_trimmed.eq_ignore_ascii_case(dict.word.trim()) {
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(trans_trimmed)
                    .font(font_regular(16.0))
                    .line_height(Some(23.5))
                    .color(palette.text_primary),
            )
            .selectable(true)
            .wrap(),
        );
    }

    // 3. Collect unique synonyms into borderless tonal tags
    let mut syns: Vec<&str> = Vec::new();
    for m in &dict.meanings {
        for s in &m.synonyms {
            let st = s.trim();
            if !st.is_empty() && !syns.contains(&st) && syns.len() < 5 {
                syns.push(st);
            }
        }
    }
    if !syns.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
            for syn in syns {
                if tonal_pill_button(ui, syn, palette.tag_bg, palette.tag_fg) {
                    actions.push(BubbleAction::CopyText(syn.to_string()));
                }
            }
        });
    }

    // 4. Clean numbered editorial definitions + subtle italic example quotes
    let mut def_num = 1usize;
    for (m_idx, meaning) in dict.meanings.iter().take(3).enumerate() {
        ui.add_space(if m_idx == 0 { 10.0 } else { 8.0 });
        if m_idx > 0 && !meaning.part_of_speech.trim().is_empty() {
            ui.label(
                RichText::new(abbreviate_pos(meaning.part_of_speech.trim()))
                    .font(font_italic(12.0))
                    .color(palette.text_muted),
            );
            ui.add_space(2.0);
        }

        for def in meaning.definitions.iter().take(2) {
            ui.add(
                Label::new(
                    RichText::new(format!("{def_num}. {def}"))
                        .font(font_regular(13.4))
                        .line_height(Some(19.5))
                        .color(palette.text_primary),
                )
                .selectable(true)
                .wrap(),
            );
            def_num += 1;
            ui.add_space(2.0);
        }

        for ex in meaning.examples.iter().take(1) {
            ui.add_space(3.0);
            if palette.mode == UiThemeMode::Sakura {
                // Signature 2.5px sakura vertical accent bar beside example quote
                let quote_resp = ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.add(
                        Label::new(
                            RichText::new(format!("\"{ex}\""))
                                .font(font_italic(12.2))
                                .line_height(Some(18.0))
                                .color(palette.text_secondary),
                        )
                        .selectable(true)
                        .wrap(),
                    );
                });
                let qr = quote_resp.response.rect;
                let bar = Rect::from_min_max(
                    Pos2::new(qr.left() + 2.0, qr.top() + 2.0),
                    Pos2::new(qr.left() + 4.5, qr.bottom() - 2.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), palette.accent_rose);
            } else {
                ui.add(
                    Label::new(
                        RichText::new(format!("\"{ex}\""))
                            .font(font_italic(12.2))
                            .line_height(Some(18.0))
                            .color(palette.text_muted),
                    )
                    .selectable(true)
                    .wrap(),
                );
            }
        }
    }
}

/// Renders a gentle 3-mode themed animated shimmer bar while OCR/translation runs.
fn render_shimmer_loading(ui: &mut Ui, palette: &ThemePalette, t: f32, source_preview: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.add_space(5.0);
        let subtitle = if source_preview.trim().is_empty() {
            "Đang đọc chữ & dịch ngay bên dưới..."
        } else {
            "Đang dịch mượt với Pili..."
        };
        ui.label(
            RichText::new(subtitle)
                .font(font_regular(13.0))
                .color(palette.text_secondary),
        );
    });
    ui.add_space(9.0);

    let avail_w = ui.available_width().max(200.0);
    let base_col = match palette.mode {
        UiThemeMode::Obsidian => palette.bg_elevated,
        UiThemeMode::Porcelain => Color32::from_rgb(232, 238, 247),
        UiThemeMode::Sakura => Color32::from_rgb(245, 229, 230),
    };
    let [ar, ag, ab, _] = palette.accent.to_srgba_unmultiplied();
    let hi_col = Color32::from_rgba_unmultiplied(ar, ag, ab, if palette.is_dark { 86 } else { 78 });

    for (idx, frac) in [(0, 0.92_f32), (1, 0.64_f32)] {
        let bar_size = Vec2::new(avail_w * frac, 10.0);
        let (rect, _) = ui.allocate_exact_size(bar_size, Sense::hover());
        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(5), base_col);

        let phase = ((t * 1.35 + idx as f32 * 0.22).fract() * 1.4) - 0.2;
        let hi_w = rect.width() * 0.36;
        let hi_x = rect.left() + phase * rect.width();
        let hi_rect =
            Rect::from_min_size(Pos2::new(hi_x, rect.top()), Vec2::new(hi_w, rect.height()))
                .intersect(rect);
        if hi_rect.width() > 1.0 {
            painter.rect_filled(hi_rect, CornerRadius::same(5), hi_col);
        }
        if idx == 0 {
            ui.add_space(6.0);
        }
    }
}

/// Paints a crisp 1px horizontal hairline divider across the available width.
fn paint_hairline(ui: &mut Ui, palette: &ThemePalette) {
    let (div_rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [div_rect.left_center(), div_rect.right_center()],
        Stroke::new(1.0_f32, palette.divider_color()),
    );
}

/// Renders a clean borderless tonal chip button (for synonyms, alternatives, and quiet inline actions).
fn tonal_pill_button(ui: &mut Ui, label: &str, bg: Color32, fg: Color32) -> bool {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_regular(12.0), fg);
    let size = Vec2::new(galley.size().x + 18.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() {
        let [r, g, b, a] = bg.to_srgba_unmultiplied();
        let luma = (r as u16 + g as u16 + b as u16) / 3;
        if luma < 128 {
            Color32::from_rgba_unmultiplied(
                r.saturating_add(14),
                g.saturating_add(16),
                b.saturating_add(20),
                a,
            )
        } else {
            Color32::from_rgba_unmultiplied(
                r.saturating_sub(10),
                g.saturating_sub(10),
                b.saturating_sub(8),
                a,
            )
        }
    } else {
        bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    ui.painter().galley(
        Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp.clicked()
}

fn abbreviate_pos(pos: &str) -> &str {
    match pos.trim().to_ascii_lowercase().as_str() {
        "adjective" => "adj.",
        "noun" => "n.",
        "verb" => "v.",
        "adverb" => "adv.",
        "preposition" => "prep.",
        "conjunction" => "conj.",
        "pronoun" => "pron.",
        "interjection" => "interj.",
        _ => pos.trim(),
    }
}

fn short_engine_label(engine: &str, from_cache: bool) -> String {
    if from_cache {
        return "Cache ⚡".to_string();
    }
    let lower = engine.trim().to_ascii_lowercase();
    if lower.contains("azure") {
        "Azure".to_string()
    } else if lower.contains("google") {
        "Google".to_string()
    } else if lower.contains("lingva") {
        "Lingva".to_string()
    } else if lower.contains("mymemory") {
        "MyMemory".to_string()
    } else if lower.contains("ollama") {
        "Ollama".to_string()
    } else if lower.is_empty() {
        "Pili".to_string()
    } else {
        engine.trim().to_string()
    }
}

/// Clean Frosted Glass overlay positioned directly over `capture_rect` showing auto-fitted translated text.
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

    /// Renders the Frosted Glass in-place overlay. Returns `true` when closed by click or ESC.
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
            .outer_margin(Margin::same(3))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(
                            ui,
                            PiliIcon::Close,
                            22.0,
                            13.0,
                            false,
                            "Đóng lớp phủ (Click / ESC)",
                            palette,
                        )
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
                                    .font(font_regular(font_size))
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
                                .font(font_regular(10.5))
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
