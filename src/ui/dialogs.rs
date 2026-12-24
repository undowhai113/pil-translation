//! Settings Dialog (3 tabs including highlighted Azure Free F0 card & live pet preview),
//! History & Vocabulary Dialog, and Quick-Input Translation Dialog.

use std::path::PathBuf;
use std::time::Duration;

use egui::{
    Align, Color32, ComboBox, Context, CornerRadius, Frame, Grid, Image, Key, Label, Layout,
    Margin, Modifiers, Pos2, Rect, RichText, ScrollArea, Slider, Stroke, TextEdit, TextureHandle,
    TextureOptions, Ui, Vec2,
};

use crate::assets::{SpriteManager, WLOP_AVATARS};
use crate::models::{
    AppConfig, HistoryItem, PetState, TranslationResult, DEFAULT_AZURE_ENDPOINT,
    DEFAULT_AZURE_REGION,
};
use crate::ui::theme::{
    azure_button, decorate_liquid_glass_rect, language_label, liquid_glass_surface_shape,
    pill_badge, primary_button, short_lang_tag, subcard_frame, ThemePalette,
};

const LANG_OPTIONS: &[&str] = &["vi", "en", "ja", "ko", "zh-Hans", "fr", "de", "es"];
const QUICK_SOURCE_OPTIONS: &[&str] = &["auto", "en", "vi", "ja", "ko", "zh-Hans", "fr", "de", "es"];
const AZURE_REGIONS: &[&str] = &[
    "southeastasia",
    "eastasia",
    "eastus",
    "eastus2",
    "westus2",
    "westeurope",
    "northeurope",
    "japaneast",
    "koreacentral",
    "global",
];
const OCR_ENGINES: &[(&str, &str)] = &[
    ("auto", "Tự động (Ưu tiên Native Windows / Tesseract)"),
    ("windows_ocr", "Windows Native OCR (WinRT)"),
    ("tesseract", "Tesseract OCR (Đa nền tảng)"),
];
const OCR_LANG_CHOICES: &[(&str, &str)] = &[
    ("en", "Tiếng Anh (en)"),
    ("vi", "Tiếng Việt (vi)"),
    ("ja", "Tiếng Nhật (ja)"),
    ("ko", "Tiếng Hàn (ko)"),
    ("zh", "Tiếng Trung (zh)"),
];

// ============================================================================
// 1. Settings Dialog
// ============================================================================

/// Tab selection inside [`SettingsDialogState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    EnginesAndOcr,
    Pet,
}

/// Live connection test state for Microsoft Azure Translator Free F0.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AzureTestStatus {
    #[default]
    Idle,
    Testing,
    Success(String),
    Error(String),
}

/// Actions emitted by [`SettingsDialogState::render`].
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    Save(AppConfig),
    TestAzure {
        key: String,
        region: String,
        endpoint: String,
    },
    Close,
}

/// 3-tab Settings dialog state with Azure Free F0 configuration card and live animated pet preview.
pub struct SettingsDialogState {
    pub open: bool,
    pub active_tab: SettingsTab,
    pub draft: AppConfig,
    pub show_azure_key: bool,
    pub azure_test_status: AzureTestStatus,

    // Live animated pet preview state (Tab 3)
    preview_sprites: SpriteManager,
    preview_key: (String, String),
    pub preview_state: PetState,
    preview_elapsed: f32,
    preview_frame_idx: usize,
    preview_textures: Vec<Option<TextureHandle>>,
    preview_texture_state: PetState,
    wlop_gallery_textures: Vec<(String, String, TextureHandle)>,
}

impl SettingsDialogState {
    /// Creates a new [`SettingsDialogState`] seeded from `config`.
    pub fn new(config: &AppConfig) -> Self {
        let preview_sprites = SpriteManager::new(&config.pet_skin, &config.custom_skin_dir, 124);
        let key = (config.pet_skin.clone(), config.custom_skin_dir.clone());
        Self {
            open: false,
            active_tab: SettingsTab::General,
            draft: config.clone(),
            show_azure_key: false,
            azure_test_status: AzureTestStatus::Idle,
            preview_sprites,
            preview_key: key,
            preview_state: PetState::Idle,
            preview_elapsed: 0.0,
            preview_frame_idx: 0,
            preview_textures: Vec::new(),
            preview_texture_state: PetState::Idle,
            wlop_gallery_textures: Vec::new(),
        }
    }

    /// Opens the dialog with a fresh copy of `config`.
    pub fn open_with(&mut self, config: &AppConfig) {
        self.draft = config.clone();
        self.open = true;
        self.azure_test_status = AzureTestStatus::Idle;
        self.sync_preview_sprites();
    }

    /// Marks the Azure F0 test badge as actively running.
    pub fn set_azure_testing(&mut self) {
        self.azure_test_status = AzureTestStatus::Testing;
    }

    /// Updates the live Azure F0 connection test badge with a success or error result.
    pub fn set_azure_test_result(&mut self, ok: bool, message: impl Into<String>) {
        self.azure_test_status = if ok {
            AzureTestStatus::Success(message.into())
        } else {
            AzureTestStatus::Error(message.into())
        };
    }

    /// Renders the 3-tab Settings dialog and emits [`SettingsAction`]s.
    pub fn render(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
    ) -> Vec<SettingsAction> {
        let mut actions = Vec::new();
        if !self.open {
            return actions;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            actions.push(SettingsAction::Close);
            return actions;
        }

        let bg_slot = ui.painter().add(egui::Shape::Noop);
        let card_resp = Frame::NONE
            .outer_margin(Margin::same(3))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(580.0);

                // Header + Close
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("⚙ Cài đặt Pili Translator")
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(RichText::new("×").size(15.0).strong())
                                    .fill(palette.btn_fill())
                                    .stroke(Stroke::new(0.9_f32, palette.btn_rim()))
                                    .corner_radius(CornerRadius::same(11)),
                            )
                            .clicked()
                        {
                            self.open = false;
                            actions.push(SettingsAction::Close);
                        }
                    });
                });

                ui.add_space(8.0);

                // 3 Clean Soft Glass Segmented Tabs
                ui.horizontal_wrapped(|ui| {
                    tab_button(
                        ui,
                        palette,
                        &mut self.active_tab,
                        SettingsTab::General,
                        "🌐 Chung & Ngôn ngữ",
                    );
                    tab_button(
                        ui,
                        palette,
                        &mut self.active_tab,
                        SettingsTab::EnginesAndOcr,
                        "⚡ Engine, Azure F0 & OCR",
                    );
                    tab_button(
                        ui,
                        palette,
                        &mut self.active_tab,
                        SettingsTab::Pet,
                        "🐱 Con Pet",
                    );
                });

                ui.add_space(6.0);
                ui.separator();
                ui.add_space(8.0);

                let scroll_max_h = (ui.available_height() - 56.0).max(260.0);
                ScrollArea::vertical()
                    .id_salt("pili_settings_scroll")
                    .max_height(scroll_max_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 0,
                                right: 12,
                                top: 0,
                                bottom: 2,
                            })
                            .show(ui, |ui| match self.active_tab {
                                SettingsTab::General => self.render_general_tab(ui, palette),
                                SettingsTab::EnginesAndOcr => {
                                    self.render_engines_tab(ui, palette, &mut actions);
                                }
                                SettingsTab::Pet => self.render_pet_tab(ctx, ui, palette),
                            });
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                // Footer buttons
                ui.horizontal(|ui| {
                    if ui.button("Khôi phục mặc định").clicked() {
                        let preserved_key = self.draft.azure_translator_key.clone();
                        self.draft = AppConfig::default();
                        self.draft.azure_translator_key = preserved_key;
                        self.sync_preview_sprites();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(primary_button(palette, "✔ Lưu cài đặt")).clicked() {
                            actions.push(SettingsAction::Save(self.draft.clone()));
                            self.open = false;
                        }
                        if ui.button("Hủy").clicked() {
                            self.open = false;
                            actions.push(SettingsAction::Close);
                        }
                    });
                });
            });

        ui.painter().set(
            bg_slot,
            liquid_glass_surface_shape(card_resp.response.rect, 18.0, palette, 1.0, false),
        );

        actions
    }

    fn render_general_tab(&mut self, ui: &mut Ui, palette: &ThemePalette) {
        subcard_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Ngôn ngữ & Dịch thông minh")
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(6.0);

            Grid::new("pili_settings_lang_grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    ui.label("Ngôn ngữ chính (đích mặc định):");
                    ComboBox::from_id_salt("pili_cfg_primary_lang")
                        .width(210.0)
                        .selected_text(language_label(&self.draft.primary_lang))
                        .show_ui(ui, |ui| {
                            for &code in LANG_OPTIONS {
                                ui.selectable_value(
                                    &mut self.draft.primary_lang,
                                    code.to_string(),
                                    language_label(code),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Ngôn ngữ phụ (dịch ngược):");
                    ComboBox::from_id_salt("pili_cfg_secondary_lang")
                        .width(210.0)
                        .selected_text(language_label(&self.draft.secondary_lang))
                        .show_ui(ui, |ui| {
                            for &code in LANG_OPTIONS {
                                ui.selectable_value(
                                    &mut self.draft.secondary_lang,
                                    code.to_string(),
                                    language_label(code),
                                );
                            }
                        });
                    ui.end_row();

                    ui.label("Giao diện (Theme):");
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            &mut self.draft.theme,
                            "dark".to_string(),
                            "Tối (Mây Đêm • Soft Glass)",
                        );
                        ui.selectable_value(
                            &mut self.draft.theme,
                            "light".to_string(),
                            "Sáng (Sữa Dâu • Pearl Glass)",
                        );
                    });
                    ui.end_row();
                });

            ui.add_space(6.0);
            ui.checkbox(
                &mut self.draft.auto_bidirectional,
                "Tự động dịch hai chiều (Anh ↔ Việt khi phát hiện tiếng Việt)",
            );
            ui.checkbox(
                &mut self.draft.enable_double_copy_translate,
                "Dịch nhanh khi nhấn Ctrl+C hai lần liên tiếp (chỉ chữ, bỏ qua Win+Shift+S)",
            );
            ui.checkbox(
                &mut self.draft.show_inplace_overlay,
                "Tự động hiển thị lớp phủ dịch đè (In-place) sau khi khoanh vùng",
            );
            ui.checkbox(&mut self.draft.tts_enabled, "Bật đọc phát âm (TTS)");
        });

        ui.add_space(10.0);

        subcard_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Phím tắt toàn cục & Khung phụ đề Live")
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(6.0);

            Grid::new("pili_settings_hotkeys_grid")
                .num_columns(2)
                .spacing([14.0, 7.0])
                .show(ui, |ui| {
                    ui.label("Khoanh vùng dịch (Snip):");
                    ui.add(TextEdit::singleline(&mut self.draft.hotkey_snip).desired_width(140.0));
                    ui.end_row();

                    ui.label("Dịch Clipboard:");
                    ui.add(
                        TextEdit::singleline(&mut self.draft.hotkey_clipboard).desired_width(140.0),
                    );
                    ui.end_row();

                    ui.label("Bật/tắt khung phụ đề Live:");
                    ui.add(
                        TextEdit::singleline(&mut self.draft.hotkey_live_box).desired_width(140.0),
                    );
                    ui.end_row();

                    ui.label("Chế độ Ghost / Tập trung:");
                    ui.add(TextEdit::singleline(&mut self.draft.hotkey_ghost).desired_width(140.0));
                    ui.end_row();

                    ui.label("Hộp Tra từ & Dịch nhanh (Việt ↔ Anh):");
                    ui.add(
                        TextEdit::singleline(&mut self.draft.hotkey_quick_input)
                            .desired_width(140.0),
                    );
                    ui.end_row();

                    ui.label("Chu kỳ quét Live Box (ms):");
                    ui.add(
                        Slider::new(&mut self.draft.live_box_interval_ms, 300..=3000)
                            .suffix(" ms"),
                    );
                    ui.end_row();
                });
        });
    }

    fn render_engines_tab(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        // 1. Highlighted Microsoft Azure Translator Free F0 Soft Glass card!
        let azure_fill = if palette.is_dark {
            Color32::from_rgba_unmultiplied(36, 54, 84, 168)
        } else {
            Color32::from_rgba_unmultiplied(232, 245, 255, 232)
        };
        let azure_rim = if palette.is_dark {
            Color32::from_rgba_unmultiplied(112, 198, 252, 112)
        } else {
            palette.azure_blue
        };
        let azure_resp = Frame::NONE
            .fill(azure_fill)
            .stroke(Stroke::new(1.3_f32, azure_rim))
            .corner_radius(CornerRadius::same(15))
            .inner_margin(Margin::same(13))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new("Microsoft Azure Translator Free F0")
                            .size(15.0)
                            .strong()
                            .color(palette.azure_fg),
                    );
                    pill_badge(
                        ui,
                        "MIỄN PHÍ • 2M ký tự/tháng",
                        palette.azure_blue,
                        if palette.is_dark {
                            Color32::from_rgb(10, 22, 36)
                        } else {
                            Color32::WHITE
                        },
                    );
                });

                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Gói Free F0 trên Azure Portal tặng 2.000.000 ký tự/tháng miễn phí mãi mãi. Dán Key bên dưới (hoặc đặt AZURE_TRANSLATOR_KEY) để ưu tiên chất lượng dịch cao nhất.",
                        )
                        .size(12.2)
                        .color(palette.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);

                Grid::new("pili_azure_f0_grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Azure API Key:").strong());
                        ui.horizontal(|ui| {
                            ui.add(
                                TextEdit::singleline(&mut self.draft.azure_translator_key)
                                    .password(!self.show_azure_key)
                                    .hint_text("Dán Key 1 / Key 2 từ Azure Portal...")
                                    .desired_width(275.0),
                            );
                            let toggle_lbl = if self.show_azure_key {
                                "🔒 Ẩn"
                            } else {
                                "👁 Hiện"
                            };
                            if ui.button(toggle_lbl).clicked() {
                                self.show_azure_key = !self.show_azure_key;
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new("Region (Khu vực):").strong());
                        ui.horizontal(|ui| {
                            if self.draft.azure_translator_region.trim().is_empty() {
                                self.draft.azure_translator_region =
                                    DEFAULT_AZURE_REGION.to_string();
                            }
                            ComboBox::from_id_salt("pili_azure_region_combo")
                                .width(180.0)
                                .selected_text(&self.draft.azure_translator_region)
                                .show_ui(ui, |ui| {
                                    for &region in AZURE_REGIONS {
                                        let label = if region == DEFAULT_AZURE_REGION {
                                            format!("{region} (Mặc định VN)")
                                        } else {
                                            region.to_string()
                                        };
                                        ui.selectable_value(
                                            &mut self.draft.azure_translator_region,
                                            region.to_string(),
                                            label,
                                        );
                                    }
                                });
                            ui.label(
                                RichText::new("Khuyên dùng southeastasia")
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );
                        });
                        ui.end_row();

                        ui.label(RichText::new("Endpoint:").strong());
                        ui.add(
                            TextEdit::singleline(&mut self.draft.azure_translator_endpoint)
                                .hint_text(DEFAULT_AZURE_ENDPOINT)
                                .desired_width(345.0),
                        );
                        ui.end_row();
                    });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let is_testing = matches!(self.azure_test_status, AzureTestStatus::Testing);
                    if ui
                        .add_enabled(!is_testing, azure_button(palette, "⚡ Test kết nối Azure"))
                        .clicked()
                    {
                        self.azure_test_status = AzureTestStatus::Testing;
                        let endpoint = if self.draft.azure_translator_endpoint.trim().is_empty() {
                            DEFAULT_AZURE_ENDPOINT.to_string()
                        } else {
                            self.draft.azure_translator_endpoint.trim().to_string()
                        };
                        let region = if self.draft.azure_translator_region.trim().is_empty() {
                            DEFAULT_AZURE_REGION.to_string()
                        } else {
                            self.draft.azure_translator_region.trim().to_string()
                        };
                        actions.push(SettingsAction::TestAzure {
                            key: self.draft.azure_translator_key.trim().to_string(),
                            region,
                            endpoint,
                        });
                    }

                    match &self.azure_test_status {
                        AzureTestStatus::Idle => {
                            let env_present = std::env::var("AZURE_TRANSLATOR_KEY")
                                .map(|v| !v.trim().is_empty())
                                .unwrap_or(false);
                            if !self.draft.azure_translator_key.trim().is_empty() || env_present {
                                pill_badge(
                                    ui,
                                    "Sẵn sàng ưu tiên Azure F0",
                                    palette.success_soft,
                                    palette.success,
                                );
                            } else {
                                ui.label(
                                    RichText::new("Chưa nhập Key • Pili tự dùng các engine miễn phí")
                                        .size(11.8)
                                        .color(palette.text_muted),
                                );
                            }
                        }
                        AzureTestStatus::Testing => {
                            ui.spinner();
                            pill_badge(
                                ui,
                                "Đang kiểm tra kết nối Azure...",
                                palette.warning_soft,
                                palette.warning,
                            );
                        }
                        AzureTestStatus::Success(msg) => {
                            pill_badge(
                                ui,
                                &format!("✔ {msg}"),
                                palette.success_soft,
                                palette.success,
                            );
                        }
                        AzureTestStatus::Error(err) => {
                            pill_badge(
                                ui,
                                &format!("✖ {err}"),
                                palette.danger_soft,
                                palette.danger,
                            );
                        }
                    }
                });
            });
        decorate_liquid_glass_rect(ui.painter(), azure_resp.response.rect, 15.0, palette, 0.95);

        ui.add_space(10.0);

        // 2. Free Fallback Engines + Optional Local Ollama AI
        subcard_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Chuỗi dự phòng miễn phí & Ollama AI cục bộ")
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Thứ tự tự động:")
                        .size(12.2)
                        .color(palette.text_muted),
                );
                for eng in &self.draft.translation_engines {
                    let (bg, fg, lbl) = palette.engine_badge(eng, false);
                    pill_badge(ui, &lbl, bg, fg);
                }
            });

            ui.add_space(8.0);
            ui.checkbox(
                &mut self.draft.ollama_enabled,
                "Bật dịch bằng Ollama AI cục bộ (chạy offline trên máy)",
            );
            if self.draft.ollama_enabled {
                Grid::new("pili_ollama_grid")
                    .num_columns(2)
                    .spacing([12.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("Ollama URL:");
                        ui.add(
                            TextEdit::singleline(&mut self.draft.ollama_url).desired_width(240.0),
                        );
                        ui.end_row();
                        ui.label("Model:");
                        ui.add(
                            TextEdit::singleline(&mut self.draft.ollama_model).desired_width(240.0),
                        );
                        ui.end_row();
                    });
            }
        });

        ui.add_space(10.0);

        // 3. OCR Settings
        subcard_frame(palette).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new("Nhận dạng chữ trên ảnh (OCR)")
                    .size(14.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.label("Engine OCR:");
                let current_ocr_label = OCR_ENGINES
                    .iter()
                    .find(|(id, _)| *id == self.draft.ocr_engine)
                    .map(|(_, l)| *l)
                    .unwrap_or("Tự động");
                ComboBox::from_id_salt("pili_ocr_engine_combo")
                    .width(295.0)
                    .selected_text(current_ocr_label)
                    .show_ui(ui, |ui| {
                        for &(id, label) in OCR_ENGINES {
                            ui.selectable_value(&mut self.draft.ocr_engine, id.to_string(), label);
                        }
                    });
            });

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Ngôn ngữ OCR:")
                        .size(12.5)
                        .color(palette.text_secondary),
                );
                for &(code, label) in OCR_LANG_CHOICES {
                    let mut active = self.draft.ocr_langs.iter().any(|l| l == code);
                    if ui.checkbox(&mut active, label).changed() {
                        if active {
                            if !self.draft.ocr_langs.iter().any(|l| l == code) {
                                self.draft.ocr_langs.push(code.to_string());
                            }
                        } else if self.draft.ocr_langs.len() > 1 {
                            self.draft.ocr_langs.retain(|l| l != code);
                        }
                    }
                }
            });
        });
    }

    fn render_pet_tab(&mut self, ctx: &Context, ui: &mut Ui, palette: &ThemePalette) {
        self.sync_preview_sprites();
        self.ensure_wlop_gallery_textures(ctx);

        // Advance live sprite animation cleanly at ~4.5 fps
        let dt = ctx.input(|i| {
            if i.unstable_dt > 0.0 && i.unstable_dt < 1.0 {
                i.unstable_dt
            } else {
                1.0 / 60.0
            }
        });
        self.preview_elapsed += dt;
        let frame_step = 0.24;
        if self.preview_elapsed >= frame_step {
            let count = self.preview_sprites.frame_count(self.preview_state);
            self.preview_elapsed -= frame_step;
            self.preview_frame_idx = (self.preview_frame_idx + 1) % count;
        }
        ctx.request_repaint_after(Duration::from_millis(80));

        ui.columns(2, |cols| {
            // Left column: WLOP Avatar Gallery + Chibi Skins + Behavior controls
            cols[0].vertical(|ui| {
                // 1. Gorgeous 4x2 WLOP Starry Avatar Gallery
                subcard_frame(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("✨ Bộ sưu tập Avatar WLOP")
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                        );
                        pill_badge(
                            ui,
                            "8 mẫu",
                            palette.accent_violet_soft,
                            palette.accent_violet,
                        );
                    });
                    ui.add_space(6.0);

                    let gallery = self.wlop_gallery_textures.clone();
                    let mut chosen_skin: Option<String> = None;

                    for row in gallery.chunks(4) {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for (id, label, tex) in row {
                                let selected = self.draft.pet_skin == *id;
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::splat(58.0), egui::Sense::click());
                                let center = rect.center();
                                let img_rect = Rect::from_center_size(center, Vec2::splat(50.0));

                                if selected {
                                    ui.painter().circle_filled(
                                        center,
                                        27.5,
                                        Color32::from_rgba_unmultiplied(244, 152, 190, 44),
                                    );
                                    ui.painter().circle_stroke(
                                        center,
                                        26.0,
                                        Stroke::new(2.0_f32, palette.border_accent),
                                    );
                                } else if resp.hovered() {
                                    ui.painter().circle_stroke(
                                        center,
                                        26.0,
                                        Stroke::new(1.4_f32, palette.accent_violet),
                                    );
                                }

                                Image::new(tex).paint_at(ui, img_rect);
                                if resp
                                    .on_hover_text(format!("{label} (Nhấn để chọn)"))
                                    .clicked()
                                {
                                    chosen_skin = Some(id.clone());
                                }
                            }
                        });
                        ui.add_space(6.0);
                    }

                    if let Some(new_id) = chosen_skin {
                        self.draft.pet_skin = new_id;
                        self.sync_preview_sprites();
                    }
                });

                ui.add_space(8.0);

                // 2. Classic Chibi skins & custom Shimeji + size
                subcard_frame(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Nhân vật Chibi & Tùy chỉnh")
                            .size(13.8)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(5.0);

                    let skins = [
                        ("mochi_cat", "🐱 Mochi Cat"),
                        ("shiba_pup", "🐶 Shiba Pup"),
                        ("pixel_slime", "✨ Pixel Slime"),
                        ("custom", "🖼 Shimeji PNG/GIF"),
                    ];
                    ui.horizontal_wrapped(|ui| {
                        for (id, label) in skins {
                            let selected = self.draft.pet_skin == id;
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(label)
                                            .size(12.2)
                                            .color(if selected {
                                                palette.accent_violet
                                            } else {
                                                palette.text_primary
                                            })
                                            .strong(),
                                    )
                                    .fill(if selected {
                                        palette.accent_violet_soft
                                    } else {
                                        palette.bg_surface
                                    })
                                    .stroke(Stroke::new(
                                        if selected { 1.4_f32 } else { 1.0_f32 },
                                        if selected {
                                            palette.accent_violet
                                        } else {
                                            palette.border
                                        },
                                    )),
                                )
                                .clicked()
                            {
                                self.draft.pet_skin = id.to_string();
                                self.sync_preview_sprites();
                            }
                        }
                    });

                    ui.add_space(7.0);
                    ui.label(
                        RichText::new("Thư mục Shimeji tùy chỉnh (idle.gif / walk.png...):")
                            .size(11.8)
                            .color(palette.text_secondary),
                    );
                    if ui
                        .add(
                            TextEdit::singleline(&mut self.draft.custom_skin_dir)
                                .hint_text("VD: C:\\Skins\\MyShimeji hoặc ~/skins/cat")
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                    {
                        self.sync_preview_sprites();
                    }

                    ui.add_space(7.0);
                    ui.horizontal(|ui| {
                        ui.label("Kích thước Avatar:");
                        ui.add(Slider::new(&mut self.draft.pet_size, 56..=140).suffix(" px"));
                    });
                });

                ui.add_space(8.0);

                // 3. Free-floating / behavior toggles
                subcard_frame(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new("Di chuyển & Hành vi")
                            .size(13.8)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Mẹo: Tắt Trọng lực để kéo thả Avatar tự do ở mọi góc màn hình.")
                            .size(11.5)
                            .color(palette.text_muted),
                    );
                    ui.add_space(3.0);
                    ui.checkbox(&mut self.draft.pet_gravity, "Trọng lực & rơi về thanh taskbar");
                    ui.checkbox(&mut self.draft.pet_wander, "Tự đi dạo dọc thanh taskbar");
                    ui.checkbox(&mut self.draft.ghost_mode, "Bật chế độ Ghost / Tập trung");
                    ui.horizontal(|ui| {
                        ui.label("Độ mờ Ghost:");
                        ui.add(
                            Slider::new(&mut self.draft.ghost_opacity, 0.15..=0.85)
                                .custom_formatter(|v, _| format!("{:.0}%", v * 100.0)),
                        );
                    });
                    ui.checkbox(
                        &mut self.draft.enable_break_reminder,
                        "Nhắc uống nước & nghỉ mắt định kỳ",
                    );
                    if self.draft.enable_break_reminder {
                        ui.horizontal(|ui| {
                            ui.label("Mỗi:");
                            ui.add(
                                Slider::new(&mut self.draft.break_reminder_minutes, 15..=120)
                                    .suffix(" phút"),
                            );
                        });
                    }
                });
            });

            // Right column: Live Animated Companion Preview Card!
            cols[1].vertical(|ui| {
                subcard_frame(palette).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.with_layout(Layout::top_down(Align::Center), |ui| {
                        ui.label(
                            RichText::new("✨ Xem trước nhân vật trực tiếp")
                                .size(14.0)
                                .strong()
                                .color(palette.accent_violet),
                        );
                        if let Some(title) = SpriteManager::wlop_skin_label(&self.draft.pet_skin) {
                            ui.label(
                                RichText::new(format!("WLOP • {title}"))
                                    .size(12.2)
                                    .color(palette.gold),
                            );
                        }
                        ui.add_space(8.0);

                        let pedestal_slot = ui.painter().add(egui::Shape::Noop);
                        let pedestal_resp = Frame::NONE
                            .inner_margin(Margin::same(18))
                            .show(ui, |ui| {
                                let tex = self.preview_texture_handle(ctx);
                                let (rect, _) = ui.allocate_exact_size(
                                    Vec2::splat(134.0),
                                    egui::Sense::hover(),
                                );
                                if SpriteManager::is_wlop_skin(&self.draft.pet_skin) {
                                    ui.painter().circle_filled(
                                        Pos2::new(rect.center().x, rect.center().y + 2.5),
                                        60.0,
                                        Color32::from_rgba_unmultiplied(12, 10, 20, 62),
                                    );
                                    ui.painter().circle_stroke(
                                        rect.center(),
                                        59.5,
                                        Stroke::new(
                                            1.6_f32,
                                            Color32::from_rgba_unmultiplied(255, 246, 252, 205),
                                        ),
                                    );
                                }
                                let tint = if self.preview_state == PetState::Ghost {
                                    Color32::from_rgba_unmultiplied(
                                        255,
                                        255,
                                        255,
                                        (self.draft.ghost_opacity * 255.0).round() as u8,
                                    )
                                } else {
                                    Color32::WHITE
                                };
                                let img_rect =
                                    Rect::from_center_size(rect.center(), Vec2::splat(124.0));
                                Image::new(&tex).tint(tint).paint_at(ui, img_rect);
                            });
                        ui.painter().set(
                            pedestal_slot,
                            liquid_glass_surface_shape(
                                pedestal_resp.response.rect,
                                18.0,
                                palette,
                                0.92,
                                true,
                            ),
                        );

                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(format!(
                                "Trạng thái: {}",
                                pet_state_label_vi(self.preview_state)
                            ))
                            .size(12.2)
                            .color(palette.text_secondary),
                        );
                        ui.add_space(6.0);

                        // Interactive state switcher buttons
                        ui.horizontal_wrapped(|ui| {
                            for &st in PetState::all() {
                                let selected = self.preview_state == st;
                                if ui
                                    .selectable_label(selected, pet_state_short_vi(st))
                                    .clicked()
                                {
                                    self.preview_state = st;
                                    self.preview_frame_idx = 0;
                                    self.preview_textures.clear();
                                    self.preview_texture_state = st;
                                }
                            }
                        });
                    });
                });
            });
        });
    }

    fn ensure_wlop_gallery_textures(&mut self, ctx: &Context) {
        if self.wlop_gallery_textures.len() == WLOP_AVATARS.len() {
            return;
        }
        self.wlop_gallery_textures.clear();
        for &(id, label, _) in WLOP_AVATARS {
            if let Some(img) = SpriteManager::render_wlop_thumbnail(id, 96) {
                let tex = ctx.load_texture(
                    format!("pili_wlop_gallery_{id}"),
                    img,
                    TextureOptions::LINEAR,
                );
                self.wlop_gallery_textures
                    .push((id.to_string(), label.to_string(), tex));
            }
        }
    }

    fn sync_preview_sprites(&mut self) {
        let key = (
            self.draft.pet_skin.clone(),
            self.draft.custom_skin_dir.clone(),
        );
        if self.preview_key != key {
            self.preview_sprites =
                SpriteManager::new(&self.draft.pet_skin, &self.draft.custom_skin_dir, 124);
            self.preview_key = key;
            self.preview_frame_idx = 0;
            self.preview_textures.clear();
        }
    }

    fn preview_texture_handle(&mut self, ctx: &Context) -> TextureHandle {
        let count = self.preview_sprites.frame_count(self.preview_state);
        let idx = self.preview_frame_idx % count;
        if self.preview_texture_state != self.preview_state || self.preview_textures.len() != count
        {
            self.preview_textures = vec![None; count];
            self.preview_texture_state = self.preview_state;
        }
        if let Some(existing) = &self.preview_textures[idx] {
            return existing.clone();
        }
        let img = self
            .preview_sprites
            .get_frame_rgba(self.preview_state, idx, false);
        let handle = ctx.load_texture(
            format!(
                "pili_settings_preview_{}_{}_{}",
                self.draft.pet_skin,
                self.preview_state.as_str(),
                idx
            ),
            (*img).clone(),
            TextureOptions::LINEAR,
        );
        self.preview_textures[idx] = Some(handle.clone());
        handle
    }
}

fn tab_button(
    ui: &mut Ui,
    palette: &ThemePalette,
    active: &mut SettingsTab,
    target: SettingsTab,
    label: &str,
) {
    let selected = *active == target;
    let fill = if selected {
        palette.primary_fill()
    } else {
        palette.btn_fill()
    };
    let fg = if selected {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    let stroke = if selected {
        Stroke::new(0.9_f32, Color32::from_rgba_unmultiplied(255, 244, 250, 82))
    } else {
        Stroke::new(0.95_f32, palette.btn_rim())
    };
    if ui
        .add(
            egui::Button::new(RichText::new(label).color(fg).strong().size(13.0))
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(13)),
        )
        .clicked()
    {
        *active = target;
    }
}

fn pet_state_label_vi(state: PetState) -> &'static str {
    match state {
        PetState::Idle => "Thư giãn (Idle)",
        PetState::Walking => "Đang đi dạo (Walking)",
        PetState::Sleeping => "Đang ngủ Zzz (Sleeping)",
        PetState::Dragged => "Bị nhấc lên (Dragged)",
        PetState::Falling => "Đang rơi xuống (Falling)",
        PetState::Thinking => "Đang suy nghĩ / OCR (Thinking)",
        PetState::Speaking => "Vui vẻ báo kết quả (Speaking)",
        PetState::Ghost => "Chế độ Ghost tập trung",
    }
}

fn pet_state_short_vi(state: PetState) -> &'static str {
    match state {
        PetState::Idle => "Idle",
        PetState::Walking => "Đi dạo",
        PetState::Sleeping => "Ngủ Zzz",
        PetState::Dragged => "Kéo",
        PetState::Falling => "Rơi",
        PetState::Thinking => "Nghĩ",
        PetState::Speaking => "Vui",
        PetState::Ghost => "Ghost",
    }
}

// ============================================================================
// 2. History & Vocabulary Dialog
// ============================================================================

/// Actions emitted by [`HistoryDialogState::render`].
#[derive(Debug, Clone, PartialEq)]
pub enum HistoryAction {
    ToggleFavorite(i64),
    Delete(i64),
    ClearNonFavorites,
    Retranslate(String),
    Copy(String),
    ExportCsv(PathBuf, bool),
    ExportAnki(PathBuf, bool),
    Close,
}

/// Searchable History & Favorites Vocabulary notebook with CSV & Anki TSV export actions.
#[derive(Debug, Clone)]
pub struct HistoryDialogState {
    pub open: bool,
    pub search_query: String,
    pub favorites_only: bool,
    pub export_dir: PathBuf,
    pub status_message: Option<String>,
}

impl Default for HistoryDialogState {
    fn default() -> Self {
        Self::new()
    }
}

impl HistoryDialogState {
    /// Creates a closed [`HistoryDialogState`] with default export directory `~/.pil_translation/exports`.
    pub fn new() -> Self {
        let export_dir = dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".pil_translation")
            .join("exports");
        Self {
            open: false,
            search_query: String::new(),
            favorites_only: false,
            export_dir,
            status_message: None,
        }
    }

    /// Opens the history dialog.
    pub fn open(&mut self) {
        self.open = true;
        self.status_message = None;
    }

    /// Sets an informational banner (e.g., after exporting CSV/Anki TSV).
    pub fn set_status(&mut self, msg: impl Into<String>) {
        self.status_message = Some(msg.into());
    }

    /// Filters `items` using Unicode case-insensitive search and the favorites toggle.
    pub fn filtered_items<'a>(&self, items: &'a [HistoryItem]) -> Vec<&'a HistoryItem> {
        let query = self.search_query.trim().to_lowercase();
        items
            .iter()
            .filter(|item| !self.favorites_only || item.favorite)
            .filter(|item| {
                if query.is_empty() {
                    return true;
                }
                item.source_text.to_lowercase().contains(&query)
                    || item.translated_text.to_lowercase().contains(&query)
                    || item.phonetic.to_lowercase().contains(&query)
                    || item.engine.to_lowercase().contains(&query)
            })
            .collect()
    }

    /// Renders the History & Vocabulary notebook dialog and emits [`HistoryAction`]s.
    pub fn render(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        items: &[HistoryItem],
        palette: &ThemePalette,
    ) -> Vec<HistoryAction> {
        let mut actions = Vec::new();
        if !self.open {
            return actions;
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            actions.push(HistoryAction::Close);
            return actions;
        }

        let filtered = self.filtered_items(items);

        let bg_slot = ui.painter().add(egui::Shape::Noop);
        let card_resp = Frame::NONE
            .outer_margin(Margin::same(3))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(560.0);

            // Title row
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("★ Lịch sử & Sổ từ vựng")
                        .size(18.0)
                        .strong()
                        .color(palette.text_primary),
                );
                pill_badge(
                    ui,
                    &format!("{} mục", filtered.len()),
                    palette.accent_violet_soft,
                    palette.accent_violet,
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("×").size(16.0).strong())
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE),
                        )
                        .clicked()
                    {
                        self.open = false;
                        actions.push(HistoryAction::Close);
                    }
                });
            });

            ui.add_space(8.0);

            // Search + Favorites toggle
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search_query)
                        .hint_text("🔍 Tìm từ gốc, nghĩa tiếng Việt, phiên âm IPA...")
                        .desired_width(380.0),
                );
                let fav_lbl = if self.favorites_only {
                    "⭐ Chỉ từ yêu thích"
                } else {
                    "☆ Tất cả lịch sử"
                };
                if ui
                    .add(
                        egui::Button::new(RichText::new(fav_lbl).color(if self.favorites_only {
                            palette.gold
                        } else {
                            palette.text_primary
                        }))
                        .fill(if self.favorites_only {
                            palette.warning_soft
                        } else {
                            palette.bg_elevated
                        }),
                    )
                    .clicked()
                {
                    self.favorites_only = !self.favorites_only;
                }
            });

            ui.add_space(6.0);

            // Export & Cleanup toolbar
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button("Xuất CSV")
                    .on_hover_text("Xuất sổ từ ra tệp CSV (UTF-8 BOM cho Excel)")
                    .clicked()
                {
                    let filename = if self.favorites_only {
                        "pili_favorites.csv"
                    } else {
                        "pili_history.csv"
                    };
                    actions.push(HistoryAction::ExportCsv(
                        self.export_dir.join(filename),
                        self.favorites_only,
                    ));
                }

                if ui
                    .button("Xuất Anki TSV")
                    .on_hover_text("Xuất flashcard Anki (Mặt trước / Mặt sau + IPA)")
                    .clicked()
                {
                    let filename = if self.favorites_only {
                        "pili_anki_favorites.tsv"
                    } else {
                        "pili_anki.tsv"
                    };
                    actions.push(HistoryAction::ExportAnki(
                        self.export_dir.join(filename),
                        self.favorites_only,
                    ));
                }

                if ui
                    .button("🗑 Xóa lịch sử thường")
                    .on_hover_text("Xóa các mục chưa gắn sao, giữ nguyên Sổ từ yêu thích")
                    .clicked()
                {
                    actions.push(HistoryAction::ClearNonFavorites);
                }

                if let Some(msg) = &self.status_message {
                    pill_badge(ui, msg, palette.success_soft, palette.success);
                }
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(6.0);

            // Adaptive scrollable history list with right gutter so scrollbar never touches cards
            let list_max_h = (ui.available_height() - 12.0).max(220.0);
            ScrollArea::vertical()
                .id_salt("pili_history_items_scroll")
                .max_height(list_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin {
                            left: 0,
                            right: 12,
                            top: 0,
                            bottom: 2,
                        })
                        .show(ui, |ui| {
                            if filtered.is_empty() {
                                ui.add_space(24.0);
                                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                                    let empty_msg = if self.favorites_only {
                                        "Chưa có từ yêu thích nào. Nhấn ☆ Lưu trên thẻ kết quả để lưu vào Sổ từ!"
                                    } else if !self.search_query.trim().is_empty() {
                                        "Không tìm thấy kết quả phù hợp với từ khóa của bạn."
                                    } else {
                                        "Chưa có lịch sử dịch nào. Hãy nhấn Alt+Q để khoanh vùng dịch ngay!"
                                    };
                                    ui.label(
                                        RichText::new(empty_msg)
                                            .size(13.5)
                                            .color(palette.text_muted),
                                    );
                                });
                                ui.add_space(24.0);
                                return;
                            }

                            for item in filtered {
                                subcard_frame(palette).show(ui, |ui| {
                                    ui.set_width(ui.available_width());

                                    // Row header: lang pill, engine pill, IPA, timestamp, action icons
                                    ui.horizontal_wrapped(|ui| {
                                        let pair = format!(
                                            "{} → {}",
                                            short_lang_tag(&item.source_lang),
                                            short_lang_tag(&item.target_lang)
                                        );
                                        pill_badge(
                                            ui,
                                            &pair,
                                            palette.accent_violet_soft,
                                            palette.accent_violet,
                                        );

                                        let (ebg, efg, elbl) =
                                            palette.engine_badge(&item.engine, false);
                                        pill_badge(ui, &elbl, ebg, efg);

                                        if !item.phonetic.trim().is_empty() {
                                            ui.label(
                                                RichText::new(&item.phonetic)
                                                    .size(12.2)
                                                    .color(palette.accent_teal),
                                            );
                                        }

                                        if !item.created_at.trim().is_empty() {
                                            ui.label(
                                                RichText::new(&item.created_at)
                                                    .size(11.0)
                                                    .color(palette.text_muted),
                                            );
                                        }

                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            if let Some(id) = item.id {
                                                if ui
                                                    .small_button("🗑")
                                                    .on_hover_text("Xóa mục này")
                                                    .clicked()
                                                {
                                                    actions.push(HistoryAction::Delete(id));
                                                }
                                            }

                                            if ui
                                                .small_button("⟳")
                                                .on_hover_text("Dịch lại văn bản này")
                                                .clicked()
                                            {
                                                actions.push(HistoryAction::Retranslate(
                                                    item.source_text.clone(),
                                                ));
                                            }

                                            if ui
                                                .small_button("Chép")
                                                .on_hover_text("Chép bản dịch")
                                                .clicked()
                                            {
                                                actions.push(HistoryAction::Copy(
                                                    item.translated_text.clone(),
                                                ));
                                            }

                                            if let Some(id) = item.id {
                                                let star = if item.favorite { "★" } else { "☆" };
                                                let col = if item.favorite {
                                                    palette.gold
                                                } else {
                                                    palette.text_muted
                                                };
                                                if ui
                                                    .add(
                                                        egui::Button::new(
                                                            RichText::new(star)
                                                                .size(14.5)
                                                                .color(col),
                                                        )
                                                        .frame(false),
                                                    )
                                                    .on_hover_text("Đánh dấu yêu thích")
                                                    .clicked()
                                                {
                                                    actions
                                                        .push(HistoryAction::ToggleFavorite(id));
                                                }
                                            }
                                        });
                                    });

                                    ui.add_space(5.0);
                                    ui.add(
                                        Label::new(
                                            RichText::new(&item.translated_text)
                                                .size(14.5)
                                                .strong()
                                                .color(palette.text_primary),
                                        )
                                        .selectable(true)
                                        .wrap(),
                                    );
                                    ui.add_space(2.0);
                                    ui.add(
                                        Label::new(
                                            RichText::new(&item.source_text)
                                                .size(12.5)
                                                .color(palette.text_muted),
                                        )
                                        .selectable(true)
                                        .wrap(),
                                    );
                                });
                                ui.add_space(6.0);
                            }
                        });
                });
        });

        ui.painter().set(
            bg_slot,
            liquid_glass_surface_shape(card_resp.response.rect, 18.0, palette, 1.0, false),
        );

        actions
    }
}

// ============================================================================
// 3. Interactive Quick Lookup & Translator Dialog (Việt ↔ Anh)
// ============================================================================

/// Actions emitted by [`QuickInputState::render`].
#[derive(Debug, Clone, PartialEq)]
pub enum QuickInputAction {
    Translate {
        text: String,
        source_lang: String,
        target_lang: String,
    },
    CopyText(String),
    Speak {
        text: String,
        lang: String,
        audio_url: String,
    },
    ToggleFavorite(i64),
    Close,
}

/// Interactive popup for looking up Vietnamese → English (and English → Vietnamese / Auto) words
/// or multi-line sentences with live inline results, IPA, TTS pronunciation, alternatives, and copy.
#[derive(Debug, Clone)]
pub struct QuickInputState {
    pub open: bool,
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub loading: bool,
    pub last_result: Option<TranslationResult>,
    pub last_history_id: Option<i64>,
    pub last_favorite: bool,
    pub last_error: Option<String>,
    pub show_more_langs: bool,
    copied_notice_secs: f32,
    focus_requested: bool,
}

impl Default for QuickInputState {
    fn default() -> Self {
        Self::new("vi")
    }
}

impl QuickInputState {
    /// Creates a closed [`QuickInputState`] defaulting to **Việt → Anh** (`vi → en`) so the
    /// user can open it and immediately search Vietnamese words/phrases into English.
    pub fn new(primary_lang: &str) -> Self {
        let src = if primary_lang.trim().is_empty() || primary_lang.eq_ignore_ascii_case("en") {
            "vi".to_string()
        } else {
            primary_lang.trim().to_string()
        };
        Self {
            open: false,
            text: String::new(),
            source_lang: src,
            target_lang: "en".to_string(),
            loading: false,
            last_result: None,
            last_history_id: None,
            last_favorite: false,
            last_error: None,
            show_more_langs: false,
            copied_notice_secs: 0.0,
            focus_requested: false,
        }
    }

    /// Opens the interactive lookup popup and focuses the input box right away.
    pub fn open_fresh(&mut self) {
        self.open = true;
        self.focus_requested = true;
    }

    /// Marks an active lookup request as loading.
    pub fn set_loading(&mut self) {
        self.loading = true;
        self.last_error = None;
    }

    /// Populates the inline result area with a completed translation or error.
    pub fn set_result(&mut self, result: TranslationResult, history_id: Option<i64>) {
        self.loading = false;
        if let Some(err) = result.error.clone() {
            self.last_error = Some(err);
            return;
        }
        self.last_error = None;
        self.last_result = Some(result);
        self.last_history_id = history_id;
        self.last_favorite = false;
    }

    /// Synchronizes favorite status if the displayed lookup matches `history_id`.
    pub fn set_favorite(&mut self, history_id: i64, favorite: bool) {
        if self.last_history_id == Some(history_id) {
            self.last_favorite = favorite;
        }
    }

    /// Smartly swaps source and target languages (handling `auto` sensibly).
    pub fn swap_languages(&mut self) {
        if self.source_lang == "auto" {
            let old_target = self.target_lang.clone();
            self.source_lang = old_target.clone();
            self.target_lang = if old_target.eq_ignore_ascii_case("vi") {
                "en".to_string()
            } else {
                "vi".to_string()
            };
        } else {
            std::mem::swap(&mut self.source_lang, &mut self.target_lang);
        }
    }

    /// Sets an explicit language pair (`src -> tgt`).
    pub fn set_direction(&mut self, src: &str, tgt: &str) {
        self.source_lang = src.to_string();
        self.target_lang = tgt.to_string();
    }

    /// Renders the interactive Quick Lookup dialog and emits [`QuickInputAction`]s.
    pub fn render(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
    ) -> Vec<QuickInputAction> {
        let mut actions = Vec::new();
        if !self.open {
            return actions;
        }

        let dt = ctx.input(|i| {
            if i.unstable_dt > 0.0 && i.unstable_dt < 0.25 {
                i.unstable_dt
            } else {
                1.0 / 60.0
            }
        });
        if self.copied_notice_secs > 0.0 {
            self.copied_notice_secs = (self.copied_notice_secs - dt).max(0.0);
            ctx.request_repaint_after(Duration::from_millis(33));
        }
        if self.loading {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.open = false;
            actions.push(QuickInputAction::Close);
            return actions;
        }

        // Plain Enter or Ctrl+Enter submits immediately; Shift+Enter inserts a real newline!
        let enter_submit = ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, Key::Enter)
                || i.consume_key(Modifiers::COMMAND, Key::Enter)
                || i.consume_key(Modifiers::CTRL, Key::Enter)
        });

        let mut retranslate_requested = false;
        let bg_slot = ui.painter().add(egui::Shape::Noop);
        let card_resp = Frame::NONE
            .outer_margin(Margin::same(3))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_min_width(452.0);

                // 1. Cozy Header Row
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("📖 Tra từ & Dịch nhanh")
                            .size(16.0)
                            .strong()
                            .color(palette.text_primary),
                    );

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("×")
                                        .size(15.0)
                                        .color(palette.text_primary)
                                        .strong(),
                                )
                                .min_size(Vec2::new(28.0, 24.0))
                                .fill(palette.btn_fill())
                                .stroke(Stroke::new(0.9_f32, palette.btn_rim()))
                                .corner_radius(CornerRadius::same(11)),
                            )
                            .on_hover_text("Đóng (ESC)")
                            .clicked()
                        {
                            self.open = false;
                            actions.push(QuickInputAction::Close);
                        }
                    });
                });

                ui.add_space(7.0);

                // 2. 1-Click Mode Pills: Việt → Anh | Anh → Việt | Tự động | ⇄ | Khác
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let is_vi_en = self.source_lang == "vi" && self.target_lang == "en";
                    let is_en_vi = self.source_lang == "en" && self.target_lang == "vi";
                    let is_auto = self.source_lang == "auto";

                    if mode_pill_btn(ui, palette, "Việt → Anh", is_vi_en) && !is_vi_en {
                        self.set_direction("vi", "en");
                        retranslate_requested = true;
                    }
                    if mode_pill_btn(ui, palette, "Anh → Việt", is_en_vi) && !is_en_vi {
                        self.set_direction("en", "vi");
                        retranslate_requested = true;
                    }
                    if mode_pill_btn(ui, palette, "Tự động", is_auto) && !is_auto {
                        self.set_direction("auto", "vi");
                        retranslate_requested = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("⇄")
                                    .size(12.5)
                                    .color(palette.text_primary)
                                    .strong(),
                            )
                            .fill(palette.btn_fill())
                            .stroke(Stroke::new(0.9_f32, palette.btn_rim()))
                            .corner_radius(CornerRadius::same(11)),
                        )
                        .on_hover_text("Đảo chiều ngôn ngữ")
                        .clicked()
                    {
                        self.swap_languages();
                        retranslate_requested = true;
                    }
                    let more_lbl = if self.show_more_langs {
                        "Khác ▴"
                    } else {
                        "Khác ▾"
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(more_lbl)
                                    .size(11.6)
                                    .color(palette.text_secondary),
                            )
                            .fill(palette.btn_fill())
                            .stroke(Stroke::new(0.9_f32, palette.btn_rim()))
                            .corner_radius(CornerRadius::same(11)),
                        )
                        .on_hover_text("Chọn thêm tiếng Nhật, Hàn, Trung, Pháp, Đức...")
                        .clicked()
                    {
                        self.show_more_langs = !self.show_more_langs;
                    }
                });

                if self.show_more_langs {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ComboBox::from_id_salt("pili_quick_src")
                            .width(155.0)
                            .selected_text(language_label(&self.source_lang))
                            .show_ui(ui, |ui| {
                                for &code in QUICK_SOURCE_OPTIONS {
                                    ui.selectable_value(
                                        &mut self.source_lang,
                                        code.to_string(),
                                        language_label(code),
                                    );
                                }
                            });
                        ui.label(RichText::new("→").color(palette.text_muted));
                        ComboBox::from_id_salt("pili_quick_tgt")
                            .width(155.0)
                            .selected_text(language_label(&self.target_lang))
                            .show_ui(ui, |ui| {
                                for &code in LANG_OPTIONS {
                                    ui.selectable_value(
                                        &mut self.target_lang,
                                        code.to_string(),
                                        language_label(code),
                                    );
                                }
                            });
                    });
                }

                ui.add_space(8.0);

                // 3. Input Editor (Enter submits, Shift+Enter inserts newline)
                let hint = if self.source_lang == "vi" && self.target_lang == "en" {
                    "Gõ từ hoặc câu tiếng Việt cần tra sang tiếng Anh... (Enter để tra • Shift+Enter xuống dòng)"
                } else if self.source_lang == "en" && self.target_lang == "vi" {
                    "Nhập từ hoặc đoạn tiếng Anh cần dịch sang tiếng Việt... (Enter để dịch • Shift+Enter xuống dòng)"
                } else {
                    "Nhập hoặc dán văn bản cần dịch... (Enter để dịch • Shift+Enter xuống dòng)"
                };

                let edit_resp = ui.add(
                    TextEdit::multiline(&mut self.text)
                        .desired_rows(2)
                        .desired_width(ui.available_width())
                        .hint_text(hint),
                );
                if self.focus_requested {
                    edit_resp.request_focus();
                    self.focus_requested = false;
                }

                ui.add_space(7.0);

                // 4. Action Row
                let trimmed = self.text.trim().to_string();
                let can_submit = !trimmed.is_empty();

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} ký tự", self.text.chars().count()))
                            .size(11.5)
                            .color(palette.text_muted),
                    );
                    if ui
                        .add_enabled(
                            can_submit || self.last_result.is_some(),
                            egui::Button::new(
                                RichText::new("Xóa").size(11.8).color(palette.text_secondary),
                            )
                            .fill(palette.btn_fill())
                            .stroke(Stroke::new(0.85_f32, palette.btn_rim()))
                            .corner_radius(CornerRadius::same(11)),
                        )
                        .clicked()
                    {
                        self.text.clear();
                        self.last_result = None;
                        self.last_history_id = None;
                        self.last_error = None;
                        self.focus_requested = true;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let btn_label = if self.loading {
                            "Đang tra..."
                        } else if self.source_lang == "vi" && self.target_lang == "en" {
                            "Tra sang Anh (Enter)"
                        } else {
                            "Dịch ngay (Enter)"
                        };
                        let submit_clicked = ui
                            .add_enabled(
                                can_submit && !self.loading,
                                primary_button(palette, btn_label),
                            )
                            .clicked();
                        if can_submit && (submit_clicked || enter_submit || retranslate_requested) {
                            self.set_loading();
                            actions.push(QuickInputAction::Translate {
                                text: trimmed,
                                source_lang: self.source_lang.clone(),
                                target_lang: self.target_lang.clone(),
                            });
                        }
                    });
                });

                ui.add_space(8.0);

                // 5. Live Inline Result Area (stays right inside this popup!)
                let result_max_h = (ui.available_height() - 4.0).clamp(135.0, 265.0);
                if self.loading {
                    subcard_frame(palette).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new("Đang tra từ & dịch mượt...")
                                    .size(13.0)
                                    .color(palette.text_secondary),
                            );
                        });
                    });
                } else if let Some(err) = self.last_error.clone() {
                    Frame::NONE
                        .fill(palette.danger_soft)
                        .stroke(Stroke::new(0.95_f32, palette.danger))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                Label::new(RichText::new(err).size(12.8).color(palette.danger))
                                    .wrap(),
                            );
                        });
                } else if let Some(res) = self.last_result.clone() {
                    subcard_frame(palette).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ScrollArea::vertical()
                            .id_salt("pili_quick_lookup_result_scroll")
                            .max_height(result_max_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                // Result header: direction + engine + quick actions
                                ui.horizontal_wrapped(|ui| {
                                    let pair = format!(
                                        "{} → {}",
                                        short_lang_tag(&res.source_lang),
                                        short_lang_tag(&res.target_lang)
                                    );
                                    pill_badge(
                                        ui,
                                        &pair,
                                        palette.accent_violet_soft,
                                        palette.accent_violet,
                                    );
                                    let (ebg, efg, elbl) =
                                        palette.engine_badge(&res.engine, res.from_cache);
                                    pill_badge(ui, &elbl, ebg, efg);

                                    if res.duration_ms > 0.0 && !res.from_cache {
                                        ui.label(
                                            RichText::new(format!("{:.0}ms", res.duration_ms))
                                                .size(10.8)
                                                .color(palette.text_muted),
                                        );
                                    }

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if self.copied_notice_secs > 0.0 {
                                            ui.label(
                                                RichText::new("✔ Đã chép")
                                                    .size(11.3)
                                                    .color(palette.success)
                                                    .strong(),
                                            );
                                        }

                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Chép")
                                                        .size(11.5)
                                                        .color(Color32::WHITE)
                                                        .strong(),
                                                )
                                                .fill(palette.primary_fill())
                                                .stroke(Stroke::NONE)
                                                .corner_radius(CornerRadius::same(10)),
                                            )
                                            .on_hover_text("Chép kết quả dịch")
                                            .clicked()
                                        {
                                            self.copied_notice_secs = 1.6;
                                            actions.push(QuickInputAction::CopyText(
                                                res.translated_text.clone(),
                                            ));
                                        }

                                        // Pronounce the target text when translating VI -> EN
                                        // (so user hears the English word!), or source when EN -> VI.
                                        let (speak_text, speak_lang, audio_url) =
                                            if res.target_lang.eq_ignore_ascii_case("en") {
                                                (
                                                    res.translated_text.clone(),
                                                    "en".to_string(),
                                                    String::new(),
                                                )
                                            } else {
                                                (
                                                    res.source_text.clone(),
                                                    res.source_lang.clone(),
                                                    res.dictionary
                                                        .as_ref()
                                                        .map(|d| d.audio_url.clone())
                                                        .unwrap_or_default(),
                                                )
                                            };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("🔊 Nghe")
                                                        .size(11.5)
                                                        .color(palette.text_primary),
                                                )
                                                .fill(palette.btn_fill())
                                                .stroke(Stroke::new(0.85_f32, palette.btn_rim()))
                                                .corner_radius(CornerRadius::same(10)),
                                            )
                                            .on_hover_text("Nghe phát âm")
                                            .clicked()
                                        {
                                            actions.push(QuickInputAction::Speak {
                                                text: speak_text,
                                                lang: speak_lang,
                                                audio_url,
                                            });
                                        }

                                        if let Some(hid) = self.last_history_id {
                                            let star_lbl =
                                                if self.last_favorite { "★" } else { "☆" };
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(star_lbl).size(12.0).color(
                                                            if self.last_favorite {
                                                                palette.gold
                                                            } else {
                                                                palette.text_primary
                                                            },
                                                        ),
                                                    )
                                                    .fill(palette.btn_fill())
                                                    .stroke(Stroke::new(
                                                        0.85_f32,
                                                        palette.btn_rim(),
                                                    ))
                                                    .corner_radius(CornerRadius::same(10)),
                                                )
                                                .on_hover_text("Lưu vào Sổ từ yêu thích")
                                                .clicked()
                                            {
                                                self.last_favorite = !self.last_favorite;
                                                actions.push(QuickInputAction::ToggleFavorite(hid));
                                            }
                                        }
                                    });
                                });

                                ui.add_space(7.0);

                                // Main translated text (selectable, multi-line preserved!)
                                ui.add(
                                    Label::new(
                                        RichText::new(&res.translated_text)
                                            .size(16.5)
                                            .strong()
                                            .color(palette.text_primary),
                                    )
                                    .selectable(true)
                                    .wrap(),
                                );

                                // Phonetic / IPA line
                                let phonetic = res
                                    .dictionary
                                    .as_ref()
                                    .map(|d| d.phonetic.trim())
                                    .filter(|p| !p.is_empty())
                                    .unwrap_or(res.transliteration.trim());
                                if !phonetic.is_empty() {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(phonetic)
                                            .size(12.4)
                                            .italics()
                                            .color(palette.accent_teal),
                                    );
                                }

                                // Alternative word / synonym chips (super handy for VI -> EN lookup!)
                                if !res.alternatives.is_empty() {
                                    ui.add_space(7.0);
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new("Gợi ý khác:")
                                                .size(11.3)
                                                .color(palette.text_muted),
                                        );
                                        for alt in res.alternatives.iter().take(6) {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(alt)
                                                            .size(11.6)
                                                            .color(palette.text_primary),
                                                    )
                                                    .fill(palette.chip_fill())
                                                    .stroke(Stroke::new(
                                                        0.85_f32,
                                                        palette.btn_rim(),
                                                    ))
                                                    .corner_radius(CornerRadius::same(10)),
                                                )
                                                .on_hover_text("Nhấn để chép từ này")
                                                .clicked()
                                            {
                                                self.copied_notice_secs = 1.6;
                                                actions.push(QuickInputAction::CopyText(
                                                    alt.clone(),
                                                ));
                                            }
                                        }
                                    });
                                }

                                // Compact dictionary definitions if available
                                if let Some(dict) = &res.dictionary {
                                    for meaning in dict.meanings.iter().take(2) {
                                        ui.add_space(6.0);
                                        if !meaning.part_of_speech.trim().is_empty() {
                                            pill_badge(
                                                ui,
                                                meaning.part_of_speech.trim(),
                                                palette.accent_teal_soft,
                                                palette.accent_teal,
                                            );
                                            ui.add_space(2.0);
                                        }
                                        for (idx, def) in meaning.definitions.iter().take(2).enumerate()
                                        {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(format!("{}. {}", idx + 1, def))
                                                        .size(12.2)
                                                        .color(palette.text_secondary),
                                                )
                                                .selectable(true)
                                                .wrap(),
                                            );
                                        }
                                    }
                                }
                            });
                    });
                } else {
                    subcard_frame(palette).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(
                                "Mẹo: Gõ từ tiếng Việt (VD: \"tận tâm\", \"mượt mà\") rồi nhấn Enter — Pili hiện nghĩa tiếng Anh, gợi ý từ gần nghĩa & nút đọc phát âm ngay tại đây!",
                            )
                            .size(12.2)
                            .color(palette.text_muted),
                        );
                    });
                }
            });

        ui.painter().set(
            bg_slot,
            liquid_glass_surface_shape(card_resp.response.rect, 18.0, palette, 1.0, false),
        );

        actions
    }
}

fn mode_pill_btn(ui: &mut Ui, palette: &ThemePalette, label: &str, active: bool) -> bool {
    let fill = if active {
        palette.primary_fill()
    } else {
        palette.btn_fill()
    };
    let fg = if active {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    let stroke = if active {
        Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(255, 244, 250, 78))
    } else {
        Stroke::new(0.85_f32, palette.btn_rim())
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(12.0).color(fg).strong())
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(12)),
    )
    .clicked()
}
