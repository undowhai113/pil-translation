//! Flagship 3-Mode UI Design System, Multi-Weight Vietnamese Typography (`NotoSans`),
//! 6-Layer Gaussian Feathered Glass Surfaces, and Custom Precision Controls for Pili Translator:
//! - **Obsidian Frost** (Concept A — deep smoked obsidian glass, pearl pills, mint accents)
//! - **Porcelain Milk** (Concept B — luminous pure-white frost, Apple blue controls, teal IPA)
//! - **Sakura Atelier** (Concept C — warm cream-blush frost, cocoa ink, sakura rose & sage-mint)

use std::f32::consts::{FRAC_PI_2, PI};
use std::ops::RangeInclusive;
use std::sync::Arc;

use egui::epaint::{PathShape, Shadow};
use egui::{
    Align2, Color32, Context, CornerRadius, CursorIcon, FontData, FontDefinitions, FontFamily,
    FontId, Frame, Margin, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke,
    StrokeKind, TextStyle, Ui, Vec2, Visuals,
};

use crate::ui::icons::{paint_icon, PiliIcon};

/// Embedded Noto Sans Regular font (full Vietnamese diacritics + IPA phonetics).
const NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");
/// Embedded Noto Sans Bold font (crisp titles, headwords, active segmented labels).
const NOTO_SANS_BOLD: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Bold.ttf");
/// Embedded Noto Sans Italic font (editorial part-of-speech & bilingual example quotes).
const NOTO_SANS_ITALIC: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Italic.ttf");

/// Default frosted glass opacity when not explicitly overridden by user settings.
pub const DEFAULT_PALETTE_GLASS_OPACITY: f32 = 0.88;

/// The three flagship visual design modes of Pili Translator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiThemeMode {
    Obsidian,
    Porcelain,
    Sakura,
}

impl UiThemeMode {
    /// Parses a persisted config string (including legacy `"dark"` / `"light"` aliases).
    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "porcelain" | "light" | "milk" | "porcelain_milk" => Self::Porcelain,
            "sakura" | "atelier" | "sakura_atelier" | "blush" => Self::Sakura,
            "obsidian" | "dark" | "obsidian_frost" => Self::Obsidian,
            _ => Self::Obsidian,
        }
    }

    /// Canonical persisted identifier (`"obsidian"`, `"porcelain"`, `"sakura"`).
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Obsidian => "obsidian",
            Self::Porcelain => "porcelain",
            Self::Sakura => "sakura",
        }
    }

    /// Full user-facing theme display name.
    pub const fn display_name(&self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidian Frost",
            Self::Porcelain => "Porcelain Milk",
            Self::Sakura => "Sakura Atelier",
        }
    }

    /// Compact pill / switcher label.
    pub const fn short_label(&self) -> &'static str {
        match self {
            Self::Obsidian => "Obsidian",
            Self::Porcelain => "Porcelain",
            Self::Sakura => "Sakura",
        }
    }

    /// Cycles cleanly across the 3 modes.
    pub const fn next(&self) -> Self {
        match self {
            Self::Obsidian => Self::Porcelain,
            Self::Porcelain => Self::Sakura,
            Self::Sakura => Self::Obsidian,
        }
    }

    /// Returns all 3 flagship modes in canonical order.
    pub const fn all() -> [Self; 3] {
        [Self::Obsidian, Self::Porcelain, Self::Sakura]
    }
}

/// Complete semantic color & surface token set for Pili's 3-Mode Flagship Design System.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePalette {
    pub mode: UiThemeMode,
    pub glass_opacity: f32,
    pub is_dark: bool,

    // Core backgrounds (includes both legacy `bg_base`/`bg_surface` and semantic `bg_primary`/`bg_secondary`)
    pub bg_base: Color32,
    pub bg_primary: Color32,
    pub bg_surface: Color32,
    pub bg_secondary: Color32,
    pub bg_elevated: Color32,
    pub bg_subtle: Color32,
    pub surface_tint: Color32,
    pub sidebar_bg: Color32,
    pub card_bg: Color32,

    // Borders & focus rings
    pub border: Color32,
    pub border_accent: Color32,
    pub border_focus: Color32,

    // Typography inks
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,

    // Primary & signature accents
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_mint: Color32,
    pub accent_rose: Color32,
    pub accent_violet: Color32,
    pub accent_violet_soft: Color32,
    pub accent_teal: Color32,
    pub accent_teal_soft: Color32,

    // Engine / status semantics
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
    pub selection_tint: Color32,

    // Flagship component tokens (segmented controls, tags, unboxed icons, pill toggles)
    pub segmented_track: Color32,
    pub segmented_active_bg: Color32,
    pub segmented_active_fg: Color32,
    pub tag_bg: Color32,
    pub tag_fg: Color32,
    pub icon_idle: Color32,
    pub icon_hover_bg: Color32,
    pub icon_active_bg: Color32,
    pub toggle_on: Color32,
    pub toggle_off: Color32,
}

impl ThemePalette {
    /// **Concept A — Obsidian Frost**: deep smoked glass `#14161B`, crisp `#F4F6FA` ink,
    /// pearl-white active segmented pill, mint `#6EE7B7` IPA / toggles / active status dots.
    pub fn obsidian() -> Self {
        let bg_primary = Color32::from_rgb(20, 22, 27); // #14161B
        let bg_secondary = Color32::from_rgb(26, 29, 36); // #1A1D24
        let border_focus = Color32::from_rgb(110, 231, 183); // #6EE7B7
        let accent_mint = Color32::from_rgb(110, 231, 183); // #6EE7B7
        let accent_rose = Color32::from_rgb(244, 158, 188);

        Self {
            mode: UiThemeMode::Obsidian,
            glass_opacity: DEFAULT_PALETTE_GLASS_OPACITY,
            is_dark: true,

            bg_base: bg_primary,
            bg_primary,
            bg_surface: bg_secondary,
            bg_secondary,
            bg_elevated: Color32::from_rgb(34, 38, 48), // #222630
            bg_subtle: Color32::from_rgb(44, 49, 61),   // #2C313D
            surface_tint: Color32::from_rgba_unmultiplied(20, 22, 27, 226),
            sidebar_bg: Color32::from_rgb(18, 20, 25), // #121419
            card_bg: Color32::from_rgb(26, 29, 36),    // #1A1D24

            border: Color32::from_rgba_premultiplied(28, 32, 40, 44), // Whisper smoked glass rim
            border_accent: border_focus,
            border_focus,

            text_primary: Color32::from_rgb(244, 246, 250), // #F4F6FA
            text_secondary: Color32::from_rgb(168, 177, 194), // #A8B1C2
            text_muted: Color32::from_rgb(116, 125, 144),   // #747D90

            accent: accent_mint,
            accent_hover: Color32::from_rgb(142, 240, 200),
            accent_soft: Color32::from_rgb(24, 43, 39),
            accent_mint,
            accent_rose,
            accent_violet: Color32::from_rgb(165, 180, 252),
            accent_violet_soft: Color32::from_rgb(31, 34, 52),
            accent_teal: accent_mint,
            accent_teal_soft: Color32::from_rgb(24, 43, 39),

            azure_blue: Color32::from_rgb(96, 165, 250),
            azure_bg_soft: Color32::from_rgb(25, 36, 54),
            azure_fg: Color32::from_rgb(191, 219, 254),
            success: accent_mint,
            success_soft: Color32::from_rgb(22, 44, 38),
            warning: Color32::from_rgb(252, 211, 77),
            warning_soft: Color32::from_rgb(46, 38, 24),
            danger: Color32::from_rgb(251, 113, 133),
            danger_soft: Color32::from_rgb(48, 24, 34),
            gold: Color32::from_rgb(253, 224, 71),
            subtitle_bg: Color32::from_rgb(20, 22, 27),
            selection_tint: Color32::from_rgba_premultiplied(34, 72, 58, 76),

            segmented_track: Color32::from_rgb(31, 35, 44),        // #1F232C smoked track
            segmented_active_bg: Color32::from_rgb(242, 244, 248), // #F2F4F8 pearl white
            segmented_active_fg: Color32::from_rgb(20, 22, 27),    // #14161B deep obsidian
            tag_bg: Color32::from_rgb(34, 38, 48),                 // #222630 smoked tag pill
            tag_fg: Color32::from_rgb(212, 219, 232),
            icon_idle: Color32::from_rgb(168, 178, 196),
            icon_hover_bg: Color32::from_rgba_premultiplied(22, 25, 32, 36),
            icon_active_bg: Color32::from_rgb(44, 50, 62), // #2C323E active smoked circle
            toggle_on: accent_mint,
            toggle_off: Color32::from_rgb(48, 54, 66),
        }
    }

    /// **Concept B — Porcelain Milk**: luminous pure-white frosted card `#FAFBFE`, rich slate ink
    /// `#181A20`, cool mist segmented track `#EAEFF6` + elevated `#FFFFFF` active pill,
    /// Apple blue `#3B82F6` toggles/sliders/rings, soft teal `#0F8B8D` IPA.
    pub fn porcelain() -> Self {
        let bg_primary = Color32::from_rgb(243, 246, 250); // #F3F6FA airy studio base
        let bg_secondary = Color32::from_rgb(250, 251, 254); // #FAFBFE porcelain frosted card
        let accent_blue = Color32::from_rgb(59, 130, 246); // #3B82F6 Apple blue
        let accent_teal = Color32::from_rgb(15, 139, 141); // #0F8B8D soft teal IPA

        Self {
            mode: UiThemeMode::Porcelain,
            glass_opacity: 0.94,
            is_dark: false,

            bg_base: bg_primary,
            bg_primary,
            bg_surface: bg_secondary,
            bg_secondary,
            bg_elevated: Color32::from_rgb(255, 255, 255),
            bg_subtle: Color32::from_rgb(236, 241, 248),
            surface_tint: Color32::from_rgba_unmultiplied(250, 251, 254, 244),
            sidebar_bg: Color32::from_rgb(244, 247, 251), // #F4F7FB
            card_bg: Color32::from_rgb(255, 255, 255),    // #FFFFFF

            border: Color32::from_rgba_unmultiplied(15, 23, 42, 23), // rgba(15,23,42,0.09)
            border_accent: accent_blue,
            border_focus: accent_blue,

            text_primary: Color32::from_rgb(24, 26, 32),   // #181A20
            text_secondary: Color32::from_rgb(82, 92, 109), // #525C6D
            text_muted: Color32::from_rgb(136, 147, 165),   // #8893A5

            accent: accent_blue,
            accent_hover: Color32::from_rgb(37, 99, 235),
            accent_soft: Color32::from_rgb(230, 240, 254), // #E6F0FE
            accent_mint: accent_teal,
            accent_rose: Color32::from_rgb(225, 107, 140),
            accent_violet: Color32::from_rgb(99, 102, 241),
            accent_violet_soft: Color32::from_rgb(238, 242, 255),
            accent_teal,
            accent_teal_soft: Color32::from_rgb(227, 245, 245),

            azure_blue: accent_blue,
            azure_bg_soft: Color32::from_rgb(232, 241, 254),
            azure_fg: Color32::from_rgb(29, 78, 216),
            success: Color32::from_rgb(22, 163, 74),
            success_soft: Color32::from_rgb(220, 252, 231),
            warning: Color32::from_rgb(217, 119, 6),
            warning_soft: Color32::from_rgb(254, 243, 199),
            danger: Color32::from_rgb(225, 29, 72),
            danger_soft: Color32::from_rgb(255, 228, 230),
            gold: Color32::from_rgb(217, 119, 6),
            subtitle_bg: Color32::from_rgb(24, 26, 32),
            selection_tint: Color32::from_rgba_unmultiplied(59, 130, 246, 48),

            segmented_track: Color32::from_rgb(234, 239, 246), // #EAEFF6
            segmented_active_bg: Color32::from_rgb(255, 255, 255), // #FFFFFF
            segmented_active_fg: Color32::from_rgb(24, 26, 32), // #181A20
            tag_bg: Color32::from_rgb(232, 239, 249),          // #E8EFF9
            tag_fg: Color32::from_rgb(46, 71, 104),            // #2E4768
            icon_idle: Color32::from_rgb(86, 97, 115),
            icon_hover_bg: Color32::from_rgba_unmultiplied(15, 23, 42, 14),
            icon_active_bg: Color32::from_rgb(230, 240, 254),
            toggle_on: accent_blue,
            toggle_off: Color32::from_rgb(203, 213, 225),
        }
    }

    /// **Concept C — Sakura Atelier**: warm cream-blush frosted card `#FCF4F2`, warm cocoa ink
    /// `#2B2024`, soft sakura rose `#E28296` focus/accents, blush pills `#F8DFE4` (`#7A3144` text),
    /// sage-mint `#4E9979` IPA, warm rose-taupe border `rgba(196,150,156,0.30)`.
    pub fn sakura() -> Self {
        let bg_primary = Color32::from_rgb(247, 236, 234); // #F7ECEA warm rose-cream base
        let bg_secondary = Color32::from_rgb(252, 244, 242); // #FCF4F2 cream-blush card
        let accent_rose = Color32::from_rgb(226, 130, 150); // #E28296 sakura rose
        let accent_sage = Color32::from_rgb(78, 153, 121); // #4E9979 sage-mint IPA
        let blush_pill = Color32::from_rgb(248, 223, 228); // #F8DFE4
        let blush_ink = Color32::from_rgb(122, 49, 68); // #7A3144

        Self {
            mode: UiThemeMode::Sakura,
            glass_opacity: 0.94,
            is_dark: false,

            bg_base: bg_primary,
            bg_primary,
            bg_surface: bg_secondary,
            bg_secondary,
            bg_elevated: Color32::from_rgb(255, 253, 252),
            bg_subtle: Color32::from_rgb(243, 228, 226),
            surface_tint: Color32::from_rgba_unmultiplied(252, 244, 242, 244),
            sidebar_bg: Color32::from_rgb(246, 233, 231), // #F6E9E7
            card_bg: Color32::from_rgb(255, 251, 249),    // #FFFBF9

            border: Color32::from_rgba_unmultiplied(196, 146, 156, 128), // Delicate dusty-rose rim
            border_accent: accent_rose,
            border_focus: accent_rose,

            text_primary: Color32::from_rgb(43, 32, 36),    // #2B2024 warm cocoa
            text_secondary: Color32::from_rgb(115, 92, 99), // #735C63
            text_muted: Color32::from_rgb(158, 134, 141),   // #9E868D

            accent: accent_rose,
            accent_hover: Color32::from_rgb(213, 107, 130),
            accent_soft: blush_pill,
            accent_mint: accent_sage,
            accent_rose,
            accent_violet: Color32::from_rgb(169, 107, 153),
            accent_violet_soft: Color32::from_rgb(245, 230, 240),
            accent_teal: accent_sage,
            accent_teal_soft: Color32::from_rgb(228, 243, 236),

            azure_blue: Color32::from_rgb(91, 137, 196),
            azure_bg_soft: Color32::from_rgb(233, 240, 250),
            azure_fg: Color32::from_rgb(49, 89, 143),
            success: Color32::from_rgb(62, 142, 106),
            success_soft: Color32::from_rgb(227, 244, 236),
            warning: Color32::from_rgb(196, 123, 43),
            warning_soft: Color32::from_rgb(253, 240, 223),
            danger: Color32::from_rgb(201, 74, 103),
            danger_soft: Color32::from_rgb(252, 229, 234),
            gold: Color32::from_rgb(200, 136, 43),
            subtitle_bg: Color32::from_rgb(43, 32, 36),
            selection_tint: Color32::from_rgba_unmultiplied(226, 130, 150, 56),

            segmented_track: Color32::from_rgb(242, 228, 227), // #F2E4E3
            segmented_active_bg: blush_pill,                   // #F8DFE4
            segmented_active_fg: blush_ink,                    // #7A3144
            tag_bg: blush_pill,                                // #F8DFE4
            tag_fg: blush_ink,                                 // #7A3144
            icon_idle: Color32::from_rgb(122, 96, 104),
            icon_hover_bg: Color32::from_rgba_unmultiplied(226, 130, 150, 48),
            icon_active_bg: Color32::from_rgb(246, 216, 223), // #F6D8DF crisp soft sakura blush
            toggle_on: accent_rose,
            toggle_off: Color32::from_rgb(223, 205, 208),
        }
    }

    /// Backwards-compatible dark preset (`Obsidian Frost`).
    pub fn dark() -> Self {
        Self::obsidian()
    }

    /// Backwards-compatible light preset (`Porcelain Milk`).
    pub fn light() -> Self {
        Self::porcelain()
    }

    /// Constructs the palette for a specific `UiThemeMode`.
    pub fn from_mode(mode: UiThemeMode) -> Self {
        match mode {
            UiThemeMode::Obsidian => Self::obsidian(),
            UiThemeMode::Porcelain => Self::porcelain(),
            UiThemeMode::Sakura => Self::sakura(),
        }
    }

    /// Constructs the palette for a `UiThemeMode` with a custom glass opacity (`0.35..=1.0`).
    pub fn from_mode_and_opacity(mode: UiThemeMode, glass_opacity: f32) -> Self {
        Self::from_mode(mode).with_glass_opacity(glass_opacity)
    }

    /// Resolves `"obsidian"` / `"dark"`, `"porcelain"` / `"light"`, or `"sakura"` / `"atelier"`.
    pub fn from_theme_name(theme: &str) -> Self {
        Self::from_mode(UiThemeMode::from_str_lossy(theme))
    }

    /// Resolves a theme name alongside a user-configured glass opacity (`0.35..=1.0`).
    pub fn from_theme_name_and_opacity(theme: &str, glass_opacity: f32) -> Self {
        Self::from_mode_and_opacity(UiThemeMode::from_str_lossy(theme), glass_opacity)
    }

    /// Backwards-compatible alias for `from_theme_name`.
    pub fn for_theme(theme: &str) -> Self {
        Self::from_theme_name(theme)
    }

    /// Returns a copy of this palette tuned to a specific `glass_opacity` (`0.35..=1.0`).
    pub fn with_glass_opacity(mut self, glass_opacity: f32) -> Self {
        let op = glass_opacity.clamp(0.35, 1.0);
        self.glass_opacity = op;
        let [r, g, b, _] = self.bg_surface.to_srgba_unmultiplied();
        let a = match self.mode {
            UiThemeMode::Obsidian => (250.0 * op).clamp(90.0, 252.0).round() as u8,
            UiThemeMode::Porcelain | UiThemeMode::Sakura => {
                (255.0 * (0.14 + 0.86 * op)).clamp(115.0, 254.0).round() as u8
            }
        };
        self.surface_tint = Color32::from_rgba_unmultiplied(r, g, b, a);
        self
    }

    /// Theme-matched primary CTA fill color.
    pub fn primary_fill(&self) -> Color32 {
        match self.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(110, 231, 183),
            UiThemeMode::Porcelain => Color32::from_rgb(59, 130, 246),
            UiThemeMode::Sakura => Color32::from_rgb(226, 130, 150),
        }
    }

    /// Soft translucent fill for secondary buttons & controls.
    pub fn btn_fill(&self) -> Color32 {
        match self.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(33, 37, 46),
            UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(255, 255, 255, 236),
            UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(255, 252, 250, 236),
        }
    }

    /// Whisper-thin rim stroke for secondary buttons, cards & chips.
    pub fn btn_rim(&self) -> Color32 {
        self.border
    }

    /// Soft tonal fill for alternative-word & synonym tag chips.
    pub fn chip_fill(&self) -> Color32 {
        self.tag_bg
    }

    /// Delicate hairline divider color.
    pub fn divider_color(&self) -> Color32 {
        match self.mode {
            UiThemeMode::Obsidian => Color32::from_rgba_premultiplied(20, 23, 30, 34),
            UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(15, 23, 42, 18),
            UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(196, 146, 156, 86),
        }
    }

    /// Returns `(background, foreground, display_label)` for an engine pill badge.
    pub fn engine_badge(&self, engine: &str, from_cache: bool) -> (Color32, Color32, String) {
        if from_cache {
            return (self.success_soft, self.success, "Cache ⚡".to_string());
        }
        let lower = engine.trim().to_ascii_lowercase();
        if lower.contains("azure") {
            return (self.azure_bg_soft, self.azure_fg, "Azure F0".to_string());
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
                self.accent_violet_soft,
                self.accent_violet,
                "Ollama AI".to_string(),
            );
        }
        let label = if engine.trim().is_empty() {
            "Pili".to_string()
        } else {
            engine.trim().to_string()
        };
        (self.tag_bg, self.tag_fg, label)
    }
}

/// Computes the glass fill color at vertical fraction `v ∈ [0, 1]` for the active theme.
fn glass_body_color(palette: &ThemePalette, v: f32, alpha_scale: f32, elevated: bool) -> Color32 {
    let a = alpha_scale.clamp(0.0, 1.0);
    let op = palette.glass_opacity.clamp(0.35, 1.0);
    let top_soft = (1.0 - v.clamp(0.0, 1.0)).powf(1.55);

    match palette.mode {
        UiThemeMode::Obsidian => {
            // Deep smoked obsidian glass #14161B with subtle upper sheen
            let (br, bg, bb) = if elevated {
                (26.0_f32, 29.0_f32, 36.0_f32)
            } else {
                (20.0_f32, 22.0_f32, 27.0_f32)
            };
            let cr = br + top_soft * 9.0;
            let cg = bg + top_soft * 10.0;
            let cb = bb + top_soft * 12.0;
            let base_a = if elevated { 242.0 } else { 248.0 } * op;
            Color32::from_rgba_unmultiplied(
                cr.clamp(0.0, 255.0).round() as u8,
                cg.clamp(0.0, 255.0).round() as u8,
                cb.clamp(0.0, 255.0).round() as u8,
                (base_a * a).clamp(0.0, 255.0).round() as u8,
            )
        }
        UiThemeMode::Porcelain => {
            // Luminous pure-white frosted card #FAFBFE
            let (br, bg, bb) = if elevated {
                (252.0_f32, 253.0_f32, 255.0_f32)
            } else {
                (248.0_f32, 250.0_f32, 253.0_f32)
            };
            let cr = br + top_soft * 3.0;
            let cg = bg + top_soft * 3.0;
            let cb = bb + top_soft * 2.0;
            let base_a = 255.0 * (0.14 + 0.86 * op);
            Color32::from_rgba_unmultiplied(
                cr.clamp(0.0, 255.0).round() as u8,
                cg.clamp(0.0, 255.0).round() as u8,
                cb.clamp(0.0, 255.0).round() as u8,
                (base_a * a).clamp(0.0, 255.0).round() as u8,
            )
        }
        UiThemeMode::Sakura => {
            // Warm cream-blush frosted card #FBF2F0 (delicate separation from cream paper)
            let (br, bg, bb) = if elevated {
                (252.0_f32, 243.0_f32, 241.0_f32)
            } else {
                (250.0_f32, 239.0_f32, 237.0_f32)
            };
            let cr = br + top_soft * 3.0;
            let cg = bg + top_soft * 4.0;
            let cb = bb + top_soft * 4.0;
            let base_a = 255.0 * (0.14 + 0.86 * op);
            Color32::from_rgba_unmultiplied(
                cr.clamp(0.0, 255.0).round() as u8,
                cg.clamp(0.0, 255.0).round() as u8,
                cb.clamp(0.0, 255.0).round() as u8,
                (base_a * a).clamp(0.0, 255.0).round() as u8,
            )
        }
    }
}

/// Hairline card rim color matching the 3 approved mockups.
fn glass_rim_color(palette: &ThemePalette, alpha_scale: f32) -> Color32 {
    let a = alpha_scale.clamp(0.0, 1.0);
    match palette.mode {
        UiThemeMode::Obsidian => Color32::from_rgba_premultiplied(
            (28.0 * a).round() as u8,
            (32.0 * a).round() as u8,
            (40.0 * a).round() as u8,
            (44.0 * a).round() as u8,
        ),
        UiThemeMode::Porcelain => {
            Color32::from_rgba_unmultiplied(15, 23, 42, (23.0 * a).round() as u8)
        }
        UiThemeMode::Sakura => {
            Color32::from_rgba_unmultiplied(196, 146, 156, (128.0 * a).round() as u8)
        }
    }
}

/// Appends a 6-layer Gaussian feathered ambient drop shadow behind `rect`.
fn push_gaussian_drop_shadow(
    shapes: &mut Vec<Shape>,
    rect: Rect,
    radius: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
) {
    let a = alpha_scale.clamp(0.0, 1.0);
    let (sr, sg, sb, peak_a): (u8, u8, u8, f32) = match palette.mode {
        UiThemeMode::Obsidian => (4, 6, 12, 86.0),
        UiThemeMode::Porcelain => (20, 32, 54, 24.0),
        UiThemeMode::Sakura => (76, 44, 56, 30.0),
    };

    // 6 soft concentric feathered shadow shells (outermost -> innermost)
    const LAYERS: [(f32, f32, f32); 6] = [
        (11.5, 7.5, 0.05),
        (8.8, 5.8, 0.08),
        (6.4, 4.2, 0.12),
        (4.2, 2.8, 0.17),
        (2.3, 1.6, 0.23),
        (0.9, 0.8, 0.28),
    ];

    for (expand, dy, weight) in LAYERS {
        let layer_a = (peak_a * weight * a).round() as u8;
        if layer_a == 0 {
            continue;
        }
        shapes.push(Shape::rect_filled(
            rect.expand(expand).translate(Vec2::new(0.0, dy)),
            CornerRadius::same((radius + expand * 0.85).clamp(0.0, 255.0).round() as u8),
            Color32::from_rgba_unmultiplied(sr, sg, sb, layer_a),
        ));
    }
}

/// Appends a whisper-soft `1px` specular top-edge sheen along `[left_x, right_x]` at `top_y`.
fn push_top_specular_edge(
    shapes: &mut Vec<Shape>,
    left_x: f32,
    right_x: f32,
    top_y: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
) {
    let span = right_x - left_x;
    if span < 14.0 {
        return;
    }
    let a = alpha_scale.clamp(0.0, 1.0);
    let segs = 10usize;
    let seg_w = span / segs as f32;
    for i in 0..segs {
        let mid = (i as f32 + 0.5) / segs as f32;
        let arch = (mid * PI).sin().powf(0.8);
        let col = match palette.mode {
            UiThemeMode::Obsidian => {
                // Properly scaled premultiplied tint (r,g,b <= a) — subtle smoked highlight, never glaring gray
                let f = arch * a;
                let sa = (42.0 * f).round() as u8;
                if sa == 0 {
                    continue;
                }
                Color32::from_rgba_premultiplied(
                    (34.0 * f).round() as u8,
                    (38.0 * f).round() as u8,
                    (46.0 * f).round() as u8,
                    sa.max((46.0 * f).round() as u8),
                )
            }
            UiThemeMode::Porcelain => {
                let sa = (212.0 * arch * a).round() as u8;
                if sa == 0 {
                    continue;
                }
                Color32::from_rgba_unmultiplied(255, 255, 255, sa)
            }
            UiThemeMode::Sakura => {
                let sa = (196.0 * arch * a).round() as u8;
                if sa == 0 {
                    continue;
                }
                Color32::from_rgba_unmultiplied(255, 252, 250, sa)
            }
        };
        shapes.push(Shape::line_segment(
            [
                Pos2::new(left_x + i as f32 * seg_w, top_y),
                Pos2::new(left_x + (i + 1) as f32 * seg_w, top_y),
            ],
            Stroke::new(1.0_f32, col),
        ));
    }
}

/// Builds a smooth, zero-banding rounded-rectangle `egui::Mesh` with per-vertex colors
/// computed by `color_fn(u, v)` where `u ∈ [0, 1]` horizontally and `v ∈ [0, 1]` vertically.
fn rounded_rect_gradient_mesh(
    rect: Rect,
    radius: f32,
    mut color_fn: impl FnMut(f32, f32) -> Color32,
) -> Shape {
    let w = rect.width();
    let h = rect.height();
    if w < 2.0 || h < 2.0 {
        return Shape::Noop;
    }
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let arc_steps = 7usize;

    let mut rows: Vec<(f32, f32)> = Vec::with_capacity(arc_steps * 2 + 8);
    for i in 0..=arc_steps {
        let theta = (i as f32 / arc_steps as f32) * FRAC_PI_2;
        let y = rect.top() + r * (1.0 - theta.cos());
        let inset = r * (1.0 - theta.sin());
        rows.push((y, inset));
    }

    let mid_min = rect.top() + r + 1.0;
    let mid_max = rect.bottom() - r - 1.0;
    if mid_max > mid_min {
        for frac in [0.25_f32, 0.50_f32, 0.75_f32] {
            let y = rect.top() + h * frac;
            if y > mid_min && y < mid_max {
                rows.push((y, 0.0));
            }
        }
    }

    for i in 0..=arc_steps {
        let theta = (i as f32 / arc_steps as f32) * FRAC_PI_2;
        let y = rect.bottom() - r * (1.0 - theta.sin());
        let inset = r * (1.0 - theta.cos());
        rows.push((y, inset));
    }

    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.reserve(rows.len() * 3);
    let mid_x = rect.center().x;

    for &(y, inset) in &rows {
        let v = ((y - rect.top()) / h).clamp(0.0, 1.0);
        let lx = (rect.left() + inset).min(mid_x);
        let rx = (rect.right() - inset).max(mid_x);
        let lu = ((lx - rect.left()) / w).clamp(0.0, 1.0);
        let ru = ((rx - rect.left()) / w).clamp(0.0, 1.0);

        for (x, u) in [(lx, lu), (mid_x, 0.5_f32), (rx, ru)] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(x, y),
                uv: egui::epaint::WHITE_UV,
                color: color_fn(u, v),
            });
        }
    }

    for row_idx in 0..rows.len().saturating_sub(1) {
        let r0 = (row_idx * 3) as u32;
        let r1 = ((row_idx + 1) * 3) as u32;
        mesh.add_triangle(r0, r0 + 1, r1 + 1);
        mesh.add_triangle(r0, r1 + 1, r1);
        mesh.add_triangle(r0 + 1, r0 + 2, r1 + 2);
        mesh.add_triangle(r0 + 1, r1 + 2, r1 + 1);
    }

    Shape::mesh(mesh)
}

/// Builds a flagship **Frosted Glass Surface** as a single `egui::Shape`:
/// 1. 6-layer Gaussian feathered ambient drop shadow
/// 2. Smooth velvety frosted translucent glass body (`glass_opacity` aware)
/// 3. Whisper-thin hairline border (`1.0px` inside stroke)
/// 4. Subtle `1.0px` top specular edge highlight
pub fn liquid_glass_surface_shape(
    rect: Rect,
    radius: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
    elevated: bool,
) -> Shape {
    let a = alpha_scale.clamp(0.0, 1.0);
    if rect.width() < 8.0 || rect.height() < 8.0 || a <= 0.01 {
        return Shape::Noop;
    }
    let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let cr = CornerRadius::same(r.round() as u8);
    let mut shapes = Vec::with_capacity(20);

    // 1. 6-layer Gaussian feathered ambient drop shadow
    push_gaussian_drop_shadow(&mut shapes, rect, r, palette, a);

    // 2. Smooth frosted glass body
    let pal = *palette;
    shapes.push(rounded_rect_gradient_mesh(rect, r, |_u, v| {
        glass_body_color(&pal, v, a, elevated)
    }));

    // 3. Hairline glass rim
    let rim_col = glass_rim_color(palette, a);
    shapes.push(Shape::rect_stroke(
        rect,
        cr,
        Stroke::new(1.0_f32, rim_col),
        StrokeKind::Inside,
    ));

    // 4. Subtle top specular highlight
    let crown_inset = (r * 0.85).max(12.0).min(rect.width() * 0.36);
    push_top_specular_edge(
        &mut shapes,
        rect.left() + crown_inset,
        rect.right() - crown_inset,
        rect.top() + 1.0,
        palette,
        a,
    );

    Shape::Vec(shapes)
}

/// Builds a frosted glass popover card with an optional upward-pointing speech caret
/// (for Sakura Atelier's docked translation popover matching `concept_c_pet_and_snip_popover.png`).
/// When `caret_x` is `None`, delegates cleanly to `liquid_glass_surface_shape`.
pub fn liquid_glass_card_with_caret_shape(
    rect: Rect,
    radius: f32,
    caret_x: Option<f32>,
    palette: &ThemePalette,
    alpha_scale: f32,
) -> Shape {
    let Some(raw_cx) = caret_x else {
        return liquid_glass_surface_shape(rect, radius, palette, alpha_scale, false);
    };
    let a = alpha_scale.clamp(0.0, 1.0);
    if rect.width() < 36.0 || rect.height() < 16.0 || a <= 0.01 {
        return Shape::Noop;
    }
    let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let caret_hw = 8.5_f32;
    let caret_h = 7.5_f32;
    let min_cx = rect.left() + r + caret_hw + 6.0;
    let max_cx = rect.right() - r - caret_hw - 6.0;
    if max_cx <= min_cx {
        return liquid_glass_surface_shape(rect, radius, palette, alpha_scale, false);
    }
    let cx = raw_cx.clamp(min_cx, max_cx);

    let mut shapes = Vec::with_capacity(24);

    // 1. 6-layer feathered ambient drop shadow behind the card
    push_gaussian_drop_shadow(&mut shapes, rect, r, palette, a);

    // 2. Smooth frosted glass card body + seamless upward caret fill
    let pal = *palette;
    shapes.push(rounded_rect_gradient_mesh(rect, r, |_u, v| {
        glass_body_color(&pal, v, a, false)
    }));

    let top_fill = glass_body_color(palette, 0.0, a, false);
    // Overlap base 1.0px inside top edge for zero-seam caret union
    let caret_poly = vec![
        Pos2::new(cx - caret_hw, rect.top() + 1.0),
        Pos2::new(cx - 1.4, rect.top() - caret_h + 1.0),
        Pos2::new(cx, rect.top() - caret_h),
        Pos2::new(cx + 1.4, rect.top() - caret_h + 1.0),
        Pos2::new(cx + caret_hw, rect.top() + 1.0),
    ];
    shapes.push(Shape::convex_polygon(caret_poly, top_fill, Stroke::NONE));

    // 3. Single continuous perimeter hairline stroke tracing card + caret (no seam across base!)
    let inset_rect = rect.shrink(0.5);
    let ir = (r - 0.5).max(1.0);
    let arc_steps = 7usize;
    let mut border_pts = Vec::with_capacity(arc_steps * 4 + 12);

    // Top-right segment -> top-right arc
    border_pts.push(Pos2::new(cx + caret_hw, inset_rect.top()));
    let tr_c = Pos2::new(inset_rect.right() - ir, inset_rect.top() + ir);
    for i in 0..=arc_steps {
        let ang = -FRAC_PI_2 + (i as f32 / arc_steps as f32) * FRAC_PI_2;
        border_pts.push(Pos2::new(tr_c.x + ir * ang.cos(), tr_c.y + ir * ang.sin()));
    }
    // Bottom-right arc
    let br_c = Pos2::new(inset_rect.right() - ir, inset_rect.bottom() - ir);
    for i in 0..=arc_steps {
        let ang = (i as f32 / arc_steps as f32) * FRAC_PI_2;
        border_pts.push(Pos2::new(br_c.x + ir * ang.cos(), br_c.y + ir * ang.sin()));
    }
    // Bottom-left arc
    let bl_c = Pos2::new(inset_rect.left() + ir, inset_rect.bottom() - ir);
    for i in 0..=arc_steps {
        let ang = FRAC_PI_2 + (i as f32 / arc_steps as f32) * FRAC_PI_2;
        border_pts.push(Pos2::new(bl_c.x + ir * ang.cos(), bl_c.y + ir * ang.sin()));
    }
    // Top-left arc
    let tl_c = Pos2::new(inset_rect.left() + ir, inset_rect.top() + ir);
    for i in 0..=arc_steps {
        let ang = PI + (i as f32 / arc_steps as f32) * FRAC_PI_2;
        border_pts.push(Pos2::new(tl_c.x + ir * ang.cos(), tl_c.y + ir * ang.sin()));
    }
    // Up and over the caret peak (gently rounded apex)
    border_pts.push(Pos2::new(cx - caret_hw, inset_rect.top()));
    border_pts.push(Pos2::new(cx - 1.4, rect.top() - caret_h + 1.1));
    border_pts.push(Pos2::new(cx, rect.top() - caret_h + 0.3));
    border_pts.push(Pos2::new(cx + 1.4, rect.top() - caret_h + 1.1));

    shapes.push(Shape::Path(PathShape::closed_line(
        border_pts,
        Stroke::new(1.0_f32, glass_rim_color(palette, a)),
    )));

    // 4. Whisper specular edge on left and right flanking top segments
    let crown_inset = (r * 0.85).max(12.0);
    push_top_specular_edge(
        &mut shapes,
        rect.left() + crown_inset,
        cx - caret_hw - 4.0,
        rect.top() + 1.0,
        palette,
        a * 0.85,
    );
    push_top_specular_edge(
        &mut shapes,
        cx + caret_hw + 4.0,
        rect.right() - crown_inset,
        rect.top() + 1.0,
        palette,
        a * 0.85,
    );

    Shape::Vec(shapes)
}

/// Paints a flagship Frosted Glass surface onto `painter`.
#[allow(clippy::too_many_arguments)]
pub fn paint_liquid_glass_surface(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
    elevated: bool,
) {
    painter.add(liquid_glass_surface_shape(
        rect,
        radius,
        palette,
        alpha_scale,
        elevated,
    ));
}

/// Paints a whisper-subtle top glass edge sheen over a completed `Frame` rect.
pub fn decorate_liquid_glass_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
) {
    let a = alpha_scale.clamp(0.0, 1.0);
    if rect.width() < 28.0 || rect.height() < 16.0 || a <= 0.01 {
        return;
    }
    let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let inset = (r * 0.85).max(12.0).min(rect.width() * 0.36);
    let mut shapes = Vec::with_capacity(10);
    push_top_specular_edge(
        &mut shapes,
        rect.left() + inset,
        rect.right() - inset,
        rect.top() + 1.0,
        palette,
        a * 0.8,
    );
    painter.add(Shape::Vec(shapes));
}

/// Installs bundled multi-weight `NotoSans` (`Regular`, `Bold`, `Italic`) so all Vietnamese
/// diacritics (`ă â đ ê ô ơ ư ắ ệ ự...`) and IPA phonetic symbols render crisply across every
/// typographic weight, preserving `Hack` (`→ ● ⇄ ↵`) and emoji fallbacks.
pub fn configure_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "noto_sans".to_owned(),
        Arc::new(FontData::from_static(NOTO_SANS_REGULAR)),
    );
    fonts.font_data.insert(
        "noto_sans_bold".to_owned(),
        Arc::new(FontData::from_static(NOTO_SANS_BOLD)),
    );
    fonts.font_data.insert(
        "noto_sans_italic".to_owned(),
        Arc::new(FontData::from_static(NOTO_SANS_ITALIC)),
    );

    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "noto_sans".to_owned());
        if !prop.iter().any(|name| name == "Hack") {
            prop.insert(1, "Hack".to_owned());
        }
    }

    let prop_fallbacks: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_else(|| vec!["noto_sans".to_owned()]);

    let mut bold_chain = Vec::with_capacity(prop_fallbacks.len() + 1);
    bold_chain.push("noto_sans_bold".to_owned());
    bold_chain.extend(prop_fallbacks.iter().cloned());
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("bold")), bold_chain);

    let mut italic_chain = Vec::with_capacity(prop_fallbacks.len() + 1);
    italic_chain.push("noto_sans_italic".to_owned());
    italic_chain.extend(prop_fallbacks);
    fonts
        .families
        .insert(FontFamily::Name(Arc::from("italic")), italic_chain);

    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        if !mono.iter().any(|name| name == "noto_sans") {
            let idx = usize::min(1, mono.len());
            mono.insert(idx, "noto_sans".to_owned());
        }
    }

    ctx.set_fonts(fonts);
}

/// Proportional Regular `NotoSans` font helper.
#[inline]
pub fn font_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

/// True-weight Bold `NotoSans-Bold` font helper (falls back to Regular + Hack + Emoji).
#[inline]
pub fn font_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("bold")))
}

/// True-weight Italic `NotoSans-Italic` font helper (falls back to Regular + Hack + Emoji).
#[inline]
pub fn font_italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(Arc::from("italic")))
}

/// Applies the selected 3-mode theme (`obsidian` / `porcelain` / `sakura`) with default opacity.
pub fn apply_theme(ctx: &Context, theme: &str) -> ThemePalette {
    let palette = ThemePalette::from_theme_name(theme);
    apply_palette(ctx, palette)
}

/// Applies the selected 3-mode theme with an explicit `glass_opacity` (`0.35..=1.0`).
pub fn apply_theme_with_opacity(ctx: &Context, theme: &str, glass_opacity: f32) -> ThemePalette {
    let palette = ThemePalette::from_theme_name_and_opacity(theme, glass_opacity);
    apply_palette(ctx, palette)
}

/// Applies a resolved `ThemePalette` onto `egui::Context` visuals and typography styles.
pub fn apply_palette(ctx: &Context, palette: ThemePalette) -> ThemePalette {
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
    visuals.hyperlink_color = palette.accent;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;

    visuals.window_corner_radius = CornerRadius::same(16);
    visuals.menu_corner_radius = CornerRadius::same(12);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.border);
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 82 } else { 22 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 72 } else { 18 }),
    };

    visuals.selection.bg_fill = palette.selection_tint;
    visuals.selection.stroke = Stroke::new(1.1_f32, palette.border_focus);

    let inactive_fill = palette.btn_fill();
    let hover_fill = match palette.mode {
        UiThemeMode::Obsidian => Color32::from_rgb(38, 43, 54),
        UiThemeMode::Porcelain => Color32::from_rgb(241, 245, 251),
        UiThemeMode::Sakura => Color32::from_rgb(249, 232, 235),
    };
    let active_fill = palette.accent_soft;
    let rim = palette.border;

    visuals.widgets.noninteractive.bg_fill = palette.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = inactive_fill;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, rim);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(10);

    visuals.widgets.inactive.bg_fill = inactive_fill;
    visuals.widgets.inactive.weak_bg_fill = inactive_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, rim);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);

    visuals.widgets.hovered.bg_fill = hover_fill;
    visuals.widgets.hovered.weak_bg_fill = hover_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.05_f32, palette.border_focus);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.05_f32, palette.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);

    visuals.widgets.active.bg_fill = active_fill;
    visuals.widgets.active.weak_bg_fill = active_fill;
    visuals.widgets.active.bg_stroke = Stroke::new(1.15_f32, palette.border_focus);
    visuals.widgets.active.fg_stroke = Stroke::new(1.15_f32, palette.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);

    visuals.widgets.open.bg_fill = hover_fill;
    visuals.widgets.open.weak_bg_fill = hover_fill;
    visuals.widgets.open.bg_stroke = Stroke::new(1.05_f32, palette.border_focus);
    visuals.widgets.open.fg_stroke = Stroke::new(1.05_f32, palette.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(10);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.button_padding = Vec2::new(11.0, 5.5);
    style.spacing.window_margin = Margin::same(12);
    style.spacing.combo_width = 152.0;

    style.text_styles.insert(TextStyle::Heading, font_bold(17.5));
    style.text_styles.insert(TextStyle::Body, font_regular(14.0));
    style
        .text_styles
        .insert(TextStyle::Button, font_regular(13.0));
    style
        .text_styles
        .insert(TextStyle::Small, font_regular(11.8));
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new(13.0, FontFamily::Monospace),
    );

    ctx.set_style(style);
    palette
}

// ============================================================================
// Flagship Custom Controls (`icon_button`, `pill_toggle`, `sleek_slider`, `segmented_control`)
// ============================================================================

/// Linearly blends two sRGB colors by `t ∈ [0.0, 1.0]` using unmultiplied channels.
fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let [ar, ag, ab, aa] = a.to_srgba_unmultiplied();
    let [br, bg, bb, ba] = b.to_srgba_unmultiplied();
    let mix = |x: u8, y: u8| -> u8 { (x as f32 + (y as f32 - x as f32) * t).round() as u8 };
    Color32::from_rgba_unmultiplied(mix(ar, br), mix(ag, bg), mix(ab, bb), mix(aa, ba))
}

/// Unboxed hairline vector icon button with smooth subtle hover/active tint and crisp tooltip.
/// Idle state is completely borderless and transparent (zero clunky button boxes).
pub fn icon_button(
    ui: &mut Ui,
    icon: PiliIcon,
    box_size: f32,
    icon_size: f32,
    active: bool,
    tooltip: &str,
    palette: &ThemePalette,
) -> Response {
    let (rect, mut response) = ui.allocate_exact_size(Vec2::splat(box_size), Sense::click());
    response = response.on_hover_cursor(CursorIcon::PointingHand);
    if !tooltip.is_empty() {
        response = response.on_hover_text(tooltip);
    }

    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let pressed = response.is_pointer_button_down_on();
        let hover_t = ui.ctx().animate_bool_with_time(
            response.id.with("hover"),
            hovered || active || pressed,
            0.12,
        );
        let corner = CornerRadius::same((box_size * 0.30).clamp(6.0, 12.0).round() as u8);

        if active || pressed {
            ui.painter()
                .rect_filled(rect, corner, palette.icon_active_bg);
        } else if hover_t > 0.01 {
            let bg = if palette.is_dark {
                Color32::from_rgba_premultiplied(
                    (palette.icon_hover_bg.r() as f32 * hover_t).round() as u8,
                    (palette.icon_hover_bg.g() as f32 * hover_t).round() as u8,
                    (palette.icon_hover_bg.b() as f32 * hover_t).round() as u8,
                    (palette.icon_hover_bg.a() as f32 * hover_t).round() as u8,
                )
            } else {
                let [r, g, b, a] = palette.icon_hover_bg.to_srgba_unmultiplied();
                Color32::from_rgba_unmultiplied(r, g, b, (a as f32 * hover_t).round() as u8)
            };
            ui.painter().rect_filled(rect, corner, bg);
        }

        let active_icon_col = match palette.mode {
            UiThemeMode::Obsidian => palette.text_primary,
            UiThemeMode::Porcelain => palette.accent,
            UiThemeMode::Sakura => palette.tag_fg,
        };
        let icon_col = if active {
            active_icon_col
        } else {
            lerp_color(palette.icon_idle, palette.text_primary, hover_t)
        };

        paint_icon(ui.painter(), rect.center(), icon_size, icon, icon_col);
    }

    response
}

/// Flagship 40×22 pill toggle switch with smooth animated white shadowed circle thumb.
/// Matches Concept A (mint on-state), Concept B (Apple blue on-state), and Concept C (sakura rose).
pub fn pill_toggle(ui: &mut Ui, value: &mut bool, palette: &ThemePalette) -> Response {
    let size = Vec2::new(40.0, 22.0);
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    response = response.on_hover_cursor(CursorIcon::PointingHand);

    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }

    if ui.is_rect_visible(rect) {
        let t = ui.ctx().animate_bool_with_time(response.id, *value, 0.14);
        let radius = rect.height() * 0.5;
        let track_color = lerp_color(palette.toggle_off, palette.toggle_on, t);

        ui.painter().rect_filled(
            rect,
            CornerRadius::same(radius.round() as u8),
            track_color,
        );

        // Subtle inner track rim (makes Obsidian off-state crisp & intentional)
        let rim = if palette.is_dark {
            if *value {
                Color32::from_rgba_premultiplied(32, 42, 40, 44)
            } else {
                Color32::from_rgba_premultiplied(28, 32, 40, 44)
            }
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, if *value { 16 } else { 22 })
        };
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(radius.round() as u8),
            Stroke::new(0.85_f32, rim),
            StrokeKind::Inside,
        );

        let thumb_r = 8.5_f32;
        let travel_min = rect.left() + radius;
        let travel_max = rect.right() - radius;
        let thumb_x = travel_min + (travel_max - travel_min) * t;
        let thumb_c = Pos2::new(thumb_x, rect.center().y);

        // 2-layer soft thumb shadow
        ui.painter().circle_filled(
            Pos2::new(thumb_c.x, thumb_c.y + 1.4),
            thumb_r + 0.6,
            Color32::from_rgba_unmultiplied(0, 0, 0, if palette.is_dark { 48 } else { 24 }),
        );
        ui.painter().circle_filled(
            Pos2::new(thumb_c.x, thumb_c.y + 0.6),
            thumb_r + 0.2,
            Color32::from_rgba_unmultiplied(0, 0, 0, if palette.is_dark { 36 } else { 20 }),
        );
        ui.painter().circle_filled(thumb_c, thumb_r, Color32::WHITE);
    }

    response
}

/// Precision thin 4px track slider with active filled left segment and smooth 14px circular thumb.
/// Matches Concept A (pearl-white fill), Concept B (Apple blue fill), and Concept C (sakura rose).
pub fn sleek_slider(
    ui: &mut Ui,
    value: &mut f32,
    range: RangeInclusive<f32>,
    width: f32,
    palette: &ThemePalette,
) -> Response {
    let min_v = *range.start();
    let max_v = *range.end();
    let span = (max_v - min_v).max(f32::EPSILON);

    let desired = Vec2::new(width.max(48.0), 22.0);
    let (rect, mut response) = ui.allocate_exact_size(desired, Sense::click_and_drag());
    response = response.on_hover_cursor(CursorIcon::PointingHand);

    let thumb_pad = 8.0_f32;
    let track_left = rect.left() + thumb_pad;
    let track_right = (rect.right() - thumb_pad).max(track_left + 1.0);
    let track_w = track_right - track_left;

    if (response.clicked() || response.dragged()) && response.interact_pointer_pos().is_some() {
        if let Some(pos) = response.interact_pointer_pos() {
            let norm = ((pos.x - track_left) / track_w).clamp(0.0, 1.0);
            let next_val = min_v + norm * span;
            if (next_val - *value).abs() > 1e-4 {
                *value = next_val;
                response.mark_changed();
            }
        }
    }

    if ui.is_rect_visible(rect) {
        let norm = ((*value - min_v) / span).clamp(0.0, 1.0);
        let cy = rect.center().y;
        let track_h = 4.0_f32;
        let track_rect = Rect::from_min_max(
            Pos2::new(track_left, cy - track_h * 0.5),
            Pos2::new(track_right, cy + track_h * 0.5),
        );

        let track_inactive = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(44, 49, 61),
            UiThemeMode::Porcelain => Color32::from_rgb(224, 231, 240),
            UiThemeMode::Sakura => Color32::from_rgb(234, 218, 217),
        };
        let track_active = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(226, 232, 240), // Crisp pearl-silver fill
            UiThemeMode::Porcelain => palette.accent,                  // Apple blue #3B82F6
            UiThemeMode::Sakura => palette.accent_rose,                // Soft sakura rose
        };

        // Inactive full track
        ui.painter()
            .rect_filled(track_rect, CornerRadius::same(2), track_inactive);

        // Filled active left segment
        let thumb_x = track_left + norm * track_w;
        if thumb_x > track_left + 0.5 {
            let active_rect = Rect::from_min_max(
                Pos2::new(track_left, cy - track_h * 0.5),
                Pos2::new(thumb_x, cy + track_h * 0.5),
            );
            ui.painter()
                .rect_filled(active_rect, CornerRadius::same(2), track_active);
        }

        // Smooth shadowed circular thumb (14px resting -> 15.5px hovered/dragged)
        let active_scale = ui.ctx().animate_bool_with_time(
            response.id.with("thumb"),
            response.hovered() || response.dragged(),
            0.10,
        );
        let thumb_r = 7.0 + active_scale * 0.75;
        let thumb_c = Pos2::new(thumb_x, cy);

        ui.painter().circle_filled(
            Pos2::new(thumb_c.x, thumb_c.y + 1.8),
            thumb_r + 1.0,
            Color32::from_rgba_unmultiplied(0, 0, 0, if palette.is_dark { 58 } else { 22 }),
        );
        ui.painter().circle_filled(
            Pos2::new(thumb_c.x, thumb_c.y + 0.8),
            thumb_r + 0.4,
            Color32::from_rgba_unmultiplied(0, 0, 0, if palette.is_dark { 42 } else { 18 }),
        );
        ui.painter().circle_filled(thumb_c, thumb_r, Color32::WHITE);
        let thumb_rim = if palette.is_dark {
            Color32::from_rgba_premultiplied(40, 44, 52, 56)
        } else {
            Color32::from_rgba_unmultiplied(15, 23, 42, 32)
        };
        ui.painter()
            .circle_stroke(thumb_c, thumb_r, Stroke::new(0.85_f32, thumb_rim));
    }

    response
}

/// Rounded pill segmented control with a single smoothly sliding elevated active segment.
/// Matches Concept A (pearl pill on dark track), Concept B (elevated white pill on mist track),
/// and Concept C (soft sakura-blush pill with rose hairline on warm cream track).
/// Returns `true` when `*selected` changes.
pub fn segmented_control(
    ui: &mut Ui,
    selected: &mut usize,
    labels: &[&str],
    palette: &ThemePalette,
) -> bool {
    if labels.is_empty() {
        return false;
    }
    let pad = 3.0_f32;
    let height = 30.0_f32;
    let seg_pad_x = 12.5_f32;
    let font_active = font_bold(12.4);
    let font_idle = font_regular(12.4);

    // Measure every segment using bold font so layout width never shifts on selection change.
    let seg_widths: Vec<f32> = labels
        .iter()
        .map(|label| {
            let galley = ui.painter().layout_no_wrap(
                (*label).to_owned(),
                font_active.clone(),
                palette.segmented_active_fg,
            );
            (galley.size().x + seg_pad_x * 2.0).max(58.0)
        })
        .collect();

    let total_w: f32 = seg_widths.iter().sum::<f32>() + pad * 2.0;
    let (track_rect, track_resp) =
        ui.allocate_exact_size(Vec2::new(total_w, height), Sense::hover());

    // Precompute segment rects inside track
    let mut seg_rects = Vec::with_capacity(labels.len());
    let mut cursor_x = track_rect.left() + pad;
    for &w in &seg_widths {
        seg_rects.push(Rect::from_min_size(
            Pos2::new(cursor_x, track_rect.top() + pad),
            Vec2::new(w, height - pad * 2.0),
        ));
        cursor_x += w;
    }

    // Track clicks & hover across individual segments
    let mut changed = false;
    let mut hovered_idx: Option<usize> = None;
    for (idx, &seg_rect) in seg_rects.iter().enumerate() {
        let seg_id = track_resp.id.with(("seg", idx));
        let seg_resp = ui
            .interact(seg_rect, seg_id, Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if seg_resp.hovered() {
            hovered_idx = Some(idx);
        }
        if seg_resp.clicked() && *selected != idx {
            *selected = idx;
            changed = true;
        }
    }

    if ui.is_rect_visible(track_rect) {
        let outer_r = (height * 0.5).round() as u8;
        let inner_r = ((height - pad * 2.0) * 0.5).round() as u8;

        // 1. Outer segmented pill track
        ui.painter().rect_filled(
            track_rect,
            CornerRadius::same(outer_r),
            palette.segmented_track,
        );
        let track_rim = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgba_premultiplied(28, 32, 40, 44),
            UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(15, 23, 42, 16),
            UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(196, 146, 156, 94),
        };
        ui.painter().rect_stroke(
            track_rect,
            CornerRadius::same(outer_r),
            Stroke::new(0.85_f32, track_rim),
            StrokeKind::Inside,
        );

        // 2. Smoothly animated active pill geometry
        let active_idx = (*selected).min(seg_rects.len() - 1);
        let target = seg_rects[active_idx];
        let anim_x = ui.ctx().animate_value_with_time(
            track_resp.id.with("active_x"),
            target.left() - track_rect.left(),
            0.14,
        );
        let anim_w = ui.ctx().animate_value_with_time(
            track_resp.id.with("active_w"),
            target.width(),
            0.14,
        );
        let pill_rect = Rect::from_min_size(
            Pos2::new(track_rect.left() + anim_x, target.top()),
            Vec2::new(anim_w, target.height()),
        );

        // Soft lift shadow under active pill on Porcelain (matches Concept B)
        if palette.mode == UiThemeMode::Porcelain {
            ui.painter().rect_filled(
                pill_rect.translate(Vec2::new(0.0, 1.2)),
                CornerRadius::same(inner_r),
                Color32::from_rgba_unmultiplied(15, 23, 42, 18),
            );
        }

        ui.painter().rect_filled(
            pill_rect,
            CornerRadius::same(inner_r),
            palette.segmented_active_bg,
        );

        let active_rim = match palette.mode {
            UiThemeMode::Obsidian => Color32::from_rgb(232, 236, 244),
            UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(15, 23, 42, 16),
            UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(226, 130, 150, 156),
        };
        ui.painter().rect_stroke(
            pill_rect,
            CornerRadius::same(inner_r),
            Stroke::new(0.9_f32, active_rim),
            StrokeKind::Inside,
        );

        // 3. Segment labels (crisp bold active text, calm secondary inactive text)
        let selected_now = (*selected).min(seg_rects.len() - 1);
        for (idx, (&seg_rect, &label)) in seg_rects.iter().zip(labels.iter()).enumerate() {
            let is_active = idx == selected_now;
            let is_hov = hovered_idx == Some(idx);
            let fg = if is_active {
                palette.segmented_active_fg
            } else if is_hov {
                palette.text_primary
            } else {
                palette.text_secondary
            };
            let font = if is_active {
                font_active.clone()
            } else {
                font_idle.clone()
            };
            ui.painter()
                .text(seg_rect.center(), Align2::CENTER_CENTER, label, font, fg);
        }
    }

    changed
}

// ============================================================================
// Standard Surface Frames & Badges (tuned for all 3 modes)
// ============================================================================

/// Renders a clean tonal capsule pill badge (`EN → VI`, synonym tags, status chips).
pub fn pill_badge(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).font(font_bold(11.4)));
        });
}

/// Standard rounded Frosted Glass card container frame.
pub fn card_frame(palette: &ThemePalette) -> Frame {
    Frame::NONE
        .fill(palette.surface_tint)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(14))
}

/// Grouped translucent sub-card container (for settings groups, quota meter, history rows).
pub fn subcard_frame(palette: &ThemePalette) -> Frame {
    let fill = match palette.mode {
        UiThemeMode::Obsidian => Color32::from_rgb(24, 27, 34),
        UiThemeMode::Porcelain => Color32::from_rgba_unmultiplied(255, 255, 255, 242),
        UiThemeMode::Sakura => Color32::from_rgba_unmultiplied(255, 252, 250, 234),
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(12))
}

/// Styled primary capsule button respecting all 3 themes (readable ink contrast guaranteed).
pub fn primary_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fill = palette.primary_fill();
    let fg = match palette.mode {
        UiThemeMode::Obsidian => Color32::from_rgb(16, 22, 26),
        UiThemeMode::Porcelain | UiThemeMode::Sakura => Color32::WHITE,
    };
    let rim = if palette.is_dark {
        Stroke::NONE
    } else {
        Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 64))
    };
    egui::Button::new(RichText::new(label.to_string()).color(fg).font(font_bold(13.0)))
        .fill(fill)
        .stroke(rim)
        .corner_radius(CornerRadius::same(10))
}

/// Styled Azure action button (for "Test kết nối Azure").
pub fn azure_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fill = palette.azure_blue;
    let fg = if palette.is_dark {
        Color32::from_rgb(15, 22, 34)
    } else {
        Color32::WHITE
    };
    let rim = if palette.is_dark {
        Stroke::NONE
    } else {
        Stroke::new(0.85_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 64))
    };
    egui::Button::new(RichText::new(label.to_string()).color(fg).font(font_bold(12.8)))
        .fill(fill)
        .stroke(rim)
        .corner_radius(CornerRadius::same(10))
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
