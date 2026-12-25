//! Flagship 3-Mode Dialogs (`Obsidian Frost`, `Porcelain Milk`, `Sakura Atelier`):
//! 1. 2-Column Flagship Settings Studio (live 3-Mode Theme Switcher, Circular WLOP Gallery,
//!    Sleek Sliders, Pill Toggles, Azure F0 Quota Meter, and Global Hotkeys).
//! 2. Searchable History & Vocabulary Notebook Dialog.
//! 3. Interactive Spotlight / Craft / Atelier Quick Lookup Dialog (`Tra từ & Dịch nhanh`).

use std::f32::consts::TAU;
use std::path::PathBuf;
use std::time::Duration;

use egui::text::LayoutJob;
use egui::{
    Align, Align2, Color32, ComboBox, Context, CornerRadius, CursorIcon, Frame, Image, Key, Label,
    Layout, Margin, Modifiers, Painter, Pos2, Rect, Response, RichText, ScrollArea, Sense, Shape,
    Stroke, StrokeKind, TextEdit, TextFormat, TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
    ViewportCommand,
};

use crate::assets::{SpriteManager, WLOP_AVATARS};
use crate::models::{
    AppConfig, HistoryItem, PetState, TranslationResult, AZURE_F0_MONTHLY_CHAR_LIMIT,
    DEFAULT_AZURE_ENDPOINT, DEFAULT_AZURE_REGION, MAX_GLASS_OPACITY, MIN_GLASS_OPACITY,
};
use crate::ui::icons::{paint_icon, PiliIcon};
use crate::ui::theme::{
    azure_button, font_bold, font_italic, font_regular, icon_button, language_label,
    liquid_glass_surface_shape, pill_badge, pill_toggle, primary_button, segmented_control,
    short_lang_tag, sleek_slider, subcard_frame, ThemePalette, UiThemeMode,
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
    ("en", "Tiếng Anh"),
    ("vi", "Tiếng Việt"),
    ("ja", "Tiếng Nhật"),
    ("ko", "Tiếng Hàn"),
    ("zh", "Tiếng Trung"),
];

const DIALOG_SHADOW_PAD: f32 = 14.0;

// ============================================================================
// 1. Flagship 2-Column Settings Studio
// ============================================================================

/// Sidebar section selection inside [`SettingsDialogState`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    General,
    EnginesAndOcr,
    Pet,
    Hotkeys,
}

impl SettingsTab {
    const fn title(self) -> &'static str {
        match self {
            Self::General => "Chung",
            Self::EnginesAndOcr => "Dịch & Azure F0",
            Self::Pet => "Avatar & Pet",
            Self::Hotkeys => "Phím tắt",
        }
    }

    const fn subtitle(self) -> &'static str {
        match self {
            Self::General => "Giao diện 3 chế độ, ngôn ngữ và trải nghiệm dịch",
            Self::EnginesAndOcr => "Microsoft Azure F0 miễn phí, chuỗi dự phòng & OCR",
            Self::Pet => "Tùy chỉnh trợ lý nổi trên màn hình",
            Self::Hotkeys => "Tổ hợp phím tắt toàn cục & chu kỳ phụ đề Live",
        }
    }

    const fn icon(self) -> PiliIcon {
        match self {
            Self::General => PiliIcon::Sliders,
            Self::EnginesAndOcr => PiliIcon::Languages,
            Self::Pet => PiliIcon::UserAvatar,
            Self::Hotkeys => PiliIcon::Keyboard,
        }
    }

    const fn all() -> [Self; 4] {
        [Self::General, Self::EnginesAndOcr, Self::Pet, Self::Hotkeys]
    }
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
    /// Emitted immediately when user clicks a theme card/dot or drags the glass opacity slider
    /// so the app can live-preview the new theme across open viewports before saving.
    PreviewTheme(String, f32),
    Close,
}

/// Flagship 2-column Settings studio with live 3-Mode theme switcher, circular WLOP avatar
/// gallery, precision sliders & pill toggles, Azure F0 quota meter, and live pet preview.
pub struct SettingsDialogState {
    pub open: bool,
    pub active_tab: SettingsTab,
    pub draft: AppConfig,
    pub show_azure_key: bool,
    pub azure_test_status: AzureTestStatus,
    pub show_custom_skin_panel: bool,
    show_advanced_pet: bool,

    // Live animated pet preview state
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
        let preview_sprites = SpriteManager::new(&config.pet_skin, &config.custom_skin_dir, 112);
        let key = (config.pet_skin.clone(), config.custom_skin_dir.clone());
        let show_custom = !SpriteManager::is_wlop_skin(&config.pet_skin);
        Self {
            open: false,
            active_tab: SettingsTab::General,
            draft: config.clone(),
            show_azure_key: false,
            azure_test_status: AzureTestStatus::Idle,
            show_custom_skin_panel: show_custom,
            show_advanced_pet: show_custom,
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
        self.draft.clamp_glass_opacity();
        self.open = true;
        self.azure_test_status = AzureTestStatus::Idle;
        let show_custom = !SpriteManager::is_wlop_skin(&config.pet_skin);
        self.show_custom_skin_panel = show_custom;
        self.show_advanced_pet = show_custom;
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

    /// Returns whether an Azure F0 key is available via draft config or environment variable.
    fn azure_is_configured(&self) -> bool {
        if !self.draft.azure_translator_key.trim().is_empty() {
            return true;
        }
        std::env::var("AZURE_TRANSLATOR_KEY")
            .map(|v| !v.trim().is_empty())
            .unwrap_or(false)
    }

    /// Renders the 2-column Settings studio and emits [`SettingsAction`]s.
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

        let outer_rect = ui.available_rect_before_wrap();
        let card_rect = outer_rect.shrink(DIALOG_SHADOW_PAD);
        if card_rect.width() < 240.0 || card_rect.height() < 200.0 {
            return actions;
        }
        ui.allocate_rect(outer_rect, Sense::hover());

        let radius = 16.0_f32;
        let sidebar_w = if card_rect.width() < 640.0 {
            166.0
        } else {
            192.0
        };
        let split_x = card_rect.left() + sidebar_w;
        let header_h = 46.0_f32;
        let footer_h = 42.0_f32;

        // 1. Unified 6-layer feathered Gaussian frosted glass surface
        ui.painter()
            .add(liquid_glass_surface_shape(card_rect, radius, palette, 1.0, false));

        // 2. Subtle translucent left sidebar surface + vertical hairline divider
        let sidebar_rect = Rect::from_min_max(card_rect.min, Pos2::new(split_x, card_rect.max.y));
        let sidebar_fill_rect = Rect::from_min_max(
            Pos2::new(card_rect.left() + 1.0, card_rect.top() + 1.0),
            Pos2::new(split_x, card_rect.bottom() - 1.0),
        );
        let sidebar_fill = sidebar_surface_color(palette);
        let sidebar_r = (radius - 1.0).max(0.0).round() as u8;
        ui.painter().rect_filled(
            sidebar_fill_rect,
            CornerRadius {
                nw: sidebar_r,
                sw: sidebar_r,
                ne: 0,
                se: 0,
            },
            sidebar_fill,
        );
        ui.painter().line_segment(
            [
                Pos2::new(split_x, card_rect.top() + 1.0),
                Pos2::new(split_x, card_rect.bottom() - 1.0),
            ],
            Stroke::new(1.0_f32, palette.divider_color()),
        );

        // 3. Header & Footer hairlines (Obsidian extends header line cleanly across sidebar too)
        let header_y = card_rect.top() + header_h;
        let header_line_left = if palette.mode == UiThemeMode::Obsidian {
            card_rect.left() + 1.0
        } else {
            split_x
        };
        ui.painter().line_segment(
            [
                Pos2::new(header_line_left, header_y),
                Pos2::new(card_rect.right() - 1.0, header_y),
            ],
            Stroke::new(1.0_f32, palette.divider_color()),
        );

        let footer_y = card_rect.bottom() - footer_h;
        ui.painter().line_segment(
            [
                Pos2::new(split_x, footer_y),
                Pos2::new(card_rect.right() - 1.0, footer_y),
            ],
            Stroke::new(1.0_f32, palette.divider_color()),
        );

        // Allow dragging frameless settings window by the empty header band
        let drag_band = Rect::from_min_max(
            Pos2::new(card_rect.left(), card_rect.top()),
            Pos2::new(card_rect.right() - 180.0, header_y),
        );
        let drag_resp = ui.interact(
            drag_band,
            ui.id().with("pili_settings_drag_header"),
            Sense::drag(),
        );
        if drag_resp.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }

        // 4. Left Sidebar Content (Brand Lockup + 4 Nav Rows + Quick 3-Theme Dots)
        let mut sidebar_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(sidebar_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        self.render_sidebar(&mut sidebar_ui, sidebar_rect, header_h, palette, &mut actions);

        // 5. Right Header Bar (Section Title + Subtitle + Azure F0 Live Pill + Unboxed Close)
        let right_header_rect = Rect::from_min_max(
            Pos2::new(split_x, card_rect.top()),
            Pos2::new(card_rect.right(), header_y),
        )
        .shrink2(Vec2::new(20.0, 0.0));
        let mut header_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(right_header_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.render_right_header(&mut header_ui, palette, &mut actions);

        // 6. Right Scrollable Content Pane
        let right_body_rect = Rect::from_min_max(
            Pos2::new(split_x, header_y + 1.0),
            Pos2::new(card_rect.right(), footer_y - 1.0),
        );
        let mut body_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(right_body_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        ScrollArea::vertical()
            .id_salt("pili_settings_scroll")
            .max_height(right_body_rect.height().max(120.0))
            .auto_shrink([false, false])
            .show(&mut body_ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin {
                        left: 20,
                        right: 18,
                        top: 6,
                        bottom: 6,
                    })
                    .show(ui, |ui| {
                        ui.set_width((right_body_rect.width() - 38.0).max(200.0));
                        match self.active_tab {
                            SettingsTab::General => {
                                self.render_general_tab(ui, palette, &mut actions);
                            }
                            SettingsTab::EnginesAndOcr => {
                                self.render_engines_tab(ui, palette, &mut actions);
                            }
                            SettingsTab::Pet => {
                                self.render_pet_tab(ctx, ui, palette, &mut actions);
                            }
                            SettingsTab::Hotkeys => {
                                self.render_hotkeys_tab(ui, palette);
                            }
                        }
                    });
            });

        // 7. Fixed Bottom Footer Bar
        let footer_rect = Rect::from_min_max(
            Pos2::new(split_x, footer_y + 1.0),
            Pos2::new(card_rect.right(), card_rect.bottom()),
        )
        .shrink2(Vec2::new(20.0, 0.0));
        let mut footer_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(footer_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        self.render_footer(&mut footer_ui, palette, &mut actions);

        actions
    }

    fn render_sidebar(
        &mut self,
        ui: &mut Ui,
        sidebar_rect: Rect,
        header_h: f32,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        // Brand Lockup aligned cleanly inside top header band
        let brand_rect = Rect::from_min_max(
            sidebar_rect.min,
            Pos2::new(sidebar_rect.max.x, sidebar_rect.top() + header_h),
        )
        .shrink2(Vec2::new(16.0, 0.0));
        let mut brand_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(brand_rect)
                .layout(Layout::left_to_right(Align::Center)),
        );
        brand_ui.spacing_mut().item_spacing.x = 9.0;

        let (badge_rect, _) = brand_ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
        match palette.mode {
            UiThemeMode::Obsidian => {
                brand_ui.painter().rect_filled(
                    badge_rect,
                    CornerRadius::same(7),
                    Color32::from_rgb(31, 35, 45),
                );
                brand_ui.painter().rect_stroke(
                    badge_rect,
                    CornerRadius::same(7),
                    Stroke::new(0.85_f32, palette.border),
                    StrokeKind::Inside,
                );
                paint_icon(
                    brand_ui.painter(),
                    badge_rect.center(),
                    16.0,
                    PiliIcon::BrandCube,
                    palette.text_primary,
                );
            }
            UiThemeMode::Porcelain => {
                brand_ui.painter().rect_filled(
                    badge_rect,
                    CornerRadius::same(8),
                    Color32::from_rgb(233, 241, 254),
                );
                brand_ui.painter().rect_stroke(
                    badge_rect,
                    CornerRadius::same(8),
                    Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(59, 130, 246, 56)),
                    StrokeKind::Inside,
                );
                paint_icon(
                    brand_ui.painter(),
                    badge_rect.center(),
                    16.0,
                    PiliIcon::BrandCube,
                    palette.accent,
                );
            }
            UiThemeMode::Sakura => {
                brand_ui.painter().rect_filled(
                    badge_rect,
                    CornerRadius::same(8),
                    palette.accent_soft,
                );
                paint_icon(
                    brand_ui.painter(),
                    badge_rect.center(),
                    16.0,
                    PiliIcon::SakuraFlower,
                    palette.accent_rose,
                );
            }
        }
        brand_ui.label(
            RichText::new("Pili Translator")
                .font(font_bold(15.0))
                .color(palette.text_primary),
        );

        // 4 Clean Sidebar Navigation Rows
        let nav_rect = Rect::from_min_max(
            Pos2::new(sidebar_rect.left() + 10.0, sidebar_rect.top() + header_h + 12.0),
            Pos2::new(sidebar_rect.right() - 10.0, sidebar_rect.bottom() - 68.0),
        );
        let mut nav_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(nav_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        nav_ui.spacing_mut().item_spacing.y = 4.0;

        for tab in SettingsTab::all() {
            let active = self.active_tab == tab;
            if sidebar_nav_row(&mut nav_ui, tab.icon(), tab.title(), active, palette).clicked() {
                self.active_tab = tab;
            }
        }

        // Bottom Compact Live 3-Theme Strip
        let strip_rect = Rect::from_min_max(
            Pos2::new(sidebar_rect.left() + 14.0, sidebar_rect.bottom() - 58.0),
            Pos2::new(sidebar_rect.right() - 14.0, sidebar_rect.bottom() - 12.0),
        );
        let mut strip_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(strip_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );
        strip_ui.spacing_mut().item_spacing.y = 6.0;
        strip_ui.label(
            RichText::new("GIAO DIỆN")
                .font(font_bold(9.8))
                .color(palette.text_muted),
        );
        let current_mode = UiThemeMode::from_str_lossy(&self.draft.theme);
        strip_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 7.0;
            for mode in UiThemeMode::all() {
                let selected = current_mode == mode;
                let (dot_rect, resp) = ui.allocate_exact_size(Vec2::new(44.0, 22.0), Sense::click());
                let resp = resp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(mode.display_name());
                let (bg, dot, rim) = match mode {
                    UiThemeMode::Obsidian => (
                        Color32::from_rgb(24, 27, 34),
                        Color32::from_rgb(110, 231, 183),
                        Color32::from_rgb(54, 60, 74),
                    ),
                    UiThemeMode::Porcelain => (
                        Color32::from_rgb(248, 250, 254),
                        Color32::from_rgb(59, 130, 246),
                        Color32::from_rgba_unmultiplied(15, 23, 42, 34),
                    ),
                    UiThemeMode::Sakura => (
                        Color32::from_rgb(252, 238, 238),
                        Color32::from_rgb(226, 130, 150),
                        Color32::from_rgba_unmultiplied(196, 150, 156, 86),
                    ),
                };
                ui.painter()
                    .rect_filled(dot_rect, CornerRadius::same(11), bg);
                let stroke = if selected {
                    Stroke::new(1.8_f32, palette.accent)
                } else if resp.hovered() {
                    Stroke::new(1.2_f32, palette.border_focus)
                } else {
                    Stroke::new(0.9_f32, rim)
                };
                ui.painter()
                    .rect_stroke(dot_rect, CornerRadius::same(11), stroke, StrokeKind::Inside);
                // Miniature accent dot inside each quick theme pill
                ui.painter().circle_filled(
                    Pos2::new(dot_rect.left() + 11.0, dot_rect.center().y),
                    4.0,
                    dot,
                );
                let line_col = if mode == UiThemeMode::Obsidian {
                    Color32::from_rgb(156, 166, 184)
                } else {
                    Color32::from_rgba_unmultiplied(43, 32, 36, 110)
                };
                ui.painter().line_segment(
                    [
                        Pos2::new(dot_rect.left() + 19.0, dot_rect.center().y),
                        Pos2::new(dot_rect.right() - 8.0, dot_rect.center().y),
                    ],
                    Stroke::new(2.0_f32, line_col),
                );

                if resp.clicked() && !selected {
                    self.draft.theme = mode.as_str().to_string();
                    actions.push(SettingsAction::PreviewTheme(
                        self.draft.theme.clone(),
                        self.draft.glass_opacity,
                    ));
                }
            }
        });
    }

    fn render_right_header(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        // Left: Section Title + crisp subtitle
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.label(
                RichText::new(self.active_tab.title())
                    .font(font_bold(16.5))
                    .color(palette.text_primary),
            );
            ui.label(
                RichText::new(self.active_tab.subtitle())
                    .font(font_regular(11.2))
                    .color(palette.text_muted),
            );
        });

        // Right: Close icon + tightly shrink-wrapped Live Azure F0 Status Pill
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            if icon_button(ui, PiliIcon::Close, 26.0, 13.5, false, "Đóng (Esc)", palette).clicked()
            {
                self.open = false;
                actions.push(SettingsAction::Close);
            }

            let configured = self.azure_is_configured();
            let (dot_col, label) = match &self.azure_test_status {
                AzureTestStatus::Testing => (palette.warning, "Azure F0 · Đang thử"),
                AzureTestStatus::Error(_) => (palette.danger, "Azure F0 · Lỗi Key"),
                AzureTestStatus::Success(_) => (
                    palette.success,
                    if palette.mode == UiThemeMode::Obsidian {
                        "Azure F0 Connected"
                    } else {
                        "Azure F0 · Sẵn sàng"
                    },
                ),
                AzureTestStatus::Idle if configured => (
                    palette.success,
                    if palette.mode == UiThemeMode::Obsidian {
                        "Azure F0 Connected"
                    } else {
                        "Azure F0 · Sẵn sàng"
                    },
                ),
                AzureTestStatus::Idle => (palette.text_muted, "Azure F0 · Miễn phí"),
            };

            let pill_fill = match palette.mode {
                UiThemeMode::Obsidian => Color32::from_rgb(29, 33, 42),
                UiThemeMode::Porcelain => Color32::from_rgb(255, 255, 255),
                UiThemeMode::Sakura => Color32::from_rgb(255, 251, 249),
            };
            let badge_resp = Frame::NONE
                .fill(pill_fill)
                .stroke(Stroke::new(0.9_f32, palette.border))
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin::symmetric(10, 4))
                .show(ui, |ui| {
                    // Parent layout is right-to-left: adding label FIRST and dot SECOND
                    // keeps the pill tightly shrink-wrapped while displaying `[● Label]` LTR!
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            RichText::new(label)
                                .font(font_regular(11.6))
                                .color(palette.text_primary),
                        );
                        let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                        ui.painter().circle_filled(dot_r.center(), 3.4, dot_col);
                    });
                })
                .response
                .interact(Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text("Mở cấu hình Microsoft Azure Translator Free F0");

            if badge_resp.clicked() {
                self.active_tab = SettingsTab::EnginesAndOcr;
            }
        });
    }

    fn render_footer(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        let reset_btn = egui::Button::new(
            RichText::new("Khôi phục mặc định")
                .font(font_regular(12.2))
                .color(palette.text_secondary),
        )
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8));
        if ui
            .add(reset_btn)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            let preserved_key = self.draft.azure_translator_key.clone();
            let preserved_month = self.draft.azure_chars_month.clone();
            let preserved_used = self.draft.azure_chars_used;
            self.draft = AppConfig::default();
            self.draft.azure_translator_key = preserved_key;
            self.draft.azure_chars_month = preserved_month;
            self.draft.azure_chars_used = preserved_used;
            self.sync_preview_sprites();
            actions.push(SettingsAction::PreviewTheme(
                self.draft.theme.clone(),
                self.draft.glass_opacity,
            ));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if ui
                .add(primary_button(palette, "Lưu cài đặt"))
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.draft.clamp_glass_opacity();
                actions.push(SettingsAction::Save(self.draft.clone()));
                self.open = false;
            }

            let cancel_btn = egui::Button::new(
                RichText::new("Hủy")
                    .font(font_regular(12.6))
                    .color(palette.text_primary),
            )
            .fill(palette.btn_fill())
            .stroke(Stroke::new(0.9_f32, palette.border))
            .corner_radius(CornerRadius::same(10));
            if ui
                .add(cancel_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                self.open = false;
                actions.push(SettingsAction::Close);
            }
        });
    }

    // ------------------------------------------------------------------------
    // Tab 1: General ("Chung") — 3-Mode Theme Showcase + Language & Experience
    // ------------------------------------------------------------------------

    fn render_general_tab(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        settings_section_card(ui, palette, "Giao diện (3 chế độ)", |ui| {
            let current_mode = UiThemeMode::from_str_lossy(&self.draft.theme);
            let avail_w = ui.available_width();
            let gap = 10.0_f32;
            let card_w = ((avail_w - gap * 2.0) / 3.0).max(112.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for (mode, vibe) in [
                    (UiThemeMode::Obsidian, "Kính đen mờ"),
                    (UiThemeMode::Porcelain, "Sứ trắng mịn"),
                    (UiThemeMode::Sakura, "Hồng phấn ấm"),
                ] {
                    let selected = current_mode == mode;
                    if theme_showcase_card(ui, mode, vibe, selected, card_w, palette).clicked()
                        && !selected
                    {
                        self.draft.theme = mode.as_str().to_string();
                        actions.push(SettingsAction::PreviewTheme(
                            self.draft.theme.clone(),
                            self.draft.glass_opacity,
                        ));
                    }
                }
            });

            ui.add_space(10.0);
            paint_hairline_divider(ui, palette);
            ui.add_space(6.0);

            // Live Glass Opacity Slider
            let mut op_val = self
                .draft
                .glass_opacity
                .clamp(MIN_GLASS_OPACITY, MAX_GLASS_OPACITY);
            let op_pct = (op_val * 100.0).round() as u32;
            let slider_changed = slider_setting_row(
                ui,
                "Độ mờ nền kính",
                &format!("{op_pct}%"),
                &mut op_val,
                MIN_GLASS_OPACITY..=MAX_GLASS_OPACITY,
                palette,
            );
            if slider_changed {
                self.draft.glass_opacity = op_val;
                actions.push(SettingsAction::PreviewTheme(
                    self.draft.theme.clone(),
                    self.draft.glass_opacity,
                ));
            }
        });

        ui.add_space(10.0);

        settings_section_card(ui, palette, "Ngôn ngữ & Trải nghiệm dịch", |ui| {
            // Primary language row
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Ngôn ngữ chính (đích mặc định)")
                        .font(font_regular(13.0))
                        .color(palette.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ComboBox::from_id_salt("pili_cfg_primary_lang")
                        .width(184.0)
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
                });
            });

            paint_hairline_divider(ui, palette);

            // Secondary language row
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Ngôn ngữ phụ (dịch ngược)")
                        .font(font_regular(13.0))
                        .color(palette.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ComboBox::from_id_salt("pili_cfg_secondary_lang")
                        .width(184.0)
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
                });
            });

            paint_hairline_divider(ui, palette);
            toggle_setting_row(
                ui,
                "Tự động dịch hai chiều (Anh ↔ Việt)",
                Some("Tự đảo chiều sang tiếng Anh khi phát hiện nguồn tiếng Việt"),
                &mut self.draft.auto_bidirectional,
                palette,
            );

            paint_hairline_divider(ui, palette);
            toggle_setting_row(
                ui,
                "Tự động dịch khi copy đúp (Ctrl+C+C)",
                Some("Chỉ dịch văn bản, bỏ qua ảnh chụp Win+Shift+S"),
                &mut self.draft.enable_double_copy_translate,
                palette,
            );

            paint_hairline_divider(ui, palette);
            toggle_setting_row(
                ui,
                "Đọc phát âm tự động (TTS)",
                Some("Bật nút nghe phát âm tiếng Anh & tiếng Việt"),
                &mut self.draft.tts_enabled,
                palette,
            );

            paint_hairline_divider(ui, palette);
            toggle_setting_row(
                ui,
                "Nhắc uống nước & nghỉ mắt định kỳ",
                None,
                &mut self.draft.enable_break_reminder,
                palette,
            );

            if self.draft.enable_break_reminder {
                ui.add_space(4.0);
                let mut mins = self.draft.break_reminder_minutes as f32;
                if slider_setting_row(
                    ui,
                    "Chu kỳ nhắc nghỉ",
                    &format!("{} phút", self.draft.break_reminder_minutes),
                    &mut mins,
                    15.0..=120.0,
                    palette,
                ) {
                    self.draft.break_reminder_minutes = mins.round().clamp(15.0, 120.0) as u32;
                }
            }
        });
    }

    // ------------------------------------------------------------------------
    // Tab 2: Engines & Azure F0 ("Dịch & Azure F0")
    // ------------------------------------------------------------------------

    fn render_engines_tab(
        &mut self,
        ui: &mut Ui,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        // 1. Highlighted Microsoft Azure Translator Free F0 card with live quota bar
        let azure_fill = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgba_unmultiplied(30, 44, 68, 120),
            UiThemeMode::Porcelain => Color32::from_rgb(245, 250, 255),
            UiThemeMode::Sakura => Color32::from_rgb(252, 247, 249),
        };
        let azure_rim = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgba_unmultiplied(96, 165, 250, 76),
            UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(59, 130, 246, 72),
            UiThemeMode::Sakura => palette.border,
        };
        Frame::NONE
            .fill(azure_fill)
            .stroke(Stroke::new(1.0_f32, azure_rim))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());

                ui.horizontal(|ui| {
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    let dot_col = if self.azure_is_configured() {
                        palette.success
                    } else {
                        palette.azure_blue
                    };
                    ui.painter().circle_filled(dot_r.center(), 3.8, dot_col);
                    ui.label(
                        RichText::new("Microsoft Azure Translator F0")
                            .font(font_bold(14.2))
                            .color(palette.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        pill_badge(
                            ui,
                            "MIỄN PHÍ · 2M ký tự/tháng",
                            palette.azure_bg_soft,
                            palette.azure_fg,
                        );
                    });
                });

                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(
                            "Gói Free F0 trên Azure Portal tặng 2.000.000 ký tự/tháng miễn phí. Dán Key bên dưới (hoặc đặt biến môi trường AZURE_TRANSLATOR_KEY).",
                        )
                        .font(font_regular(11.8))
                        .color(palette.text_secondary),
                    )
                    .wrap(),
                );

                // Monthly Quota Meter inside Azure card
                ui.add_space(8.0);
                render_quota_meter_bar(ui, self.draft.azure_chars_used, palette);

                ui.add_space(10.0);
                paint_hairline_divider(ui, palette);
                ui.add_space(8.0);

                // Key Row
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(112.0, 24.0),
                        Label::new(
                            RichText::new("Azure API Key")
                                .font(font_bold(12.4))
                                .color(palette.text_primary),
                        ),
                    );
                    let input_w = (ui.available_width() - 34.0).max(160.0);
                    ui.add(
                        TextEdit::singleline(&mut self.draft.azure_translator_key)
                            .password(!self.show_azure_key)
                            .hint_text("Dán Key 1 / Key 2 từ Azure Portal...")
                            .desired_width(input_w),
                    );
                    let eye_icon = if self.show_azure_key {
                        PiliIcon::EyeOff
                    } else {
                        PiliIcon::Eye
                    };
                    let eye_tip = if self.show_azure_key {
                        "Ẩn API Key"
                    } else {
                        "Hiện API Key"
                    };
                    if icon_button(ui, eye_icon, 26.0, 15.0, self.show_azure_key, eye_tip, palette)
                        .clicked()
                    {
                        self.show_azure_key = !self.show_azure_key;
                    }
                });

                ui.add_space(6.0);

                // Region Row
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(112.0, 24.0),
                        Label::new(
                            RichText::new("Khu vực (Region)")
                                .font(font_bold(12.4))
                                .color(palette.text_primary),
                        ),
                    );
                    if self.draft.azure_translator_region.trim().is_empty() {
                        self.draft.azure_translator_region = DEFAULT_AZURE_REGION.to_string();
                    }
                    ComboBox::from_id_salt("pili_azure_region_combo")
                        .width(178.0)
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
                            .font(font_regular(11.3))
                            .color(palette.text_muted),
                    );
                });

                ui.add_space(6.0);

                // Endpoint Row
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(112.0, 24.0),
                        Label::new(
                            RichText::new("Endpoint")
                                .font(font_bold(12.4))
                                .color(palette.text_primary),
                        ),
                    );
                    let w = ui.available_width().max(180.0);
                    ui.add(
                        TextEdit::singleline(&mut self.draft.azure_translator_endpoint)
                            .hint_text(DEFAULT_AZURE_ENDPOINT)
                            .desired_width(w),
                    );
                });

                ui.add_space(10.0);

                // Test Connection Button + Live Status Pill
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let is_testing = matches!(self.azure_test_status, AzureTestStatus::Testing);
                    if ui
                        .add_enabled(!is_testing, azure_button(palette, "Test kết nối Azure"))
                        .on_hover_cursor(CursorIcon::PointingHand)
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
                            if self.azure_is_configured() {
                                pill_badge(
                                    ui,
                                    "Sẵn sàng ưu tiên Azure F0",
                                    palette.success_soft,
                                    palette.success,
                                );
                            } else {
                                ui.label(
                                    RichText::new("Chưa cài Key · Tự dùng các engine miễn phí")
                                        .font(font_regular(11.6))
                                        .color(palette.text_muted),
                                );
                            }
                        }
                        AzureTestStatus::Testing => {
                            ui.spinner();
                            pill_badge(
                                ui,
                                "Đang kiểm tra kết nối...",
                                palette.warning_soft,
                                palette.warning,
                            );
                        }
                        AzureTestStatus::Success(msg) => {
                            pill_badge(ui, msg, palette.success_soft, palette.success);
                        }
                        AzureTestStatus::Error(err) => {
                            pill_badge(ui, err, palette.danger_soft, palette.danger);
                        }
                    }
                });
            });

        ui.add_space(10.0);

        // 2. Free Fallback Chain & Optional Local Ollama AI
        settings_section_card(ui, palette, "Chuỗi dự phòng miễn phí & Ollama AI", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for (idx, eng) in self.draft.translation_engines.iter().enumerate() {
                    if idx > 0 {
                        ui.label(
                            RichText::new("→")
                                .font(font_regular(12.0))
                                .color(palette.text_muted),
                        );
                    }
                    let (bg, fg, lbl) = palette.engine_badge(eng, false);
                    pill_badge(ui, &lbl, bg, fg);
                }
            });

            ui.add_space(8.0);
            paint_hairline_divider(ui, palette);
            ui.add_space(4.0);

            toggle_setting_row(
                ui,
                "Dịch offline bằng Ollama AI cục bộ",
                Some("Tự chạy mô hình ngôn ngữ nội bộ trên máy khi không có mạng"),
                &mut self.draft.ollama_enabled,
                palette,
            );

            if self.draft.ollama_enabled {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(84.0, 22.0),
                        Label::new(
                            RichText::new("Ollama URL")
                                .font(font_regular(12.2))
                                .color(palette.text_secondary),
                        ),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.draft.ollama_url).desired_width(210.0),
                    );
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.add_sized(
                        Vec2::new(84.0, 22.0),
                        Label::new(
                            RichText::new("Model")
                                .font(font_regular(12.2))
                                .color(palette.text_secondary),
                        ),
                    );
                    ui.add(
                        TextEdit::singleline(&mut self.draft.ollama_model).desired_width(210.0),
                    );
                });
            }
        });

        ui.add_space(10.0);

        // 3. OCR Settings
        settings_section_card(ui, palette, "Nhận dạng chữ trên ảnh (OCR)", |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Engine OCR")
                        .font(font_regular(13.0))
                        .color(palette.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let current_ocr_label = OCR_ENGINES
                        .iter()
                        .find(|(id, _)| *id == self.draft.ocr_engine)
                        .map(|(_, l)| *l)
                        .unwrap_or("Tự động");
                    ComboBox::from_id_salt("pili_ocr_engine_combo")
                        .width(264.0)
                        .selected_text(current_ocr_label)
                        .show_ui(ui, |ui| {
                            for &(id, label) in OCR_ENGINES {
                                ui.selectable_value(
                                    &mut self.draft.ocr_engine,
                                    id.to_string(),
                                    label,
                                );
                            }
                        });
                });
            });

            ui.add_space(6.0);
            paint_hairline_divider(ui, palette);
            ui.add_space(6.0);

            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                ui.label(
                    RichText::new("Ngôn ngữ quét:")
                        .font(font_regular(12.4))
                        .color(palette.text_secondary),
                );
                for &(code, label) in OCR_LANG_CHOICES {
                    let active = self.draft.ocr_langs.iter().any(|l| l == code);
                    if tonal_filter_chip(ui, label, active, palette).clicked() {
                        if active {
                            if self.draft.ocr_langs.len() > 1 {
                                self.draft.ocr_langs.retain(|l| l != code);
                            }
                        } else {
                            self.draft.ocr_langs.push(code.to_string());
                        }
                    }
                }
            });
        });
    }

    // ------------------------------------------------------------------------
    // Tab 3: Avatar & Pet — Matches concept_a_settings_gallery & concept_b_settings_gallery
    // ------------------------------------------------------------------------

    fn render_pet_tab(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        palette: &ThemePalette,
        actions: &mut Vec<SettingsAction>,
    ) {
        self.sync_preview_sprites();
        self.ensure_wlop_gallery_textures(ctx);

        // Advance live sprite animation cleanly for the companion preview strip below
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

        // Control vertical spacing explicitly so default egui item_spacing.y (7px) doesn't bloat cards
        ui.spacing_mut().item_spacing.y = 4.0;

        // 1. BỘ SƯU TẬP AVATAR (Circular WLOP 1..8 portraits + Dashed '+' custom slot)
        let avatar_title = if palette.mode == UiThemeMode::Obsidian {
            "BỘ SƯU TẬP AVATAR"
        } else {
            "Bộ sưu tập Avatar"
        };
        settings_pet_section(ui, palette, avatar_title, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let gallery = self.wlop_gallery_textures.clone();
            let mut chosen_skin: Option<String> = None;
            let mut open_custom_clicked = false;

            let circle_d = 40.0_f32;
            let slot_size = Vec2::splat(circle_d + 4.0);
            let avail_w = ui.available_width();
            let per_row = 5usize;
            let col_gap = ((avail_w - slot_size.x * per_row as f32) / (per_row - 1) as f32)
                .clamp(10.0, 32.0);

            // Row 1: WLOP 1..5
            let row1_end = gallery.len().min(per_row);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = col_gap;
                for (id, label, tex) in &gallery[..row1_end] {
                    let selected = self.draft.pet_skin == *id;
                    if paint_avatar_circle_slot(ui, tex, label, selected, circle_d, palette)
                        .clicked()
                    {
                        chosen_skin = Some(id.clone());
                    }
                }
            });

            ui.add_space(2.0);

            // Row 2: WLOP 6..8 + Dashed '+' custom PNG/GIF circle
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = col_gap;
                if gallery.len() > row1_end {
                    for (id, label, tex) in &gallery[row1_end..] {
                        let selected = self.draft.pet_skin == *id;
                        if paint_avatar_circle_slot(ui, tex, label, selected, circle_d, palette)
                            .clicked()
                        {
                            chosen_skin = Some(id.clone());
                        }
                    }
                }

                let custom_selected = self.draft.pet_skin == "custom";
                if paint_dashed_plus_avatar_slot(ui, custom_selected, circle_d, palette).clicked() {
                    chosen_skin = Some("custom".to_string());
                    open_custom_clicked = true;
                }
            });

            if let Some(new_id) = chosen_skin {
                self.draft.pet_skin = new_id;
                if open_custom_clicked {
                    self.show_custom_skin_panel = true;
                    self.show_advanced_pet = true;
                }
                self.sync_preview_sprites();
            }

            if self.show_custom_skin_panel {
                paint_compact_hairline(ui, palette);

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 5.0);
                    for (id, label) in [
                        ("mochi_cat", "Mochi Cat"),
                        ("shiba_pup", "Shiba Pup"),
                        ("pixel_slime", "Pixel Slime"),
                        ("custom", "Shimeji PNG/GIF"),
                    ] {
                        let active = self.draft.pet_skin == id;
                        if tonal_filter_chip(ui, label, active, palette).clicked() {
                            self.draft.pet_skin = id.to_string();
                            self.sync_preview_sprites();
                        }
                    }
                });

                if self.draft.pet_skin == "custom"
                    && ui
                        .add(
                            TextEdit::singleline(&mut self.draft.custom_skin_dir)
                                .hint_text("Thư mục Shimeji (idle.gif / walk.png)...")
                                .desired_width(ui.available_width()),
                        )
                        .changed()
                {
                    self.sync_preview_sprites();
                }
            }
        });

        ui.add_space(3.0);

        // 2. HIỂN THỊ & TƯƠNG TÁC (Clean single-line sliders & toggles matching Concept A & B!)
        let display_title = if palette.mode == UiThemeMode::Obsidian {
            ""
        } else {
            "Hiển thị & Tương tác"
        };
        settings_pet_section(ui, palette, display_title, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            // Slider 1: Pet display size
            let mut size_f = (self.draft.pet_size as f32).clamp(48.0, 128.0);
            if slider_setting_row(
                ui,
                "Kích thước hiển thị",
                &format!("{} px", self.draft.pet_size),
                &mut size_f,
                48.0..=128.0,
                palette,
            ) {
                self.draft.pet_size = size_f.round().clamp(48.0, 128.0) as u32;
            }

            paint_compact_hairline(ui, palette);

            // Slider 2: Frosted glass opacity (live preview!)
            let mut opacity_f = self
                .draft
                .glass_opacity
                .clamp(MIN_GLASS_OPACITY, MAX_GLASS_OPACITY);
            let opacity_pct = (opacity_f * 100.0).round() as u32;
            if slider_setting_row(
                ui,
                "Độ mờ nền kính",
                &format!("{opacity_pct}%"),
                &mut opacity_f,
                MIN_GLASS_OPACITY..=MAX_GLASS_OPACITY,
                palette,
            ) {
                self.draft.glass_opacity = opacity_f;
                actions.push(SettingsAction::PreviewTheme(
                    self.draft.theme.clone(),
                    self.draft.glass_opacity,
                ));
            }

            paint_compact_hairline(ui, palette);

            // Toggle 1: Double-copy auto translate (single-line, detail in tooltip)
            compact_toggle_row(
                ui,
                "Tự động dịch khi copy đúp (Ctrl+C+C)",
                "Dịch tức thì đoạn chữ vừa copy hai lần liên tiếp",
                &mut self.draft.enable_double_copy_translate,
                palette,
            );

            paint_compact_hairline(ui, palette);

            // Toggle 2: Ghost mode (single-line, detail in tooltip)
            compact_toggle_row(
                ui,
                "Chế độ bóng ma (Ghost Mode)",
                "Làm mờ nhẹ avatar để tập trung đọc hoặc chơi game",
                &mut self.draft.ghost_mode,
                palette,
            );
        });

        ui.add_space(3.0);

        // 3. Compact Azure Translator F0 Quota Card (visible 100% above the fold!)
        let configured = self.azure_is_configured();
        subcard_frame(palette)
            .inner_margin(Margin::symmetric(14, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal(|ui| {
                    let (dot_r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_filled(
                        dot_r.center(),
                        3.8,
                        if configured {
                            palette.success
                        } else {
                            palette.text_muted
                        },
                    );
                    ui.label(
                        RichText::new("Azure Translator F0")
                            .font(font_bold(12.8))
                            .color(palette.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if configured {
                            pill_badge(ui, "Đang hoạt động", palette.success_soft, palette.success);
                        } else if tonal_action_pill(
                            ui,
                            "Cài Key miễn phí →",
                            palette.azure_bg_soft,
                            palette.azure_fg,
                        )
                        .clicked()
                        {
                            self.active_tab = SettingsTab::EnginesAndOcr;
                        }
                    });
                });

                render_quota_meter_bar(ui, self.draft.azure_chars_used, palette);
            });

        // 4. Clean 1-click expandable Advanced Companion Behavior + Live Animated Pet Preview
        let adv_label = if self.show_advanced_pet {
            "Tùy chỉnh nâng cao & Xem trước Chibi ▴"
        } else {
            "Tùy chỉnh nâng cao & Xem trước Chibi ▾"
        };
        let adv_resp = ui
            .add(
                Label::new(
                    RichText::new(adv_label)
                        .font(font_regular(11.3))
                        .color(palette.text_muted),
                )
                .sense(Sense::click()),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if adv_resp.clicked() {
            self.show_advanced_pet = !self.show_advanced_pet;
        }

        if self.show_advanced_pet {
            ui.add_space(4.0);
            settings_section_card(ui, palette, "Hành vi & Xem trước nhân vật", |ui| {
                toggle_setting_row(
                    ui,
                    "Hiện nhanh lớp phủ dịch đè (In-place)",
                    Some("Tự động đặt bản dịch ngay trên vùng vừa khoanh"),
                    &mut self.draft.show_inplace_overlay,
                    palette,
                );
                paint_hairline_divider(ui, palette);
                toggle_setting_row(
                    ui,
                    "Trọng lực về thanh taskbar",
                    Some("Tắt để kéo thả Avatar tự do tại mọi góc màn hình"),
                    &mut self.draft.pet_gravity,
                    palette,
                );
                paint_hairline_divider(ui, palette);
                toggle_setting_row(
                    ui,
                    "Tự đi dạo dọc thanh taskbar",
                    None,
                    &mut self.draft.pet_wander,
                    palette,
                );

                if self.draft.ghost_mode {
                    paint_hairline_divider(ui, palette);
                    let mut ghost_op = self.draft.ghost_opacity.clamp(0.15, 0.85);
                    let g_pct = (ghost_op * 100.0).round() as u32;
                    if slider_setting_row(
                        ui,
                        "Độ mờ Ghost Mode",
                        &format!("{g_pct}%"),
                        &mut ghost_op,
                        0.15..=0.85,
                        palette,
                    ) {
                        self.draft.ghost_opacity = ghost_op;
                    }
                }

                paint_hairline_divider(ui, palette);
                ui.add_space(4.0);

                // Chibi skins selector + Live animated sprite preview
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;

                    // Mini live animated companion portrait
                    let tex = self.preview_texture_handle(ctx);
                    let (p_rect, _) = ui.allocate_exact_size(Vec2::splat(64.0), Sense::hover());
                    ui.painter()
                        .circle_filled(p_rect.center(), 31.0, palette.segmented_track);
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
                    let img_rect = Rect::from_center_size(p_rect.center(), Vec2::splat(58.0));
                    Image::new(&tex).tint(tint).paint_at(ui, img_rect);

                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        let skin_caption = SpriteManager::wlop_skin_label(&self.draft.pet_skin)
                            .map(|t| format!("WLOP · {t}"))
                            .unwrap_or_else(|| format!("Skin · {}", self.draft.pet_skin));
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(skin_caption)
                                    .font(font_bold(12.6))
                                    .color(palette.text_primary),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "· {}",
                                    pet_state_label_vi(self.preview_state)
                                ))
                                .font(font_regular(11.6))
                                .color(palette.text_muted),
                            );
                        });

                        // Chibi skin chips
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                            for (id, label) in [
                                ("mochi_cat", "Mochi Cat"),
                                ("shiba_pup", "Shiba Pup"),
                                ("pixel_slime", "Pixel Slime"),
                            ] {
                                let active = self.draft.pet_skin == id;
                                if tonal_filter_chip(ui, label, active, palette).clicked() {
                                    self.draft.pet_skin = id.to_string();
                                    self.sync_preview_sprites();
                                }
                            }
                        });

                        // Compact state preview chips
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                            for &st in PetState::all() {
                                let active = self.preview_state == st;
                                if tonal_filter_chip(ui, pet_state_short_vi(st), active, palette)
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
        }
    }

    // ------------------------------------------------------------------------
    // Tab 4: Hotkeys ("Phím tắt")
    // ------------------------------------------------------------------------

    fn render_hotkeys_tab(&mut self, ui: &mut Ui, palette: &ThemePalette) {
        settings_section_card(ui, palette, "Phím tắt toàn cục", |ui| {
            hotkey_setting_row(
                ui,
                "Khoanh vùng dịch (Snip)",
                "Kéo khung chụp & dịch tức thì màn hình",
                &mut self.draft.hotkey_snip,
                palette,
            );
            paint_hairline_divider(ui, palette);
            hotkey_setting_row(
                ui,
                "Tra từ & Dịch nhanh (Việt ↔ Anh)",
                "Mở hộp tra từ điển Spotlight mọi lúc",
                &mut self.draft.hotkey_quick_input,
                palette,
            );
            paint_hairline_divider(ui, palette);
            hotkey_setting_row(
                ui,
                "Dịch Clipboard (Chữ & Ảnh)",
                "Dịch ngay nội dung đang lưu trong bộ nhớ tạm",
                &mut self.draft.hotkey_clipboard,
                palette,
            );
            paint_hairline_divider(ui, palette);
            hotkey_setting_row(
                ui,
                "Bật / tắt khung phụ đề Live",
                "Quét & dịch trực tiếp vùng video, game, slide",
                &mut self.draft.hotkey_live_box,
                palette,
            );
            paint_hairline_divider(ui, palette);
            hotkey_setting_row(
                ui,
                "Chế độ bóng ma (Ghost Mode)",
                "Ẩn nhẹ trợ lý nổi khi cần tập trung cao độ",
                &mut self.draft.hotkey_ghost,
                palette,
            );
        });

        ui.add_space(10.0);

        settings_section_card(ui, palette, "Khung phụ đề trực tiếp (Live Box)", |ui| {
            let mut interval_f = (self.draft.live_box_interval_ms as f32).clamp(300.0, 3000.0);
            if slider_setting_row(
                ui,
                "Chu kỳ quét OCR tự động",
                &format!("{} ms", self.draft.live_box_interval_ms),
                &mut interval_f,
                300.0..=3000.0,
                palette,
            ) {
                self.draft.live_box_interval_ms =
                    ((interval_f / 50.0).round() * 50.0).clamp(300.0, 3000.0) as u64;
            }
        });
    }

    fn ensure_wlop_gallery_textures(&mut self, ctx: &Context) {
        if self.wlop_gallery_textures.len() == WLOP_AVATARS.len() {
            return;
        }
        self.wlop_gallery_textures.clear();
        for &(id, label, _) in WLOP_AVATARS {
            if let Some(img) = SpriteManager::render_wlop_thumbnail(id, 112) {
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
                SpriteManager::new(&self.draft.pet_skin, &self.draft.custom_skin_dir, 112);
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

// ============================================================================
// 2. History & Vocabulary Notebook Dialog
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

        let outer_rect = ui.available_rect_before_wrap();
        let card_rect = outer_rect.shrink(DIALOG_SHADOW_PAD);
        if card_rect.width() < 240.0 || card_rect.height() < 180.0 {
            return actions;
        }
        ui.allocate_rect(outer_rect, Sense::hover());

        ui.painter()
            .add(liquid_glass_surface_shape(card_rect, 18.0, palette, 1.0, false));

        let inner_rect = card_rect.shrink2(Vec2::new(20.0, 16.0));
        let mut card_ui = ui.new_child(
            UiBuilder::new()
                .max_rect(inner_rect)
                .layout(Layout::top_down(Align::LEFT)),
        );

        // 1. Header Row
        card_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let (ico_r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            paint_icon(
                ui.painter(),
                ico_r.center(),
                17.0,
                PiliIcon::History,
                palette.accent,
            );
            ui.label(
                RichText::new("Lịch sử & Sổ từ vựng")
                    .font(font_bold(17.0))
                    .color(palette.text_primary),
            );
            pill_badge(
                ui,
                &format!("{} mục", filtered.len()),
                palette.tag_bg,
                palette.tag_fg,
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(ui, PiliIcon::Close, 28.0, 14.0, false, "Đóng (Esc)", palette)
                    .clicked()
                {
                    self.open = false;
                    actions.push(HistoryAction::Close);
                }
            });
        });

        card_ui.add_space(10.0);

        // 2. Clean Search Bar + Segmented All/Favorites Filter
        card_ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let search_w = (ui.available_width() - 178.0).max(180.0);
            let search_bg = match palette.mode {
                UiThemeMode::Obsidian => Color32::from_rgb(28, 32, 40),
                UiThemeMode::Porcelain => Color32::from_rgb(255, 255, 255),
                UiThemeMode::Sakura => Color32::from_rgb(255, 253, 252),
            };
            Frame::NONE
                .fill(search_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_width((search_w - 22.0).max(120.0));
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        let (sr, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                        paint_icon(
                            ui.painter(),
                            sr.center(),
                            14.5,
                            PiliIcon::Search,
                            palette.icon_idle,
                        );
                        let text_w = (ui.available_width() - 22.0).max(80.0);
                        ui.add(
                            TextEdit::singleline(&mut self.search_query)
                                .frame(false)
                                .font(font_regular(13.2))
                                .text_color(palette.text_primary)
                                .hint_text(
                                    RichText::new("Tìm từ gốc, bản dịch, phiên âm IPA...")
                                        .font(font_regular(12.8))
                                        .color(palette.text_muted),
                                )
                                .desired_width(text_w),
                        );
                        if !self.search_query.is_empty()
                            && icon_button(
                                ui,
                                PiliIcon::Close,
                                20.0,
                                11.0,
                                false,
                                "Xóa từ khóa tìm kiếm",
                                palette,
                            )
                            .clicked()
                        {
                            self.search_query.clear();
                        }
                    });
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let mut tab_idx = usize::from(self.favorites_only);
                if segmented_control(ui, &mut tab_idx, &["Tất cả", "Yêu thích"], palette) {
                    self.favorites_only = tab_idx == 1;
                }
            });
        });

        card_ui.add_space(8.0);

        // 3. Quiet Export & Cleanup Bar
        card_ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(7.0, 5.0);
            if tonal_action_pill(ui, "Xuất CSV", palette.tag_bg, palette.tag_fg)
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

            if tonal_action_pill(ui, "Xuất Anki TSV", palette.tag_bg, palette.tag_fg)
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

            if tonal_action_pill(ui, "Xóa lịch sử thường", palette.danger_soft, palette.danger)
                .on_hover_text("Xóa các mục chưa gắn sao, giữ nguyên Sổ từ yêu thích")
                .clicked()
            {
                actions.push(HistoryAction::ClearNonFavorites);
            }

            if let Some(msg) = &self.status_message {
                pill_badge(ui, msg, palette.success_soft, palette.success);
            }
        });

        card_ui.add_space(8.0);
        paint_hairline_divider(&mut card_ui, palette);
        card_ui.add_space(6.0);

        // 4. Scrollable Crisp 2-Line History Entries
        let list_max_h = (card_ui.available_height() - 2.0).max(160.0);
        let is_sakura = palette.mode == UiThemeMode::Sakura;
        ScrollArea::vertical()
            .id_salt("pili_history_items_scroll")
            .max_height(list_max_h)
            .auto_shrink([false, false])
            .show(&mut card_ui, |ui| {
                Frame::NONE
                    .inner_margin(Margin {
                        left: 0,
                        right: 10,
                        top: 0,
                        bottom: 4,
                    })
                    .show(ui, |ui| {
                        if filtered.is_empty() {
                            ui.add_space(32.0);
                            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                                let empty_msg = if self.favorites_only {
                                    "Chưa có từ yêu thích nào. Nhấn lưu trên thẻ kết quả để giữ vào Sổ từ!"
                                } else if !self.search_query.trim().is_empty() {
                                    "Không tìm thấy kết quả phù hợp với từ khóa của bạn."
                                } else {
                                    "Chưa có lịch sử dịch nào. Nhấn Alt+Q để khoanh vùng dịch ngay!"
                                };
                                ui.label(
                                    RichText::new(empty_msg)
                                        .font(font_regular(13.2))
                                        .color(palette.text_muted),
                                );
                            });
                            ui.add_space(32.0);
                            return;
                        }

                        for item in filtered {
                            subcard_frame(palette)
                                .inner_margin(Margin::symmetric(12, 9))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());

                                    // Top meta row: lang pill + engine pill + IPA + time + unboxed vector icons
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let pair = format!(
                                            "{} → {}",
                                            short_lang_tag(&item.source_lang),
                                            short_lang_tag(&item.target_lang)
                                        );
                                        pill_badge(ui, &pair, palette.tag_bg, palette.tag_fg);

                                        let (ebg, efg, elbl) =
                                            palette.engine_badge(&item.engine, false);
                                        pill_badge(ui, &elbl, ebg, efg);

                                        if !item.phonetic.trim().is_empty() {
                                            ui.label(
                                                RichText::new(&item.phonetic)
                                                    .font(font_regular(12.2))
                                                    .color(palette.accent_mint),
                                            );
                                        }

                                        if !item.created_at.trim().is_empty() {
                                            ui.label(
                                                RichText::new(&item.created_at)
                                                    .font(font_regular(11.0))
                                                    .color(palette.text_muted),
                                            );
                                        }

                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing.x = 2.0;
                                            if let Some(id) = item.id {
                                                if icon_button(
                                                    ui,
                                                    PiliIcon::Trash,
                                                    26.0,
                                                    14.0,
                                                    false,
                                                    "Xóa mục này",
                                                    palette,
                                                )
                                                .clicked()
                                                {
                                                    actions.push(HistoryAction::Delete(id));
                                                }
                                            }

                                            if icon_button(
                                                ui,
                                                PiliIcon::Swap,
                                                26.0,
                                                14.0,
                                                false,
                                                "Dịch lại văn bản này",
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                actions.push(HistoryAction::Retranslate(
                                                    item.source_text.clone(),
                                                ));
                                            }

                                            if icon_button(
                                                ui,
                                                PiliIcon::Copy,
                                                26.0,
                                                14.0,
                                                false,
                                                "Chép bản dịch",
                                                palette,
                                            )
                                            .clicked()
                                            {
                                                actions.push(HistoryAction::Copy(
                                                    item.translated_text.clone(),
                                                ));
                                            }

                                            if let Some(id) = item.id {
                                                let fav_icon = if is_sakura {
                                                    if item.favorite {
                                                        PiliIcon::HeartFilled
                                                    } else {
                                                        PiliIcon::Heart
                                                    }
                                                } else if item.favorite {
                                                    PiliIcon::StarFilled
                                                } else {
                                                    PiliIcon::Star
                                                };
                                                let active_col = if is_sakura {
                                                    palette.accent_rose
                                                } else {
                                                    palette.gold
                                                };
                                                if tinted_icon_button(
                                                    ui,
                                                    fav_icon,
                                                    26.0,
                                                    14.5,
                                                    item.favorite,
                                                    Some(active_col),
                                                    "Đánh dấu yêu thích",
                                                    palette,
                                                )
                                                .clicked()
                                                {
                                                    actions
                                                        .push(HistoryAction::ToggleFavorite(id));
                                                }
                                            }
                                        });
                                    });

                                    ui.add_space(5.0);
                                    // Line 1: Crisp bold translated text
                                    ui.add(
                                        Label::new(
                                            RichText::new(&item.translated_text)
                                                .font(font_bold(14.5))
                                                .color(palette.text_primary),
                                        )
                                        .selectable(true)
                                        .wrap(),
                                    );
                                    ui.add_space(2.0);
                                    // Line 2: Calm source text
                                    ui.add(
                                        Label::new(
                                            RichText::new(&item.source_text)
                                                .font(font_regular(12.4))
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

        actions
    }
}

// ============================================================================
// 3. Interactive Spotlight / Craft / Atelier Quick Lookup (`Tra từ & Dịch nhanh`)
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

/// Interactive floating sheet for looking up Vietnamese → English (and English → Vietnamese / Auto)
/// words or multi-line sentences with instant inline results, IPA, TTS pronunciation, synonym tags,
/// and editorial dictionary entries across all 3 flagship themes.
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

    /// Renders the Spotlight / Craft / Atelier Quick Lookup floating sheet and emits [`QuickInputAction`]s.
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

        // Plain Enter or Ctrl/Cmd+Enter submits immediately without inserting a stray newline;
        // Shift+Enter MUST pass through untouched to TextEdit::multiline to insert a real newline!
        let enter_submit = ctx.input_mut(|i| {
            let shift_only_enter = i.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::Key {
                        key: Key::Enter,
                        pressed: true,
                        modifiers,
                        ..
                    } if modifiers.shift && !modifiers.ctrl && !modifiers.command && !modifiers.alt
                )
            });
            if shift_only_enter || (i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.command) {
                false
            } else {
                i.consume_key(Modifiers::NONE, Key::Enter)
                    || i.consume_key(Modifiers::COMMAND, Key::Enter)
                    || i.consume_key(Modifiers::CTRL, Key::Enter)
            }
        });

        let mut retranslate_requested = false;
        let mut submit_clicked = false;
        let bg_slot = ui.painter().add(Shape::Noop);
        let pad = DIALOG_SHADOW_PAD.round() as i8;

        let card_resp = Frame::NONE
            .outer_margin(Margin::same(pad))
            .inner_margin(Margin {
                left: 0,
                right: 0,
                top: 0,
                bottom: 0,
            })
            .show(ui, |ui| {
                let target_w = ui.available_width().clamp(440.0, 560.0);
                ui.set_width(target_w);

                let mode = palette.mode;

                // ------------------------------------------------------------
                // 1. Theme-Faithful Top Bar
                // ------------------------------------------------------------
                match mode {
                    UiThemeMode::Obsidian => {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 20,
                                right: 16,
                                top: 14,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    if self.render_mode_segmented(ui, palette) {
                                        retranslate_requested = true;
                                    }
                                    if icon_button(
                                        ui,
                                        PiliIcon::Swap,
                                        28.0,
                                        15.5,
                                        false,
                                        "Đảo chiều ngôn ngữ",
                                        palette,
                                    )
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
                                    let more_btn = egui::Button::new(
                                        RichText::new(more_lbl)
                                            .font(font_regular(11.8))
                                            .color(if self.show_more_langs {
                                                palette.text_primary
                                            } else {
                                                palette.text_muted
                                            }),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE);
                                    if ui
                                        .add(more_btn)
                                        .on_hover_cursor(CursorIcon::PointingHand)
                                        .on_hover_text("Chọn thêm tiếng Nhật, Hàn, Trung, Pháp, Đức...")
                                        .clicked()
                                    {
                                        self.show_more_langs = !self.show_more_langs;
                                    }

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(
                                            ui,
                                            PiliIcon::Close,
                                            28.0,
                                            14.0,
                                            false,
                                            "Đóng (Esc)",
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            self.open = false;
                                            actions.push(QuickInputAction::Close);
                                        }
                                    });
                                });
                            });
                        paint_full_bleed_divider(ui, palette);
                    }
                    UiThemeMode::Porcelain => {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 20,
                                right: 16,
                                top: 14,
                                bottom: 6,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 5.0;
                                    if icon_button(
                                        ui,
                                        PiliIcon::Languages,
                                        24.0,
                                        14.5,
                                        self.show_more_langs,
                                        "Chọn thêm ngôn ngữ (Nhật, Hàn, Trung, Pháp, Đức...)",
                                        palette,
                                    )
                                    .clicked()
                                    {
                                        self.show_more_langs = !self.show_more_langs;
                                    }
                                    ui.label(
                                        RichText::new("Tra từ & Dịch nhanh")
                                            .font(font_regular(12.2))
                                            .color(palette.text_secondary),
                                    );

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 3.0;
                                        if icon_button(
                                            ui,
                                            PiliIcon::Close,
                                            26.0,
                                            13.5,
                                            false,
                                            "Đóng (Esc)",
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            self.open = false;
                                            actions.push(QuickInputAction::Close);
                                        }
                                        if icon_button(
                                            ui,
                                            PiliIcon::Swap,
                                            26.0,
                                            15.0,
                                            false,
                                            "Đảo chiều ngôn ngữ",
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            self.swap_languages();
                                            retranslate_requested = true;
                                        }
                                        if self.render_mode_segmented(ui, palette) {
                                            retranslate_requested = true;
                                        }
                                    });
                                });
                            });
                    }
                    UiThemeMode::Sakura => {
                        // Row 1: Tiny pink SakuraFlower + "Tra từ & Dịch nhanh" + Close
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 20,
                                right: 14,
                                top: 10,
                                bottom: 8,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 7.0;
                                    let (fl_r, _) =
                                        ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                    paint_icon(
                                        ui.painter(),
                                        fl_r.center(),
                                        15.5,
                                        PiliIcon::SakuraFlower,
                                        palette.accent_rose,
                                    );
                                    ui.label(
                                        RichText::new("Tra từ & Dịch nhanh")
                                            .font(font_regular(12.8))
                                            .color(palette.text_secondary),
                                    );

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(
                                            ui,
                                            PiliIcon::Close,
                                            26.0,
                                            13.0,
                                            false,
                                            "Đóng (Esc)",
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            self.open = false;
                                            actions.push(QuickInputAction::Close);
                                        }
                                    });
                                });
                            });
                        paint_full_bleed_divider(ui, palette);

                        // Row 2: Blush segmented control + Swap & discreet language picker on right
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 22,
                                right: 18,
                                top: 8,
                                bottom: 6,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    if self.render_mode_segmented(ui, palette) {
                                        retranslate_requested = true;
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 2.0;
                                        if icon_button(
                                            ui,
                                            PiliIcon::Swap,
                                            28.0,
                                            15.5,
                                            false,
                                            "Đảo chiều ngôn ngữ",
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            self.swap_languages();
                                            retranslate_requested = true;
                                        }
                                        if icon_button(
                                            ui,
                                            PiliIcon::Languages,
                                            26.0,
                                            14.0,
                                            self.show_more_langs,
                                            "Chọn thêm ngôn ngữ (Nhật, Hàn, Trung, Pháp, Đức...)",
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            self.show_more_langs = !self.show_more_langs;
                                        }
                                    });
                                });
                            });
                    }
                }

                // Optional extra language pair drawer ("Khác")
                if self.show_more_langs {
                    Frame::NONE
                        .inner_margin(Margin::symmetric(22, 6))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ComboBox::from_id_salt("pili_quick_src")
                                    .width(154.0)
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
                                ui.label(
                                    RichText::new("→")
                                        .font(font_regular(13.0))
                                        .color(palette.text_muted),
                                );
                                ComboBox::from_id_salt("pili_quick_tgt")
                                    .width(154.0)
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
                        });
                }

                // ------------------------------------------------------------
                // 2. Spotlight / Craft / Sakura Search Bar
                // ------------------------------------------------------------
                let hint = if self.source_lang == "vi" && self.target_lang == "en" {
                    "Nhập từ hoặc câu tiếng Việt..."
                } else if self.source_lang == "en" && self.target_lang == "vi" {
                    "Type an English word or phrase..."
                } else {
                    "Nhập văn bản cần dịch..."
                };
                let line_count = self.text.split('\n').count().clamp(1, 3);
                let can_submit_now = !self.text.trim().is_empty();

                match mode {
                    UiThemeMode::Obsidian => {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 22,
                                right: 20,
                                top: 12,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 12.0;
                                    let (s_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                    paint_icon(
                                        ui.painter(),
                                        s_rect.center(),
                                        18.0,
                                        PiliIcon::Search,
                                        palette.icon_idle,
                                    );

                                    let keycap_w = 66.0_f32;
                                    let input_w = (ui.available_width() - keycap_w - 14.0).max(120.0);
                                    let edit_resp = ui.add(
                                        TextEdit::multiline(&mut self.text)
                                            .frame(false)
                                            .margin(Margin::symmetric(0, 2))
                                            .background_color(Color32::TRANSPARENT)
                                            .font(font_regular(21.0))
                                            .text_color(palette.text_primary)
                                            .desired_rows(line_count)
                                            .desired_width(input_w)
                                            .hint_text(
                                                RichText::new(hint)
                                                    .font(font_regular(19.0))
                                                    .color(palette.text_muted),
                                            ),
                                    );
                                    if self.focus_requested {
                                        edit_resp.request_focus();
                                        self.focus_requested = false;
                                    }

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if enter_keycap_button(
                                            ui,
                                            "Enter ↵",
                                            can_submit_now && !self.loading,
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            submit_clicked = true;
                                        }
                                    });
                                });
                            });
                        paint_full_bleed_divider(ui, palette);
                    }
                    UiThemeMode::Porcelain => {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 22,
                                right: 20,
                                top: 10,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 10.0;
                                    let keycap_w = 56.0_f32;
                                    let input_w = (ui.available_width() - keycap_w - 12.0).max(140.0);
                                    let edit_resp = ui.add(
                                        TextEdit::multiline(&mut self.text)
                                            .frame(false)
                                            .margin(Margin::symmetric(0, 2))
                                            .background_color(Color32::TRANSPARENT)
                                            .font(font_bold(22.5))
                                            .text_color(palette.text_primary)
                                            .desired_rows(line_count)
                                            .desired_width(input_w)
                                            .hint_text(
                                                RichText::new(hint)
                                                    .font(font_regular(19.5))
                                                    .color(palette.text_muted),
                                            ),
                                    );
                                    if self.focus_requested {
                                        edit_resp.request_focus();
                                        self.focus_requested = false;
                                    }

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if enter_keycap_button(
                                            ui,
                                            "Enter",
                                            can_submit_now && !self.loading,
                                            palette,
                                        )
                                        .clicked()
                                        {
                                            submit_clicked = true;
                                        }
                                    });
                                });
                            });
                        Frame::NONE
                            .inner_margin(Margin::symmetric(22, 0))
                            .show(ui, |ui| {
                                paint_hairline_divider(ui, palette);
                            });
                    }
                    UiThemeMode::Sakura => {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 22,
                                right: 22,
                                top: 1,
                                bottom: 8,
                            })
                            .show(ui, |ui| {
                                let halo_slot = ui.painter().add(Shape::Noop);
                                let box_resp = Frame::NONE
                                    .fill(Color32::from_rgb(255, 253, 252))
                                    .stroke(Stroke::new(
                                        1.5_f32,
                                        Color32::from_rgba_unmultiplied(226, 130, 150, 178),
                                    ))
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin {
                                        left: 13,
                                        right: 8,
                                        top: 6,
                                        bottom: 6,
                                    })
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            let submit_w = 34.0_f32;
                                            let input_w =
                                                (ui.available_width() - submit_w - 10.0).max(140.0);
                                            let edit_resp = ui.add(
                                                TextEdit::multiline(&mut self.text)
                                                    .frame(false)
                                                    .margin(Margin::symmetric(0, 2))
                                                    .background_color(Color32::TRANSPARENT)
                                                    .font(font_regular(19.5))
                                                    .text_color(palette.text_primary)
                                                    .desired_rows(line_count)
                                                    .desired_width(input_w)
                                                    .hint_text(
                                                        RichText::new(hint)
                                                            .font(font_regular(17.0))
                                                            .color(palette.text_muted),
                                                    ),
                                            );
                                            if self.focus_requested {
                                                edit_resp.request_focus();
                                                self.focus_requested = false;
                                            }

                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if sakura_return_button(
                                                        ui,
                                                        can_submit_now && !self.loading,
                                                        palette,
                                                    )
                                                    .clicked()
                                                    {
                                                        submit_clicked = true;
                                                    }
                                                },
                                            );
                                        });
                                    });
                                // Soft outer blush focus glow around Sakura input card
                                ui.painter().set(
                                    halo_slot,
                                    Shape::rect_stroke(
                                        box_resp.response.rect.expand(1.8),
                                        CornerRadius::same(14),
                                        Stroke::new(
                                            2.6_f32,
                                            Color32::from_rgba_unmultiplied(226, 130, 150, 38),
                                        ),
                                        StrokeKind::Outside,
                                    ),
                                );
                            });
                        Frame::NONE
                            .inner_margin(Margin::symmetric(22, 0))
                            .show(ui, |ui| {
                                paint_compact_hairline(ui, palette);
                            });
                    }
                }

                // Trigger submit when requested (Enter / Ctrl+Enter / button / mode switch)
                let trimmed = self.text.trim().to_string();
                let can_submit = !trimmed.is_empty();
                if can_submit && (submit_clicked || enter_submit || retranslate_requested) {
                    self.set_loading();
                    actions.push(QuickInputAction::Translate {
                        text: trimmed,
                        source_lang: self.source_lang.clone(),
                        target_lang: self.target_lang.clone(),
                    });
                }

                // ------------------------------------------------------------
                // 3. Inline Result Section (Directly on frosted sheet — ZERO nested box!)
                // ------------------------------------------------------------
                let result_max_h = (ui.available_height() - 26.0).clamp(196.0, 320.0);
                let result_pad_v: i8 = if mode == UiThemeMode::Sakura { 10 } else { 13 };
                Frame::NONE
                    .inner_margin(Margin {
                        left: 22,
                        right: 22,
                        top: result_pad_v,
                        bottom: if mode == UiThemeMode::Sakura { 8 } else { 12 },
                    })
                    .show(ui, |ui| {
                        ui.set_width((target_w - 44.0).max(200.0));
                        if self.loading {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                ui.spinner();
                                ui.label(
                                    RichText::new("Đang tra từ & dịch mượt...")
                                        .font(font_regular(13.5))
                                        .color(palette.text_secondary),
                                );
                            });
                        } else if let Some(err) = self.last_error.clone() {
                            Frame::NONE
                                .fill(palette.danger_soft)
                                .stroke(Stroke::new(0.95_f32, palette.danger))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(12, 9))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        Label::new(
                                            RichText::new(err)
                                                .font(font_regular(12.8))
                                                .color(palette.danger),
                                        )
                                        .wrap(),
                                    );
                                });
                        } else if let Some(res) = self.last_result.clone() {
                            ScrollArea::vertical()
                                .id_salt("pili_quick_lookup_result_scroll")
                                .max_height(result_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    self.render_inline_result(ui, &res, palette, &mut actions);
                                });
                        } else {
                            ui.add(
                                Label::new(
                                    RichText::new(
                                        "Gõ từ hoặc câu tiếng Việt (VD: \"tận tâm\", \"mượt mà\") rồi nhấn Enter — Pili hiện nghĩa tiếng Anh, phiên âm IPA, từ đồng nghĩa và phát âm ngay tại đây.",
                                    )
                                    .font(font_regular(12.8))
                                    .color(palette.text_muted),
                                )
                                .wrap(),
                            );
                        }
                    });

                // ------------------------------------------------------------
                // 4. Clean Bottom Shortcut Legend Footer
                // ------------------------------------------------------------
                match mode {
                    UiThemeMode::Obsidian => {
                        paint_full_bleed_divider(ui, palette);
                        Frame::NONE
                            .outer_margin(Margin {
                                left: 1,
                                right: 1,
                                top: 0,
                                bottom: 1,
                            })
                            .fill(Color32::from_rgba_unmultiplied(0, 0, 0, 34))
                            .corner_radius(CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: 17,
                                se: 17,
                            })
                            .inner_margin(Margin {
                                left: 21,
                                right: 19,
                                top: 9,
                                bottom: 9,
                            })
                            .show(ui, |ui| {
                                self.render_quick_footer_legend(ui, palette);
                            });
                    }
                    UiThemeMode::Porcelain | UiThemeMode::Sakura => {
                        Frame::NONE
                            .inner_margin(Margin {
                                left: 22,
                                right: 20,
                                top: 0,
                                bottom: 12,
                            })
                            .show(ui, |ui| {
                                self.render_quick_footer_legend(ui, palette);
                            });
                    }
                }
            });

        // Paint unified 6-layer feathered frosted glass floating sheet behind everything
        ui.painter().set(
            bg_slot,
            liquid_glass_surface_shape(card_resp.response.rect, 18.0, palette, 1.0, false),
        );

        actions
    }

    fn render_mode_segmented(&mut self, ui: &mut Ui, palette: &ThemePalette) -> bool {
        let mut idx = if self.source_lang == "en" && self.target_lang == "vi" {
            1usize
        } else if self.source_lang == "auto" {
            2usize
        } else {
            0usize
        };
        if segmented_control(ui, &mut idx, &["Việt → Anh", "Anh → Việt", "Tự động"], palette) {
            match idx {
                0 => self.set_direction("vi", "en"),
                1 => self.set_direction("en", "vi"),
                _ => self.set_direction("auto", "vi"),
            }
            return true;
        }
        false
    }

    fn render_inline_result(
        &mut self,
        ui: &mut Ui,
        res: &TranslationResult,
        palette: &ThemePalette,
        actions: &mut Vec<QuickInputAction>,
    ) {
        let mode = palette.mode;
        let is_headword =
            !res.translated_text.contains('\n') && res.translated_text.chars().count() <= 38;

        let phonetic = res
            .dictionary
            .as_ref()
            .map(|d| d.phonetic.trim())
            .filter(|p| !p.is_empty())
            .unwrap_or(res.transliteration.trim());

        let first_pos = res
            .dictionary
            .as_ref()
            .and_then(|d| {
                d.meanings
                    .iter()
                    .find(|m| !m.part_of_speech.trim().is_empty())
                    .map(|m| abbreviate_pos(&m.part_of_speech))
            })
            .unwrap_or_default();

        // 1. Top Result Row (Headword + IPA + POS on left; 3 quiet vector icons on right)
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;

            if is_headword {
                ui.add(
                    Label::new(
                        RichText::new(&res.translated_text)
                            .font(font_bold(22.0))
                            .color(palette.text_primary),
                    )
                    .selectable(true),
                );
                if !phonetic.is_empty() {
                    ui.label(
                        RichText::new(phonetic)
                            .font(font_regular(14.5))
                            .color(palette.accent_mint),
                    );
                }
                if mode != UiThemeMode::Obsidian && !first_pos.is_empty() {
                    ui.label(
                        RichText::new(&first_pos)
                            .font(font_italic(13.5))
                            .color(palette.text_muted),
                    );
                }
            } else {
                let pair = format!(
                    "{} → {}",
                    short_lang_tag(&res.source_lang),
                    short_lang_tag(&res.target_lang)
                );
                pill_badge(ui, &pair, palette.tag_bg, palette.tag_fg);
                let (ebg, efg, elbl) = palette.engine_badge(&res.engine, res.from_cache);
                pill_badge(ui, &elbl, ebg, efg);
            }

            // Right-aligned 3 quiet vector icon buttons: Speaker, Copy, Star/Heart
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = if mode == UiThemeMode::Sakura { 6.0 } else { 4.0 };

                // 3. Favorite (Star on Obsidian/Porcelain, Heart on Sakura)
                let fav_icon = if mode == UiThemeMode::Sakura {
                    if self.last_favorite {
                        PiliIcon::HeartFilled
                    } else {
                        PiliIcon::Heart
                    }
                } else if self.last_favorite {
                    PiliIcon::StarFilled
                } else {
                    PiliIcon::Star
                };
                let fav_col = if mode == UiThemeMode::Sakura {
                    palette.accent_rose
                } else {
                    palette.gold
                };
                let fav_clicked = quick_result_icon_button(
                    ui,
                    fav_icon,
                    self.last_favorite,
                    Some(fav_col),
                    "Lưu vào Sổ từ yêu thích",
                    palette,
                )
                .clicked();
                if let (true, Some(hid)) = (fav_clicked, self.last_history_id) {
                    self.last_favorite = !self.last_favorite;
                    actions.push(QuickInputAction::ToggleFavorite(hid));
                }

                // 2. Copy
                if quick_result_icon_button(
                    ui,
                    PiliIcon::Copy,
                    self.copied_notice_secs > 0.0,
                    Some(palette.success),
                    "Chép bản dịch",
                    palette,
                )
                .clicked()
                {
                    self.copied_notice_secs = 1.6;
                    actions.push(QuickInputAction::CopyText(res.translated_text.clone()));
                }

                // 1. Speak (Pronounces target EN when VI -> EN, or source when EN -> VI)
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
                if quick_result_icon_button(
                    ui,
                    PiliIcon::Speaker,
                    false,
                    None,
                    "Nghe phát âm",
                    palette,
                )
                .clicked()
                {
                    actions.push(QuickInputAction::Speak {
                        text: speak_text,
                        lang: speak_lang,
                        audio_url,
                    });
                }

                if self.copied_notice_secs > 0.0 {
                    ui.label(
                        RichText::new("Đã chép")
                            .font(font_bold(11.0))
                            .color(palette.success),
                    );
                }
            });
        });

        // Multi-line or long sentence body (preserves every `\n` cleanly!)
        if !is_headword {
            ui.add_space(8.0);
            ui.add(
                Label::new(
                    RichText::new(&res.translated_text)
                        .font(font_bold(16.5))
                        .color(palette.text_primary),
                )
                .selectable(true)
                .wrap(),
            );
            if !phonetic.is_empty() {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(phonetic)
                        .font(font_regular(13.0))
                        .color(palette.accent_mint),
                );
            }
        }

        // 2. Borderless / Tonal Synonym Chips — clicking fills input & looks up!
        if !res.alternatives.is_empty() {
            ui.add_space(9.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(7.0, 6.0);
                for alt in res.alternatives.iter().take(5) {
                    if synonym_tag_chip(ui, alt, palette).clicked() {
                        self.text = alt.clone();
                        let next_src =
                            if !res.target_lang.trim().is_empty() && res.target_lang != "auto" {
                                res.target_lang.clone()
                            } else {
                                "auto".to_string()
                            };
                        let next_tgt =
                            if !res.source_lang.trim().is_empty() && res.source_lang != "auto" {
                                res.source_lang.clone()
                            } else if next_src.eq_ignore_ascii_case("en") {
                                "vi".to_string()
                            } else {
                                "en".to_string()
                            };
                        self.set_direction(&next_src, &next_tgt);
                        self.set_loading();
                        actions.push(QuickInputAction::Translate {
                            text: alt.clone(),
                            source_lang: next_src,
                            target_lang: next_tgt,
                        });
                    }
                }
            });
        }

        // 3. Editorial Dictionary Meanings & Bilingual Examples
        if let Some(dict) = &res.dictionary {
            let mut defs: Vec<(String, String, Option<String>)> = Vec::new();
            let mut extra_examples: Vec<String> = Vec::new();
            for meaning in dict.meanings.iter().take(2) {
                let pos = abbreviate_pos(&meaning.part_of_speech);
                for (i, def) in meaning.definitions.iter().take(2).enumerate() {
                    if defs.len() >= 2 {
                        break;
                    }
                    let ex = meaning.examples.get(i).cloned();
                    defs.push((pos.clone(), def.clone(), ex));
                }
                for ex in &meaning.examples {
                    if !ex.trim().is_empty() {
                        extra_examples.push(ex.clone());
                    }
                }
            }

            if !defs.is_empty() {
                ui.add_space(13.0);
                match mode {
                    UiThemeMode::Obsidian => {
                        // Raycast/Obsidian style: inline mint italic `adj.` + crisp definition + calm example
                        let (pos, first_def, first_ex) = &defs[0];
                        let mut job = LayoutJob::default();
                        if !pos.is_empty() {
                            job.append(
                                &format!("{pos}  "),
                                0.0,
                                TextFormat {
                                    font_id: font_italic(13.4),
                                    color: palette.accent_mint,
                                    ..Default::default()
                                },
                            );
                        }
                        job.append(
                            first_def,
                            0.0,
                            TextFormat {
                                font_id: font_regular(13.4),
                                color: palette.text_primary,
                                ..Default::default()
                            },
                        );
                        ui.add(Label::new(job).selectable(true).wrap());

                        if let Some(ex) = first_ex.as_ref().or_else(|| extra_examples.first()) {
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(
                                    RichText::new(ex)
                                        .font(font_regular(12.6))
                                        .color(palette.text_secondary),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        } else if let Some((_, second_def, _)) = defs.get(1) {
                            ui.add_space(4.0);
                            ui.add(
                                Label::new(
                                    RichText::new(second_def)
                                        .font(font_regular(12.6))
                                        .color(palette.text_secondary),
                                )
                                .selectable(true)
                                .wrap(),
                            );
                        }
                    }
                    UiThemeMode::Porcelain => {
                        // Craft/Porcelain style: numbered editorial definitions + indented italic quotes
                        for (idx, (_, def, ex)) in defs.iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(8.0);
                            }
                            render_numbered_definition(ui, idx + 1, def, palette);
                            if let Some(example) = ex {
                                if !example.trim().is_empty() {
                                    ui.add_space(2.0);
                                    Frame::NONE
                                        .inner_margin(Margin {
                                            left: 18,
                                            right: 0,
                                            top: 0,
                                            bottom: 0,
                                        })
                                        .show(ui, |ui| {
                                            let quoted = if example.starts_with('"') {
                                                example.clone()
                                            } else {
                                                format!("\"{example}\"")
                                            };
                                            ui.add(
                                                Label::new(
                                                    RichText::new(quoted)
                                                        .font(font_italic(12.5))
                                                        .color(palette.text_secondary),
                                                )
                                                .selectable(true)
                                                .wrap(),
                                            );
                                        });
                                }
                            }
                        }
                    }
                    UiThemeMode::Sakura => {
                        // Sakura Atelier style: numbered definitions + crisp 2.5px sakura vertical bar quote!
                        for (idx, (_, def, _)) in defs.iter().enumerate() {
                            if idx > 0 {
                                ui.add_space(5.0);
                            }
                            render_numbered_definition(ui, idx + 1, def, palette);
                        }

                        if !extra_examples.is_empty() {
                            ui.add_space(8.0);
                            let quote_resp = Frame::NONE
                                .inner_margin(Margin {
                                    left: 12,
                                    right: 4,
                                    top: 1,
                                    bottom: 2,
                                })
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.spacing_mut().item_spacing.y = 2.0;
                                        if let Some(primary_ex) = extra_examples.first() {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(primary_ex)
                                                        .font(font_italic(12.8))
                                                        .color(palette.text_primary),
                                                )
                                                .selectable(true)
                                                .wrap(),
                                            );
                                        }
                                        if let Some(secondary_ex) = extra_examples.get(1) {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(secondary_ex)
                                                        .font(font_regular(12.1))
                                                        .color(palette.text_secondary),
                                                )
                                                .selectable(true)
                                                .wrap(),
                                            );
                                        }
                                    });
                                });
                            let qrect = quote_resp.response.rect;
                            let bar_rect = Rect::from_min_max(
                                Pos2::new(qrect.left(), qrect.top() + 1.0),
                                Pos2::new(qrect.left() + 2.5, qrect.bottom() - 2.0),
                            );
                            ui.painter().rect_filled(
                                bar_rect,
                                CornerRadius::same(2),
                                palette.accent_rose,
                            );
                        }
                    }
                }
            }
        }
        // Bottom breathing room so Vietnamese descenders (g, y, ệ) never clip at scroll edge
        ui.add_space(4.0);
    }

    fn render_quick_footer_legend(&mut self, ui: &mut Ui, palette: &ThemePalette) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("↵ Tra nhanh   ·   ⇧↵ Xuống dòng   ·   Esc Đóng")
                    .font(font_regular(11.2))
                    .color(palette.text_muted),
            );

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if !self.text.is_empty() || self.last_result.is_some() {
                    let clear_btn = egui::Button::new(
                        RichText::new("Xóa")
                            .font(font_regular(11.2))
                            .color(palette.text_muted),
                    )
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE);
                    if ui
                        .add(clear_btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        self.text.clear();
                        self.last_result = None;
                        self.last_history_id = None;
                        self.last_error = None;
                        self.focus_requested = true;
                    }
                }

                if let Some(res) = &self.last_result {
                    let (_, _, engine_lbl) = palette.engine_badge(&res.engine, res.from_cache);
                    let meta = if res.duration_ms > 0.0 && !res.from_cache {
                        format!("{engine_lbl} · {:.0}ms", res.duration_ms)
                    } else {
                        engine_lbl
                    };
                    ui.label(
                        RichText::new(meta)
                            .font(font_regular(10.8))
                            .color(palette.text_muted),
                    );
                }
            });
        });
    }
}

// ============================================================================
// Shared Visual Helpers (Settings, Quick Lookup, History)
// ============================================================================

/// Translucent left sidebar tint matching each theme's frosted glass character.
fn sidebar_surface_color(palette: &ThemePalette) -> Color32 {
    match palette.mode {
        UiThemeMode::Obsidian => Color32::from_rgba_unmultiplied(10, 12, 16, 118),
        UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(238, 243, 250, 172),
        UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(244, 228, 226, 166),
    }
}

/// Sidebar navigation row with theme-faithful active indicator (Obsidian pearl bar,
/// Porcelain soft sky-blue pill, Sakura blush pill + rose bar).
fn sidebar_nav_row(
    ui: &mut Ui,
    icon: PiliIcon,
    label: &str,
    active: bool,
    palette: &ThemePalette,
) -> Response {
    let desired = Vec2::new(ui.available_width(), 34.0);
    let (rect, mut resp) = ui.allocate_exact_size(desired, Sense::click());
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let corner = CornerRadius::same(9);

        if active {
            let bg = match palette.mode {
                UiThemeMode::Obsidian => Color32::from_rgb(35, 39, 49),
                UiThemeMode::Porcelain => palette.accent_soft,
                UiThemeMode::Sakura => palette.accent_soft,
            };
            ui.painter().rect_filled(rect, corner, bg);

            if palette.mode == UiThemeMode::Obsidian {
                // Crisp vertical pearl-white pill indicator on left edge (Concept A!)
                let bar = Rect::from_center_size(
                    Pos2::new(rect.left() + 1.5, rect.center().y),
                    Vec2::new(3.0, 18.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), palette.text_primary);
            } else if palette.mode == UiThemeMode::Sakura {
                let bar = Rect::from_center_size(
                    Pos2::new(rect.left() + 1.5, rect.center().y),
                    Vec2::new(3.0, 18.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), palette.accent_rose);
            }
        } else if hovered {
            ui.painter()
                .rect_filled(rect, corner, palette.icon_hover_bg);
        }

        let (icon_col, text_col) = if active {
            match palette.mode {
                UiThemeMode::Obsidian => (palette.text_primary, palette.text_primary),
                UiThemeMode::Porcelain => (palette.accent, Color32::from_rgb(37, 99, 235)),
                UiThemeMode::Sakura => (palette.tag_fg, palette.tag_fg),
            }
        } else if hovered {
            (palette.text_primary, palette.text_primary)
        } else {
            (palette.icon_idle, palette.text_secondary)
        };

        let icon_center = Pos2::new(rect.left() + 20.0, rect.center().y);
        paint_icon(ui.painter(), icon_center, 15.5, icon, icon_col);

        let font = if active {
            font_bold(13.0)
        } else {
            font_regular(13.0)
        };
        ui.painter().text(
            Pos2::new(rect.left() + 36.0, rect.center().y),
            Align2::LEFT_CENTER,
            label,
            font,
            text_col,
        );
    }

    resp
}

/// Renders a clean grouped settings section card with title.
fn settings_section_card(
    ui: &mut Ui,
    palette: &ThemePalette,
    title: &str,
    content: impl FnOnce(&mut Ui),
) {
    subcard_frame(palette)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(
                    RichText::new(title)
                        .font(font_bold(13.2))
                        .color(palette.text_primary),
                );
                ui.add_space(8.0);
            }
            content(ui);
        });
}

/// Renders a Pet-tab section faithfully per theme: open Linear-grade flat surface on Obsidian
/// (matching `concept_a_settings_gallery.png`) and elevated white/cream grouped cards on
/// Porcelain & Sakura (matching `concept_b_settings_gallery.png`).
fn settings_pet_section(
    ui: &mut Ui,
    palette: &ThemePalette,
    title: &str,
    content: impl FnOnce(&mut Ui),
) {
    if palette.mode == UiThemeMode::Obsidian {
        if !title.is_empty() {
            ui.label(
                RichText::new(title)
                    .font(font_bold(10.6))
                    .color(palette.text_muted),
            );
            ui.add_space(2.0);
        }
        content(ui);
        ui.add_space(2.0);
        paint_compact_hairline(ui, palette);
    } else {
        subcard_frame(palette)
            .inner_margin(Margin::symmetric(14, 7))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if !title.is_empty() {
                    ui.label(
                        RichText::new(title)
                            .font(font_bold(12.6))
                            .color(palette.text_primary),
                    );
                    ui.add_space(2.0);
                }
                content(ui);
            });
    }
}

/// Renders a clickable circular WLOP avatar portrait with selected glow ring + bottom-right check badge.
fn paint_avatar_circle_slot(
    ui: &mut Ui,
    tex: &TextureHandle,
    label: &str,
    selected: bool,
    diameter: f32,
    palette: &ThemePalette,
) -> Response {
    let slot_d = diameter + 4.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(slot_d), Sense::click());
    resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("{label} (Nhấn để chọn)"));

    let center = rect.center();
    let img_r = diameter * 0.5;
    let ring_r = img_r + 2.0;

    if selected {
        // Soft luminous halo behind selected circular portrait
        let glow_col = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgba_unmultiplied(110, 231, 183, 40),
            UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(59, 130, 246, 34),
            UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(226, 130, 150, 44),
        };
        ui.painter().circle_filled(center, ring_r + 2.2, glow_col);
    }

    let img_rect = Rect::from_center_size(center, Vec2::splat(diameter));
    Image::new(tex).paint_at(ui, img_rect);

    if selected {
        let ring_col = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(220, 252, 238),
            UiThemeMode::Porcelain => palette.accent,
            UiThemeMode::Sakura => palette.accent_rose,
        };
        ui.painter()
            .circle_stroke(center, ring_r, Stroke::new(2.0_f32, ring_col));

        // Bottom-right circular checkmark badge
        let badge_c = Pos2::new(center.x + img_r * 0.72, center.y + img_r * 0.72);
        let cutout_col = match palette.mode {
            UiThemeMode::Obsidian => palette.bg_primary,
            UiThemeMode::Porcelain => Color32::WHITE,
            UiThemeMode::Sakura => palette.card_bg,
        };
        let check_col = if palette.mode == UiThemeMode::Obsidian {
            Color32::from_rgb(16, 22, 26)
        } else {
            Color32::WHITE
        };
        paint_check_badge(
            ui.painter(),
            badge_c,
            6.8,
            palette.toggle_on,
            cutout_col,
            check_col,
        );
    } else {
        let stroke = if resp.hovered() {
            Stroke::new(1.5_f32, palette.border_focus)
        } else {
            Stroke::new(1.0_f32, palette.border)
        };
        ui.painter().circle_stroke(center, img_r + 0.8, stroke);
    }

    resp
}

/// Renders the dashed `+` circular avatar button for custom PNG/GIF Shimeji folders.
fn paint_dashed_plus_avatar_slot(
    ui: &mut Ui,
    selected: bool,
    diameter: f32,
    palette: &ThemePalette,
) -> Response {
    let slot_d = diameter + 4.0;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(slot_d), Sense::click());
    resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text("Thêm ảnh PNG/GIF tùy chỉnh (Shimeji)");

    let center = rect.center();
    let r = diameter * 0.5;
    let bg = match palette.mode {
        UiThemeMode::Obsidian => {
            if resp.hovered() || selected {
                Color32::from_rgb(41, 46, 58)
            } else {
                Color32::from_rgb(30, 34, 43)
            }
        }
        UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(
            15,
            23,
            42,
            if resp.hovered() || selected { 14 } else { 6 },
        ),
        UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(
            226,
            130,
            150,
            if resp.hovered() || selected { 34 } else { 16 },
        ),
    };
    ui.painter().circle_filled(center, r, bg);

    let dash_col = if selected {
        palette.accent
    } else if resp.hovered() {
        palette.text_secondary
    } else {
        palette.text_muted
    };
    paint_dashed_circle(
        ui.painter(),
        center,
        r,
        20,
        Stroke::new(if selected { 1.6_f32 } else { 1.2_f32 }, dash_col),
    );
    paint_icon(
        ui.painter(),
        center,
        16.0,
        PiliIcon::Plus,
        if selected || resp.hovered() {
            palette.text_primary
        } else {
            palette.icon_idle
        },
    );

    resp
}

/// Paints a crisp dashed circle made of short arc segments.
fn paint_dashed_circle(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    dash_count: usize,
    stroke: Stroke,
) {
    let n = dash_count.max(8);
    let step = TAU / n as f32;
    let dash_span = step * 0.55;
    for i in 0..n {
        let a0 = i as f32 * step;
        let a1 = a0 + dash_span;
        let mid = (a0 + a1) * 0.5;
        let pts = vec![
            Pos2::new(center.x + radius * a0.cos(), center.y + radius * a0.sin()),
            Pos2::new(center.x + radius * mid.cos(), center.y + radius * mid.sin()),
            Pos2::new(center.x + radius * a1.cos(), center.y + radius * a1.sin()),
        ];
        painter.add(Shape::Path(egui::epaint::PathShape::line(pts, stroke)));
    }
}

/// Paints a circular checkmark badge (used on active avatar portrait & active theme showcase card).
fn paint_check_badge(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    fill: Color32,
    cutout_ring: Color32,
    check_color: Color32,
) {
    painter.circle_filled(center, radius + 1.6, cutout_ring);
    painter.circle_filled(center, radius, fill);
    paint_icon(painter, center, radius * 1.15, PiliIcon::Check, check_color);
}

/// Renders one clickable visual theme showcase card (Obsidian Frost / Porcelain Milk / Sakura Atelier).
fn theme_showcase_card(
    ui: &mut Ui,
    mode: UiThemeMode,
    vibe: &str,
    selected: bool,
    width: f32,
    palette: &ThemePalette,
) -> Response {
    let preview = ThemePalette::from_mode(mode);
    let height = 98.0_f32;
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(width, height), Sense::click());
    resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    if ui.is_rect_visible(rect) {
        let outer_bg = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(28, 32, 41),
            UiThemeMode::Porcelain => Color32::from_rgb(248, 250, 253),
            UiThemeMode::Sakura => Color32::from_rgb(252, 245, 244),
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(12), outer_bg);

        let border_stroke = if selected {
            Stroke::new(2.0_f32, palette.accent)
        } else if resp.hovered() {
            Stroke::new(1.2_f32, palette.border_focus)
        } else {
            Stroke::new(1.0_f32, palette.border)
        };
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(12),
            border_stroke,
            StrokeKind::Inside,
        );

        // Miniature window preview swatch at top of card
        let swatch = Rect::from_min_max(
            Pos2::new(rect.left() + 7.0, rect.top() + 7.0),
            Pos2::new(rect.right() - 7.0, rect.top() + 56.0),
        );
        ui.painter()
            .rect_filled(swatch, CornerRadius::same(8), preview.bg_surface);
        ui.painter().rect_stroke(
            swatch,
            CornerRadius::same(8),
            Stroke::new(0.85_f32, preview.border),
            StrokeKind::Inside,
        );

        // Mini segmented pill inside swatch
        let mini_seg = Rect::from_min_size(
            Pos2::new(swatch.left() + 8.0, swatch.top() + 8.0),
            Vec2::new(swatch.width() * 0.44, 10.0),
        );
        ui.painter()
            .rect_filled(mini_seg, CornerRadius::same(5), preview.segmented_active_bg);

        // Mini toggle dot at top-right of swatch
        ui.painter().circle_filled(
            Pos2::new(swatch.right() - 12.0, swatch.top() + 13.0),
            4.2,
            preview.toggle_on,
        );

        // Mini headword & mint/teal IPA lines
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(swatch.left() + 8.0, swatch.top() + 25.0),
                Vec2::new(swatch.width() * 0.46, 5.0),
            ),
            CornerRadius::same(2),
            preview.text_primary,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(
                Pos2::new(swatch.left() + 8.0, swatch.top() + 34.0),
                Vec2::new(swatch.width() * 0.32, 4.0),
            ),
            CornerRadius::same(2),
            preview.accent_mint,
        );

        // Theme title & 3-word vibe caption
        ui.painter().text(
            Pos2::new(rect.left() + 9.0, rect.top() + 70.0),
            Align2::LEFT_CENTER,
            mode.display_name(),
            font_bold(11.8),
            palette.text_primary,
        );
        ui.painter().text(
            Pos2::new(rect.left() + 9.0, rect.top() + 85.0),
            Align2::LEFT_CENTER,
            vibe,
            font_regular(10.6),
            palette.text_muted,
        );

        if selected {
            let check_col = if palette.mode == UiThemeMode::Obsidian {
                Color32::from_rgb(16, 22, 26)
            } else {
                Color32::WHITE
            };
            paint_check_badge(
                ui.painter(),
                Pos2::new(rect.right() - 12.0, rect.top() + 12.0),
                7.5,
                palette.accent,
                outer_bg,
                check_col,
            );
        }
    }

    resp
}

/// Renders a precision slider setting row (`label` left | `sleek_slider` + `value_text` right).
fn slider_setting_row(
    ui: &mut Ui,
    label: &str,
    value_text: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    palette: &ThemePalette,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.set_min_height(22.0);
        ui.label(
            RichText::new(label)
                .font(font_regular(12.6))
                .color(palette.text_primary),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            ui.add_sized(
                Vec2::new(44.0, 20.0),
                Label::new(
                    RichText::new(value_text)
                        .font(font_regular(12.0))
                        .color(palette.text_secondary),
                ),
            );
            let slider_w = ui.available_width().clamp(96.0, 168.0);
            if sleek_slider(ui, value, range, slider_w, palette).changed() {
                changed = true;
            }
        });
    });
    changed
}

/// Renders a sleek single-line setting row with hover tooltip and right-aligned flagship `pill_toggle`
/// (matching Concept B's clean single-line rows so all 3 Pet cards fit cleanly above the fold).
fn compact_toggle_row(
    ui: &mut Ui,
    label: &str,
    tooltip: &str,
    value: &mut bool,
    palette: &ThemePalette,
) {
    ui.horizontal(|ui| {
        ui.set_min_height(22.0);
        ui.label(
            RichText::new(label)
                .font(font_regular(12.6))
                .color(palette.text_primary),
        )
        .on_hover_text(tooltip);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            pill_toggle(ui, value, palette).on_hover_text(tooltip);
        });
    });
}

/// Renders a clean setting row with optional calm subtitle and right-aligned flagship `pill_toggle`.
fn toggle_setting_row(
    ui: &mut Ui,
    label: &str,
    subtitle: Option<&str>,
    value: &mut bool,
    palette: &ThemePalette,
) {
    ui.horizontal(|ui| {
        ui.set_min_height(if subtitle.is_some() { 32.0 } else { 26.0 });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                RichText::new(label)
                    .font(font_regular(13.0))
                    .color(palette.text_primary),
            );
            if let Some(sub) = subtitle {
                ui.label(
                    RichText::new(sub)
                        .font(font_regular(11.1))
                        .color(palette.text_muted),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            pill_toggle(ui, value, palette);
        });
    });
}

/// Renders a clean hotkey binding row with a sleek keycap-styled input on the right.
fn hotkey_setting_row(
    ui: &mut Ui,
    title: &str,
    subtitle: &str,
    binding: &mut String,
    palette: &ThemePalette,
) {
    ui.horizontal(|ui| {
        ui.set_min_height(34.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.label(
                RichText::new(title)
                    .font(font_regular(13.0))
                    .color(palette.text_primary),
            );
            ui.label(
                RichText::new(subtitle)
                    .font(font_regular(11.2))
                    .color(palette.text_muted),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cap_fill = match palette.mode {
                UiThemeMode::Obsidian => Color32::from_rgb(33, 37, 46),
                UiThemeMode::Porcelain => Color32::from_rgb(244, 247, 252),
                UiThemeMode::Sakura => palette.accent_soft,
            };
            Frame::NONE
                .fill(cap_fill)
                .stroke(Stroke::new(0.9_f32, palette.border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(8, 3))
                .show(ui, |ui| {
                    ui.add(
                        TextEdit::singleline(binding)
                            .frame(false)
                            .background_color(Color32::TRANSPARENT)
                            .font(font_bold(12.2))
                            .text_color(palette.text_primary)
                            .horizontal_align(Align::Center)
                            .desired_width(86.0),
                    );
                });
        });
    });
}

/// Renders the Azure F0 monthly character quota label + smooth rounded progress bar.
fn render_quota_meter_bar(ui: &mut Ui, chars_used: u64, palette: &ThemePalette) {
    let limit = AZURE_F0_MONTHLY_CHAR_LIMIT.max(1);
    let ratio = (chars_used as f32 / limit as f32).clamp(0.0, 1.0);
    let label = format!(
        "Miễn phí · {} / {} ký tự",
        format_thousands_dot(chars_used),
        format_thousands_dot(limit)
    );
    ui.label(
        RichText::new(label)
            .font(font_regular(11.5))
            .color(palette.text_secondary),
    );

    let bar_h = 5.0_f32;
    let bar_w = ui.available_width().max(80.0);
    let (bar_rect, _) = ui.allocate_exact_size(Vec2::new(bar_w, bar_h), Sense::hover());
    ui.painter()
        .rect_filled(bar_rect, CornerRadius::same(3), palette.segmented_track);

    let visual_ratio = if chars_used > 0 {
        ratio.max(0.025)
    } else {
        0.0
    };
    if visual_ratio > 0.0 {
        let fill_col = if ratio > 0.95 {
            palette.danger
        } else if ratio > 0.80 {
            palette.warning
        } else {
            palette.accent
        };
        let fill_rect = Rect::from_min_size(
            bar_rect.min,
            Vec2::new((bar_rect.width() * visual_ratio).max(6.0), bar_h),
        );
        ui.painter()
            .rect_filled(fill_rect, CornerRadius::same(3), fill_col);
    }
}

/// Renders a crisp `1.0px` horizontal hairline divider with breathing space.
fn paint_hairline_divider(ui: &mut Ui, palette: &ThemePalette) {
    ui.add_space(3.0);
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, palette.divider_color()),
    );
    ui.add_space(3.0);
}

/// Renders a compact `1.0px` horizontal hairline divider using the parent's `item_spacing.y`.
fn paint_compact_hairline(ui: &mut Ui, palette: &ThemePalette) {
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, palette.divider_color()),
    );
}

/// Paints a crisp `1.0px` full-bleed horizontal hairline divider (no vertical padding).
fn paint_full_bleed_divider(ui: &mut Ui, palette: &ThemePalette) {
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, palette.divider_color()),
    );
}

/// Renders a quiet keycap submit button (`Enter ↵` on Obsidian, `Enter` on Porcelain).
fn enter_keycap_button(
    ui: &mut Ui,
    label: &str,
    enabled: bool,
    palette: &ThemePalette,
) -> Response {
    let (fill, rim, fg) = match palette.mode {
        UiThemeMode::Obsidian => (
            if enabled {
                Color32::from_rgb(33, 37, 46)
            } else {
                Color32::from_rgb(26, 29, 37)
            },
            if enabled {
                Color32::from_rgb(56, 63, 78)
            } else {
                palette.border
            },
            if enabled {
                palette.text_secondary
            } else {
                palette.text_muted
            },
        ),
        _ => (
            Color32::from_rgb(246, 248, 252),
            Color32::from_rgba_unmultiplied(15, 23, 42, 28),
            if enabled {
                palette.text_secondary
            } else {
                palette.text_muted
            },
        ),
    };
    ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(label).font(font_regular(11.6)).color(fg))
            .fill(fill)
            .stroke(Stroke::new(0.9_f32, rim))
            .corner_radius(CornerRadius::same(7)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .on_hover_text("Tra ngay (Enter)")
}

/// Renders Sakura Atelier's soft blush `↵` return pill button inside the white search bar.
fn sakura_return_button(ui: &mut Ui, enabled: bool, palette: &ThemePalette) -> Response {
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::new(34.0, 26.0), Sense::click());
    if enabled {
        resp = resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Tra ngay (Enter)");
    }
    if ui.is_rect_visible(rect) {
        let fill = if !enabled {
            Color32::from_rgba_unmultiplied(248, 223, 228, 128)
        } else if resp.hovered() {
            Color32::from_rgb(242, 194, 206)
        } else {
            Color32::from_rgb(246, 211, 219)
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(8), fill);

        // Crisp geometric return arrow `↵`
        let c = rect.center();
        let col = if enabled {
            palette.tag_fg
        } else {
            palette.text_muted
        };
        let stroke = Stroke::new(1.5_f32, col);
        let pts = vec![
            Pos2::new(c.x + 5.5, c.y - 3.5),
            Pos2::new(c.x + 5.5, c.y + 1.5),
            Pos2::new(c.x - 4.5, c.y + 1.5),
        ];
        ui.painter()
            .add(Shape::Path(egui::epaint::PathShape::line(pts, stroke)));
        let head = vec![
            Pos2::new(c.x - 1.5, c.y - 1.5),
            Pos2::new(c.x - 4.8, c.y + 1.5),
            Pos2::new(c.x - 1.5, c.y + 4.5),
        ];
        ui.painter()
            .add(Shape::Path(egui::epaint::PathShape::line(head, stroke)));
    }
    resp
}

/// Quick Lookup result icon button: completely unboxed hairline icons on Obsidian/Porcelain
/// (matching Concepts A & B) and whisper-framed stationery squares on Sakura (matching Concept C).
fn quick_result_icon_button(
    ui: &mut Ui,
    icon: PiliIcon,
    active: bool,
    active_color_override: Option<Color32>,
    tooltip: &str,
    palette: &ThemePalette,
) -> Response {
    if palette.mode == UiThemeMode::Sakura {
        let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(29.0), Sense::click());
        resp = resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(tooltip);
        if ui.is_rect_visible(rect) {
            let fill = if active {
                palette.accent_soft
            } else if resp.hovered() {
                Color32::from_rgb(252, 236, 239)
            } else {
                Color32::from_rgba_unmultiplied(255, 253, 252, 210)
            };
            ui.painter()
                .rect_filled(rect, CornerRadius::same(8), fill);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(8),
                Stroke::new(0.9_f32, palette.border),
                StrokeKind::Inside,
            );
            let icon_col = if active {
                active_color_override.unwrap_or(palette.accent_rose)
            } else if resp.hovered() {
                palette.text_primary
            } else {
                palette.icon_idle
            };
            paint_icon(ui.painter(), rect.center(), 15.0, icon, icon_col);
        }
        return resp;
    }

    tinted_icon_button(
        ui,
        icon,
        28.0,
        16.0,
        active,
        active_color_override,
        tooltip,
        palette,
    )
}

/// Unboxed hairline icon button with optional custom active tint (e.g., gold Star / rose Heart).
#[allow(clippy::too_many_arguments)]
fn tinted_icon_button(
    ui: &mut Ui,
    icon: PiliIcon,
    box_size: f32,
    icon_size: f32,
    active: bool,
    active_color_override: Option<Color32>,
    tooltip: &str,
    palette: &ThemePalette,
) -> Response {
    if !active || active_color_override.is_none() {
        return icon_button(ui, icon, box_size, icon_size, active, tooltip, palette);
    }
    let (rect, mut resp) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tooltip);
    if ui.is_rect_visible(rect) {
        let corner = CornerRadius::same((box_size * 0.30).clamp(6.0, 12.0).round() as u8);
        if resp.hovered() {
            ui.painter()
                .rect_filled(rect, corner, palette.icon_hover_bg);
        }
        paint_icon(
            ui.painter(),
            rect.center(),
            icon_size,
            icon,
            active_color_override.unwrap_or(palette.accent),
        );
    }
    resp
}

/// Tonal synonym tag chip (Concept A subtle dark pill, Concept B borderless mist pill,
/// Concept C soft sakura-blush pill).
fn synonym_tag_chip(ui: &mut Ui, text: &str, palette: &ThemePalette) -> Response {
    let (radius, stroke) = match palette.mode {
        UiThemeMode::Obsidian => (
            CornerRadius::same(7),
            Stroke::new(0.8_f32, Color32::from_rgb(52, 58, 72)),
        ),
        UiThemeMode::Porcelain => (CornerRadius::same(12), Stroke::NONE),
        UiThemeMode::Sakura => (
            CornerRadius::same(12),
            Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(226, 130, 150, 96)),
        ),
    };
    ui.add(
        egui::Button::new(
            RichText::new(text)
                .font(font_regular(12.2))
                .color(palette.tag_fg),
        )
        .fill(palette.tag_bg)
        .stroke(stroke)
        .corner_radius(radius),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
    .on_hover_text("Tra từ này")
}

/// Interactive tonal toggle chip (used for OCR languages, Chibi skins, preview states).
fn tonal_filter_chip(ui: &mut Ui, label: &str, active: bool, palette: &ThemePalette) -> Response {
    let (fill, fg, stroke) = if active {
        (
            palette.accent_soft,
            match palette.mode {
                UiThemeMode::Obsidian => palette.accent_mint,
                UiThemeMode::Porcelain => palette.accent,
                UiThemeMode::Sakura => palette.tag_fg,
            },
            Stroke::new(0.95_f32, palette.border_focus),
        )
    } else {
        (
            palette.btn_fill(),
            palette.text_secondary,
            Stroke::new(0.85_f32, palette.border),
        )
    };
    ui.add(
        egui::Button::new(
            RichText::new(label)
                .font(if active {
                    font_bold(11.6)
                } else {
                    font_regular(11.6)
                })
                .color(fg),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(10)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

/// Compact clickable tonal pill button (History export toolbar & Quota card CTA).
fn tonal_action_pill(ui: &mut Ui, label: &str, bg: Color32, fg: Color32) -> Response {
    ui.add(
        egui::Button::new(RichText::new(label).font(font_bold(11.6)).color(fg))
            .fill(bg)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(10)),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}

/// Renders a numbered editorial dictionary definition (`1. ...`), cleanly styling an optional
/// secondary explanation line if the definition contains `\n`.
fn render_numbered_definition(ui: &mut Ui, index: usize, def: &str, palette: &ThemePalette) {
    let mut lines = def.splitn(2, '\n');
    let first_line = lines.next().unwrap_or(def).trim();
    let second_line = lines.next().map(str::trim).filter(|s| !s.is_empty());

    ui.add(
        Label::new(
            RichText::new(format!("{index}.  {first_line}"))
                .font(font_regular(13.4))
                .color(palette.text_primary),
        )
        .selectable(true)
        .wrap(),
    );
    if let Some(sub) = second_line {
        Frame::NONE
            .inner_margin(Margin {
                left: 18,
                right: 0,
                top: 1,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.add(
                    Label::new(
                        RichText::new(sub)
                            .font(font_regular(12.2))
                            .color(palette.text_secondary),
                    )
                    .selectable(true)
                    .wrap(),
                );
            });
    }
}

/// Abbreviates verbose English part-of-speech names cleanly (`adjective` -> `adj.`).
fn abbreviate_pos(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => String::new(),
        "adjective" | "adj" | "adj." => "adj.".to_string(),
        "noun" | "n" | "n." => "n.".to_string(),
        "verb" | "v" | "v." => "v.".to_string(),
        "adverb" | "adv" | "adv." => "adv.".to_string(),
        "preposition" | "prep" | "prep." => "prep.".to_string(),
        "conjunction" | "conj" | "conj." => "conj.".to_string(),
        "pronoun" | "pron" | "pron." => "pron.".to_string(),
        "interjection" | "interj" | "interj." => "interj.".to_string(),
        other => other.to_string(),
    }
}

/// Formats an integer with Vietnamese dot thousand separators (`142500` -> `"142.500"`).
fn format_thousands_dot(value: u64) -> String {
    let raw = value.to_string();
    let len = raw.len();
    let mut out = String::with_capacity(len + len / 3);
    for (i, ch) in raw.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push('.');
        }
        out.push(ch);
    }
    out
}

fn pet_state_label_vi(state: PetState) -> &'static str {
    match state {
        PetState::Idle => "Thư giãn",
        PetState::Walking => "Đang đi dạo",
        PetState::Sleeping => "Đang ngủ",
        PetState::Dragged => "Bị nhấc lên",
        PetState::Falling => "Đang rơi",
        PetState::Thinking => "Đang suy nghĩ",
        PetState::Speaking => "Đang nói",
        PetState::Ghost => "Chế độ Ghost",
    }
}

fn pet_state_short_vi(state: PetState) -> &'static str {
    match state {
        PetState::Idle => "Idle",
        PetState::Walking => "Đi dạo",
        PetState::Sleeping => "Ngủ",
        PetState::Dragged => "Kéo",
        PetState::Falling => "Rơi",
        PetState::Thinking => "Nghĩ",
        PetState::Speaking => "Vui",
        PetState::Ghost => "Ghost",
    }
}
