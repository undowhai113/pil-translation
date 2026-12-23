//! Vietnamese-ready typography (`NotoSans-Regular.ttf`) and Catppuccin Dark / Crisp Light themes.

use std::sync::Arc;

use egui::epaint::Shadow;
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    RichText, Stroke, TextStyle, Ui, Vec2, Visuals,
};

/// Embedded Noto Sans Regular font (full Vietnamese diacritics + IPA phonetics).
const NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");

/// Semantic color palette for Pili's Catppuccin Dark / Slate-Glass and Crisp Light themes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub bg_base: Color32,
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_subtle: Color32,
    pub border: Color32,
    pub border_accent: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent_violet: Color32,
    pub accent_violet_soft: Color32,
    pub accent_teal: Color32,
    pub accent_teal_soft: Color32,
    pub azure_blue: Color32,
    pub azure_bg_soft: Color32,
    pub azure_fg: Color32,
    pub success: Color32,
    pub success_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub gold: Color32,
    pub subtitle_bg: Color32,
}

impl ThemePalette {
    /// Polished Midnight-Sapphire Glass Dark palette harmonizing with WLOP starry artworks.
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            bg_base: Color32::from_rgb(16, 20, 34),          // #101422 Midnight Canvas
            bg_surface: Color32::from_rgb(22, 27, 45),       // #161B2D Sapphire Glass
            bg_elevated: Color32::from_rgb(31, 38, 62),      // #1F263E Elevated Slate
            bg_subtle: Color32::from_rgb(40, 48, 76),        // #28304C Hover Slate
            border: Color32::from_rgb(62, 74, 112),          // #3E4A70 Luminous Slate Rim
            border_accent: Color32::from_rgb(144, 178, 255), // Starlight Sapphire Border
            text_primary: Color32::from_rgb(236, 241, 255),  // Crisp Starlight Ink
            text_secondary: Color32::from_rgb(190, 202, 232),
            text_muted: Color32::from_rgb(138, 152, 188),
            accent_violet: Color32::from_rgb(154, 134, 255),
            accent_violet_soft: Color32::from_rgba_premultiplied(64, 52, 122, 224),
            accent_teal: Color32::from_rgb(104, 226, 212),
            accent_teal_soft: Color32::from_rgba_premultiplied(28, 78, 86, 224),
            azure_blue: Color32::from_rgb(86, 194, 255),     // Luminous Sky Azure F0
            azure_bg_soft: Color32::from_rgb(18, 42, 72),    // Deep Azure Glass Card
            azure_fg: Color32::from_rgb(196, 234, 255),      // Crisp Sky Ink
            success: Color32::from_rgb(134, 239, 172),
            success_soft: Color32::from_rgb(20, 62, 50),
            warning: Color32::from_rgb(252, 211, 77),
            warning_soft: Color32::from_rgb(72, 54, 20),
            danger: Color32::from_rgb(251, 113, 133),
            danger_soft: Color32::from_rgb(76, 28, 44),
            gold: Color32::from_rgb(250, 208, 92),
            subtitle_bg: Color32::from_rgb(12, 16, 28),
        }
    }

    /// Crisp, airy Daylight palette with strong text contrast and soft violet/Azure accents.
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            bg_base: Color32::from_rgb(244, 246, 252),       // #F4F6FC
            bg_surface: Color32::from_rgb(255, 255, 255),    // #FFFFFF
            bg_elevated: Color32::from_rgb(238, 242, 250),   // #EEF2FA
            bg_subtle: Color32::from_rgb(228, 233, 245),     // #E4E9F5
            border: Color32::from_rgb(206, 214, 232),        // #CED6E8
            border_accent: Color32::from_rgb(124, 77, 255),
            text_primary: Color32::from_rgb(26, 32, 48),     // #1A2030
            text_secondary: Color32::from_rgb(66, 76, 102),
            text_muted: Color32::from_rgb(106, 118, 146),
            accent_violet: Color32::from_rgb(112, 68, 236),
            accent_violet_soft: Color32::from_rgb(235, 228, 255),
            accent_teal: Color32::from_rgb(13, 148, 136),
            accent_teal_soft: Color32::from_rgb(214, 247, 242),
            azure_blue: Color32::from_rgb(0, 120, 212),      // Microsoft Azure Blue
            azure_bg_soft: Color32::from_rgb(232, 244, 254), // Crisp Azure light card
            azure_fg: Color32::from_rgb(0, 90, 166),
            success: Color32::from_rgb(21, 128, 61),
            success_soft: Color32::from_rgb(220, 252, 231),
            warning: Color32::from_rgb(180, 83, 9),
            warning_soft: Color32::from_rgb(254, 243, 199),
            danger: Color32::from_rgb(190, 18, 60),
            danger_soft: Color32::from_rgb(255, 228, 234),
            gold: Color32::from_rgb(217, 119, 6),
            subtitle_bg: Color32::from_rgb(18, 20, 32),
        }
    }

    /// Resolves `"light"` vs `"dark"` (defaulting to dark).
    pub fn for_theme(theme: &str) -> Self {
        if theme.trim().eq_ignore_ascii_case("light") {
            Self::light()
        } else {
            Self::dark()
        }
    }

    /// Returns `(background, foreground, display_label)` for an engine pill badge.
    pub fn engine_badge(&self, engine: &str, from_cache: bool) -> (Color32, Color32, String) {
        if from_cache {
            return (self.success_soft, self.success, "Cache ⚡".to_string());
        }
        let lower = engine.trim().to_ascii_lowercase();
        if lower.contains("azure") {
            return (
                if self.is_dark {
                    Color32::from_rgb(12, 74, 110)
                } else {
                    Color32::from_rgb(219, 239, 255)
                },
                if self.is_dark {
                    Color32::from_rgb(125, 211, 252)
                } else {
                    Color32::from_rgb(0, 96, 178)
                },
                "Azure F0".to_string(),
            );
        }
        if lower.contains("google") {
            return (
                self.accent_violet_soft,
                self.accent_violet,
                "Google Free".to_string(),
            );
        }
        if lower.contains("lingva") {
            return (
                self.accent_teal_soft,
                self.accent_teal,
                "Lingva Free".to_string(),
            );
        }
        if lower.contains("mymemory") {
            return (self.warning_soft, self.warning, "MyMemory".to_string());
        }
        if lower.contains("ollama") {
            return (
                if self.is_dark {
                    Color32::from_rgb(72, 36, 98)
                } else {
                    Color32::from_rgb(243, 232, 255)
                },
                if self.is_dark {
                    Color32::from_rgb(233, 213, 255)
                } else {
                    Color32::from_rgb(107, 33, 168)
                },
                "Ollama AI".to_string(),
            );
        }
        let label = if engine.trim().is_empty() {
            "Pili".to_string()
        } else {
            engine.trim().to_string()
        };
        (self.bg_subtle, self.text_secondary, label)
    }
}

/// Installs bundled `NotoSans-Regular.ttf` as the primary proportional font so all Vietnamese
/// diacritics (`ă â đ ê ô ơ ư ắ ệ ự...`) and IPA phonetic symbols render crisply with zero tofu,
/// while preserving `Hack` (arrows/bullets `→ ● ⇄`) and emoji icon fallbacks!
pub fn configure_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "noto_sans".to_owned(),
        Arc::new(FontData::from_static(NOTO_SANS_REGULAR)),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "noto_sans".to_owned());
        // Ensure Hack is in the proportional fallback chain so arrows/dots (→, ←, ●, ⇄) never tofu.
        if !prop.iter().any(|name| name == "Hack") {
            prop.insert(1, "Hack".to_owned());
        }
    }

    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        if !mono.iter().any(|name| name == "noto_sans") {
            let idx = usize::min(1, mono.len());
            mono.insert(idx, "noto_sans".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

/// Applies the Catppuccin Dark or Crisp Light theme, spacing, typography scale, and rounded corners.
pub fn apply_theme(ctx: &Context, theme: &str) -> ThemePalette {
    let palette = ThemePalette::for_theme(theme);

    let mut visuals = if palette.is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = palette.bg_base;
    visuals.window_fill = palette.bg_surface;
    visuals.extreme_bg_color = palette.bg_elevated;
    visuals.faint_bg_color = palette.bg_elevated;
    visuals.code_bg_color = palette.bg_elevated;
    visuals.override_text_color = Some(palette.text_primary);
    visuals.hyperlink_color = palette.azure_blue;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;

    visuals.window_corner_radius = CornerRadius::same(14);
    visuals.menu_corner_radius = CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 110 } else { 36 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 96 } else { 28 }),
    };

    visuals.selection.bg_fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(168, 130, 255, 95)
    } else {
        Color32::from_rgba_unmultiplied(112, 68, 236, 55)
    };
    visuals.selection.stroke = Stroke::new(1.2_f32, palette.accent_violet);

    visuals.widgets.noninteractive.bg_fill = palette.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = palette.bg_elevated;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = palette.bg_elevated;
    visuals.widgets.inactive.weak_bg_fill = palette.bg_elevated;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = palette.bg_subtle;
    visuals.widgets.hovered.weak_bg_fill = palette.bg_subtle;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, palette.accent_violet);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, palette.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = palette.accent_violet_soft;
    visuals.widgets.active.weak_bg_fill = palette.accent_violet_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.4_f32, palette.accent_violet);
    visuals.widgets.active.fg_stroke = Stroke::new(1.4_f32, palette.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.widgets.open.bg_fill = palette.bg_subtle;
    visuals.widgets.open.weak_bg_fill = palette.bg_subtle;
    visuals.widgets.open.bg_stroke = Stroke::new(1.2_f32, palette.accent_violet);
    visuals.widgets.open.fg_stroke = Stroke::new(1.2_f32, palette.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(8);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.window_margin = Margin::same(12);
    style.spacing.combo_width = 148.0;

    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(17.5, FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(13.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(11.8, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );

    ctx.set_style(style);
    palette
}

/// Renders a crisp rounded pill badge (used for languages, Azure F0, cache, POS, status).
pub fn pill_badge(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.8).strong());
        });
}

/// Standard rounded glass/slate card container frame.
pub fn card_frame(palette: &ThemePalette) -> Frame {
    Frame::NONE
        .fill(palette.bg_surface)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(14))
}

/// Subtle elevated sub-card container (used for dictionary boxes, source text, history rows).
pub fn subcard_frame(palette: &ThemePalette) -> Frame {
    Frame::NONE
        .fill(palette.bg_elevated)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
}

/// Styled primary accent button (violet pill with crisp white text).
pub fn primary_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fg = if palette.is_dark {
        Color32::from_rgb(18, 16, 30)
    } else {
        Color32::WHITE
    };
    egui::Button::new(RichText::new(label.to_string()).color(fg).strong())
        .fill(palette.accent_violet)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
}

/// Styled Azure sky-blue action button (for "Test kết nối Azure").
pub fn azure_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fg = if palette.is_dark {
        Color32::from_rgb(10, 22, 36)
    } else {
        Color32::WHITE
    };
    egui::Button::new(RichText::new(label.to_string()).color(fg).strong())
        .fill(palette.azure_blue)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(8))
}

/// Human-friendly Vietnamese label for common language codes (ASCII/Vietnamese only — zero CJK tofu).
pub fn language_label(code: &str) -> &'static str {
    match code.trim().to_ascii_lowercase().as_str() {
        "auto" => "Tự động (Auto)",
        "vi" => "Tiếng Việt (VI)",
        "en" => "Tiếng Anh (EN)",
        "ja" => "Tiếng Nhật (JA)",
        "ko" => "Tiếng Hàn (KO)",
        "zh-hans" | "zh" | "zh-cn" => "Tiếng Trung Giản thể (ZH)",
        "fr" => "Tiếng Pháp (FR)",
        "de" => "Tiếng Đức (DE)",
        "es" => "Tiếng Tây Ban Nha (ES)",
        _ => "Khác",
    }
}

/// Short uppercase pill tag for a language code (`en` -> `EN`).
pub fn short_lang_tag(code: &str) -> String {
    let trimmed = code.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
        "AUTO".to_string()
    } else {
        trimmed.to_ascii_uppercase()
    }
}
