//! Smart floating Result Speech Bubble (with Dictionary IPA card & engine switcher)
//! and In-Place Translation Overlay.

use egui::{
    Align, Color32, ComboBox, Context, CornerRadius, Frame, Key, Label, Layout, Margin, RichText,
    ScrollArea, Sense, Stroke, Ui,
};

use crate::models::{DictionaryEntry, ScreenRect, TranslationResult};
use crate::ui::theme::{card_frame, pill_badge, short_lang_tag, subcard_frame, ThemePalette};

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

/// State & renderer for the sleek floating translation result card.
#[derive(Debug, Clone)]
pub struct ResultBubbleState {
    pub visible: bool,
    pub pinned: bool,
    pub mode: BubbleMode,
    pub source_expanded: bool,
    pub selected_engine: String,
    copied_notice_secs: f32,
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
        }
    }

    /// Shows a smooth loading state while OCR/translation executes asynchronously.
    pub fn show_loading(&mut self, source_preview: impl Into<String>) {
        self.visible = true;
        self.mode = BubbleMode::Loading {
            source_preview: source_preview.into(),
        };
    }

    /// Displays a completed [`TranslationResult`] with optional history ID, favorite flag, and capture rect.
    pub fn show_result(
        &mut self,
        result: TranslationResult,
        history_id: Option<i64>,
        favorite: bool,
        capture_rect: Option<ScreenRect>,
    ) {
        self.visible = true;
        self.source_expanded = result.source_text.chars().count() <= 110;
        self.selected_engine = normalize_engine_id(&result.engine);
        self.copied_notice_secs = 0.0;
        self.mode = BubbleMode::Result {
            result,
            history_id,
            favorite,
            capture_rect,
        };
    }

    /// Displays a friendly error banner inside the bubble.
    pub fn show_error(&mut self, message: impl Into<String>, source_text: impl Into<String>) {
        self.visible = true;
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

    /// Hides the bubble immediately (even if pinned).
    pub fn hide(&mut self) {
        self.visible = false;
        self.mode = BubbleMode::Hidden;
    }

    /// Dismisses the bubble only when it is not pinned.
    pub fn dismiss_if_unpinned(&mut self) -> bool {
        if !self.pinned {
            self.hide();
            true
        } else {
            false
        }
    }

    /// Returns whether the bubble is currently visible.
    pub fn is_visible(&self) -> bool {
        self.visible && !matches!(self.mode, BubbleMode::Hidden)
    }

    /// Renders the floating speech bubble card and returns any user-triggered [`BubbleAction`]s.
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

        if self.copied_notice_secs > 0.0 {
            let dt = ctx.input(|i| i.unstable_dt.clamp(0.0, 0.1));
            self.copied_notice_secs = (self.copied_notice_secs - dt).max(0.0);
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) && !self.pinned {
            self.hide();
            actions.push(BubbleAction::Close);
            return actions;
        }

        card_frame(palette).show(ui, |ui| {
            ui.set_min_width(360.0);
            let mode_snapshot = self.mode.clone();

            match mode_snapshot {
                BubbleMode::Hidden => {}
                BubbleMode::Loading { source_preview } => {
                    self.render_header_simple(ui, palette, "Đang dịch...", &mut actions);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Pili đang nhận dạng & dịch văn bản...")
                                .size(14.5)
                                .color(palette.text_primary),
                        );
                    });
                    if !source_preview.trim().is_empty() {
                        ui.add_space(8.0);
                        subcard_frame(palette).show(ui, |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(truncate_chars(&source_preview, 180))
                                        .size(12.5)
                                        .color(palette.text_muted),
                                )
                                .wrap(),
                            );
                        });
                    }
                }
                BubbleMode::Error {
                    message,
                    source_text,
                } => {
                    self.render_header_simple(ui, palette, "Không thể dịch", &mut actions);
                    ui.add_space(8.0);
                    Frame::NONE
                        .fill(palette.danger_soft)
                        .stroke(Stroke::new(1.0_f32, palette.danger))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.add(
                                Label::new(
                                    RichText::new(message)
                                        .size(13.5)
                                        .color(palette.danger),
                                )
                                .wrap(),
                            );
                        });
                    if !source_text.trim().is_empty() {
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui.button("⟳ Thử lại với Google Free").clicked() {
                                actions.push(BubbleAction::Retranslate {
                                    text: source_text.clone(),
                                    engine: "google_free".to_string(),
                                });
                            }
                            if ui.button("Chép văn bản gốc").clicked() {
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
                    // 1. Header: lang pill + engine pill + code pill | Pin + Close
                    ui.horizontal(|ui| {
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
                            pill_badge(ui, "</> Code", palette.accent_teal_soft, palette.accent_teal);
                        }

                        if result.duration_ms > 0.0 && !result.from_cache {
                            ui.label(
                                RichText::new(format!("{:.0}ms", result.duration_ms))
                                    .size(11.0)
                                    .color(palette.text_muted),
                            );
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(RichText::new("×").size(15.0).strong())
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                )
                                .on_hover_text("Đóng (ESC)")
                                .clicked()
                            {
                                self.hide();
                                actions.push(BubbleAction::Close);
                            }

                            let pin_fill = if self.pinned {
                                palette.accent_violet_soft
                            } else {
                                Color32::TRANSPARENT
                            };
                            let pin_fg = if self.pinned {
                                palette.accent_violet
                            } else {
                                palette.text_muted
                            };
                            let pin_label = if self.pinned { "📌 Đã ghim" } else { "📌 Ghim" };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(pin_label).size(12.0).color(pin_fg),
                                    )
                                    .fill(pin_fill)
                                    .corner_radius(CornerRadius::same(7)),
                                )
                                .on_hover_text("Ghim thẻ kết quả trên màn hình")
                                .clicked()
                            {
                                self.pinned = !self.pinned;
                            }
                        });
                    });

                    ui.add_space(8.0);

                    // 2. Adaptive Scrollable Body with right scrollbar gutter
                    let body_max_h = (ui.available_height() - 64.0).clamp(240.0, 460.0);
                    ScrollArea::vertical()
                        .id_salt("pili_result_bubble_body")
                        .max_height(body_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            Frame::NONE
                                .inner_margin(Margin {
                                    left: 0,
                                    right: 12,
                                    top: 0,
                                    bottom: 2,
                                })
                                .show(ui, |ui| {
                                    // 2a. Compact collapsible source / OCR text
                                    if !result.source_text.trim().is_empty() {
                                        subcard_frame(palette).show(ui, |ui| {
                                            ui.set_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                let toggle_text = if self.source_expanded {
                                                    "Văn bản gốc (thu gọn)"
                                                } else {
                                                    "Văn bản gốc (mở rộng)"
                                                };
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(toggle_text)
                                                                .size(11.5)
                                                                .color(palette.text_muted),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .clicked()
                                                {
                                                    self.source_expanded = !self.source_expanded;
                                                }
                                            });
                                            let display_src = if self.source_expanded {
                                                result.source_text.clone()
                                            } else {
                                                truncate_chars(&result.source_text, 96)
                                            };
                                            let src_rt = if result.is_code {
                                                RichText::new(display_src)
                                                    .monospace()
                                                    .size(12.5)
                                                    .color(palette.text_secondary)
                                            } else {
                                                RichText::new(display_src)
                                                    .size(13.0)
                                                    .color(palette.text_secondary)
                                            };
                                            ui.add(Label::new(src_rt).selectable(true).wrap());
                                        });
                                        ui.add_space(10.0);
                                    }

                                    // 2b. Primary translated text (crisp, selectable, wrapped)
                                    let translated = if result.translated_text.trim().is_empty() {
                                        "(Không có nội dung dịch)".to_string()
                                    } else {
                                        result.translated_text.clone()
                                    };
                                    ui.add(
                                        Label::new(
                                            RichText::new(translated)
                                                .size(16.5)
                                                .color(palette.text_primary)
                                                .strong(),
                                        )
                                        .selectable(true)
                                        .wrap(),
                                    );

                                    // Avoid duplicating IPA phonetic when the Dictionary card already displays it
                                    let translit = result.transliteration.trim();
                                    let duplicates_dict_phonetic = result
                                        .dictionary
                                        .as_ref()
                                        .is_some_and(|d| d.phonetic.trim() == translit);
                                    if !translit.is_empty() && !duplicates_dict_phonetic {
                                        ui.add_space(3.0);
                                        ui.add(
                                            Label::new(
                                                RichText::new(translit)
                                                    .size(12.5)
                                                    .italics()
                                                    .color(palette.accent_teal),
                                            )
                                            .selectable(true)
                                            .wrap(),
                                        );
                                    }

                                    // 2c. Rich Dictionary Card (word + IPA + POS + definitions + examples + synonyms)
                                    if let Some(dict) = &result.dictionary {
                                        ui.add_space(10.0);
                                        render_dictionary_card(
                                            ui,
                                            palette,
                                            dict,
                                            &result.source_lang,
                                            &mut actions,
                                        );
                                    }

                                    // 2d. Alternative translation chips
                                    if !result.alternatives.is_empty() {
                                        ui.add_space(9.0);
                                        ui.label(
                                            RichText::new("Bản dịch khác:")
                                                .size(11.8)
                                                .color(palette.text_muted),
                                        );
                                        ui.add_space(3.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for alt in result.alternatives.iter().take(6) {
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(alt)
                                                                .size(12.0)
                                                                .color(palette.text_secondary),
                                                        )
                                                        .fill(palette.bg_elevated)
                                                        .stroke(Stroke::new(1.0_f32, palette.border))
                                                        .corner_radius(CornerRadius::same(10)),
                                                    )
                                                    .on_hover_text("Nhấn để chép")
                                                    .clicked()
                                                {
                                                    self.copied_notice_secs = 1.6;
                                                    actions.push(BubbleAction::CopyText(alt.clone()));
                                                }
                                            }
                                        });
                                    }
                                });
                        });

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(6.0);

                    // 3. Footer Action Bar (wrapped cleanly so nothing clips!)
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::new(6.0, 6.0);

                        if ui
                            .button("Chép dịch")
                            .on_hover_text("Sao chép bản dịch vào Clipboard")
                            .clicked()
                        {
                            self.copied_notice_secs = 1.6;
                            actions.push(BubbleAction::CopyText(result.translated_text.clone()));
                        }

                        if ui
                            .button("Chép gốc")
                            .on_hover_text("Sao chép văn bản gốc")
                            .clicked()
                        {
                            self.copied_notice_secs = 1.6;
                            actions.push(BubbleAction::CopyText(result.source_text.clone()));
                        }

                        if ui
                            .button("🔊 Nghe")
                            .on_hover_text("Đọc phát âm")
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

                        if let Some(hid) = history_id {
                            let star_label = if favorite { "⭐ Đã lưu" } else { "☆ Lưu" };
                            let star_color = if favorite {
                                palette.gold
                            } else {
                                palette.text_primary
                            };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(star_label).color(star_color),
                                    )
                                    .fill(if favorite {
                                        palette.warning_soft
                                    } else {
                                        palette.bg_elevated
                                    }),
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
                            if ui
                                .button("🖼 Dịch đè")
                                .on_hover_text("Hiển thị bản dịch đè ngay trên vùng đã khoanh")
                                .clicked()
                            {
                                actions.push(BubbleAction::ShowInPlace {
                                    result: result.clone(),
                                    rect,
                                });
                            }
                        }

                        // Engine switcher dropdown to re-translate on the fly
                        let prev_engine = self.selected_engine.clone();
                        ComboBox::from_id_salt("pili_bubble_retranslate_engine")
                            .width(118.0)
                            .selected_text(engine_display_name(&self.selected_engine))
                            .show_ui(ui, |ui| {
                                for &(id, label) in RETRANSLATE_ENGINES {
                                    ui.selectable_value(&mut self.selected_engine, id.to_string(), label);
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
                                RichText::new("✔ Đã chép!")
                                    .size(12.0)
                                    .color(palette.success)
                                    .strong(),
                            );
                        }
                    });
                }
            }
        });

        actions
    }

    fn render_header_simple(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        title: &str,
        actions: &mut Vec<BubbleAction>,
    ) {
        ui.horizontal(|ui| {
            pill_badge(
                ui,
                title,
                palette.accent_violet_soft,
                palette.accent_violet,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("×").size(15.0).strong())
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE),
                    )
                    .clicked()
                {
                    self.hide();
                    actions.push(BubbleAction::Close);
                }
            });
        });
    }
}

fn render_dictionary_card(
    ui: &mut Ui,
    palette: &ThemePalette,
    dict: &DictionaryEntry,
    source_lang: &str,
    actions: &mut Vec<BubbleAction>,
) {
    let dict_bg = if palette.is_dark {
        Color32::from_rgb(35, 36, 54)
    } else {
        Color32::from_rgb(245, 243, 255)
    };
    Frame::NONE
        .fill(dict_bg)
        .stroke(Stroke::new(1.0_f32, palette.accent_violet_soft))
        .corner_radius(CornerRadius::same(11))
        .inner_margin(Margin::same(11))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());

            // Dictionary word + IPA phonetic + inline pronounce button
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(&dict.word)
                        .size(16.0)
                        .strong()
                        .color(palette.text_primary),
                );
                if !dict.phonetic.trim().is_empty() {
                    ui.label(
                        RichText::new(&dict.phonetic)
                            .size(13.5)
                            .color(palette.accent_teal),
                    );
                }
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("🔊").size(13.0).color(palette.accent_violet),
                        )
                        .fill(palette.accent_violet_soft)
                        .corner_radius(CornerRadius::same(7)),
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
                ui.add_space(6.0);
                if !meaning.part_of_speech.trim().is_empty() {
                    pill_badge(
                        ui,
                        meaning.part_of_speech.trim(),
                        palette.accent_teal_soft,
                        palette.accent_teal,
                    );
                    ui.add_space(3.0);
                }

                for (idx, def) in meaning.definitions.iter().take(3).enumerate() {
                    ui.add(
                        Label::new(
                            RichText::new(format!("{}. {}", idx + 1, def))
                                .size(13.0)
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
                                .size(12.2)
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
                                .size(11.5)
                                .color(palette.text_muted),
                        );
                        for syn in meaning.synonyms.iter().take(5) {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(syn)
                                            .size(11.5)
                                            .color(palette.accent_violet),
                                    )
                                    .fill(palette.bg_surface)
                                    .stroke(Stroke::new(1.0_f32, palette.border))
                                    .corner_radius(CornerRadius::same(8)),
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
}

/// Clean semi-opaque overlay positioned directly over `capture_rect` showing auto-fitted translated text.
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

    /// Computes a clean auto-fitted font size (`11.0..=22.0`) based on box area and text length.
    pub fn fitted_font_size(&self, avail_w: f32, avail_h: f32) -> f32 {
        let chars = self.text.chars().count().max(1) as f32;
        let area = (avail_w.max(60.0) * avail_h.max(28.0)) * 0.62;
        let approx = (area / (chars * 0.62)).sqrt();
        approx.clamp(11.5, 22.0)
    }

    /// Renders the in-place overlay. Returns `true` when closed by click or ESC.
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
        let bg = Color32::from_rgba_unmultiplied(18, 20, 32, 236);

        let mut closed = false;
        Frame::NONE
            .fill(bg)
            .stroke(Stroke::new(1.4_f32, palette.accent_violet))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                let resp = ui.interact(full_rect, ui.id().with("inplace_bg"), Sense::click());
                if resp.clicked() {
                    closed = true;
                }
                ScrollArea::vertical()
                    .id_salt("pili_inplace_scroll")
                    .show(ui, |ui| {
                        ui.add(
                            Label::new(
                                RichText::new(&self.text)
                                    .size(font_size)
                                    .color(Color32::from_rgb(242, 245, 255)),
                            )
                            .wrap(),
                        );
                    });
                if full_rect.height() >= 48.0 {
                    ui.with_layout(Layout::right_to_left(Align::BOTTOM), |ui| {
                        ui.label(
                            RichText::new("Click / ESC để đóng")
                                .size(10.5)
                                .color(Color32::from_rgb(168, 174, 204)),
                        );
                    });
                }
            });

        if closed {
            self.hide();
        }
        closed
    }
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
