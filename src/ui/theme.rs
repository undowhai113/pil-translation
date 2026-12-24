//! Vietnamese-ready typography (`NotoSans-Regular.ttf`) and cozy **Soft Frosted Pastel Glass**
//! theme system (Dark Velvet Dusk & Light Milk Pearl).

use std::sync::Arc;

use egui::epaint::Shadow;
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    Painter, Pos2, Rect, RichText, Stroke, StrokeKind, TextStyle, Ui, Vec2, Visuals,
};

/// Embedded Noto Sans Regular font (full Vietnamese diacritics + IPA phonetics).
const NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");

/// Semantic color palette for Pili's Soft Frosted Glass Dark & Light themes.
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
    /// Cozy Dark **Soft Velvet Glass** palette — warm midnight charcoal-plum with gentle
    /// sakura-rose, pastel lavender, and mint accents (calm, airy, zero harsh neon glare).
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            bg_base: Color32::from_rgb(24, 23, 34),          // #181722 Velvet Dusk Base
            bg_surface: Color32::from_rgb(32, 31, 45),       // #201F2D Soft Frosted Card
            bg_elevated: Color32::from_rgb(43, 41, 59),      // #2B293B Cozy Elevated Tile
            bg_subtle: Color32::from_rgb(56, 53, 76),        // #38354C Gentle Hover Tint
            border: Color32::from_rgb(76, 72, 102),          // #4C4866 Subtle Silk Rim
            border_accent: Color32::from_rgb(244, 158, 190), // Soft Sakura Rose Focus
            text_primary: Color32::from_rgb(249, 246, 253),  // Warm Pearl White
            text_secondary: Color32::from_rgb(206, 202, 224),
            text_muted: Color32::from_rgb(152, 147, 174),
            accent_violet: Color32::from_rgb(198, 176, 255), // Pastel Lavender
            accent_violet_soft: Color32::from_rgba_premultiplied(54, 46, 86, 204),
            accent_teal: Color32::from_rgb(138, 232, 204),   // Soft Pastel Mint
            accent_teal_soft: Color32::from_rgba_premultiplied(34, 72, 66, 204),
            azure_blue: Color32::from_rgb(112, 198, 252),    // Soft Sky Azure F0
            azure_bg_soft: Color32::from_rgb(32, 46, 70),    // Calm Translucent Azure Card
            azure_fg: Color32::from_rgb(204, 234, 255),      // Soft Sky Ink
            success: Color32::from_rgb(138, 236, 178),
            success_soft: Color32::from_rgb(32, 66, 52),
            warning: Color32::from_rgb(252, 214, 126),
            warning_soft: Color32::from_rgb(74, 58, 34),
            danger: Color32::from_rgb(252, 144, 168),
            danger_soft: Color32::from_rgb(78, 36, 52),
            gold: Color32::from_rgb(254, 216, 130),
            subtitle_bg: Color32::from_rgb(24, 23, 34),
        }
    }

    /// Airy Daylight **Milk Pearl Glass** palette — creamy porcelain frost with soft sakura
    /// and lavender pastel accents.
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            bg_base: Color32::from_rgb(247, 243, 251),
            bg_surface: Color32::from_rgb(253, 251, 255),
            bg_elevated: Color32::from_rgb(245, 240, 252),
            bg_subtle: Color32::from_rgb(236, 229, 246),
            border: Color32::from_rgb(214, 205, 230),
            border_accent: Color32::from_rgb(228, 108, 152),
            text_primary: Color32::from_rgb(38, 34, 50),
            text_secondary: Color32::from_rgb(82, 76, 104),
            text_muted: Color32::from_rgb(126, 120, 148),
            accent_violet: Color32::from_rgb(124, 92, 220),
            accent_violet_soft: Color32::from_rgb(238, 232, 255),
            accent_teal: Color32::from_rgb(22, 148, 126),
            accent_teal_soft: Color32::from_rgb(218, 248, 240),
            azure_blue: Color32::from_rgb(24, 136, 224),
            azure_bg_soft: Color32::from_rgb(232, 244, 255),
            azure_fg: Color32::from_rgb(14, 96, 174),
            success: Color32::from_rgb(26, 136, 74),
            success_soft: Color32::from_rgb(224, 250, 234),
            warning: Color32::from_rgb(184, 98, 18),
            warning_soft: Color32::from_rgb(254, 243, 206),
            danger: Color32::from_rgb(206, 46, 86),
            danger_soft: Color32::from_rgb(255, 232, 238),
            gold: Color32::from_rgb(214, 128, 16),
            subtitle_bg: Color32::from_rgb(26, 24, 36),
        }
    }

    /// Resolves `"light"` vs `"dark"` (defaulting to cozy dark soft glass).
    pub fn for_theme(theme: &str) -> Self {
        if theme.trim().eq_ignore_ascii_case("light") {
            Self::light()
        } else {
            Self::dark()
        }
    }

    /// Cute soft sakura-rose primary CTA fill color.
    pub const fn primary_fill(&self) -> Color32 {
        if self.is_dark {
            Color32::from_rgb(234, 114, 158)
        } else {
            Color32::from_rgb(224, 94, 142)
        }
    }

    /// Soft translucent fill for secondary buttons & controls.
    pub fn btn_fill(&self) -> Color32 {
        if self.is_dark {
            Color32::from_rgba_unmultiplied(48, 46, 66, 206)
        } else {
            Color32::from_rgba_unmultiplied(255, 255, 255, 232)
        }
    }

    /// Whisper-thin rim stroke for secondary buttons & chips.
    pub fn btn_rim(&self) -> Color32 {
        if self.is_dark {
            Color32::from_rgba_unmultiplied(255, 245, 252, 34)
        } else {
            self.border
        }
    }

    /// Soft translucent fill for alternative-word & tag chips.
    pub fn chip_fill(&self) -> Color32 {
        if self.is_dark {
            Color32::from_rgba_unmultiplied(52, 49, 72, 206)
        } else {
            Color32::from_rgba_unmultiplied(248, 244, 255, 232)
        }
    }

    /// Delicate hairline divider color.
    pub fn divider_color(&self) -> Color32 {
        if self.is_dark {
            Color32::from_rgba_unmultiplied(255, 244, 252, 24)
        } else {
            Color32::from_rgba_unmultiplied(192, 182, 214, 96)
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
                    Color32::from_rgba_unmultiplied(38, 86, 134, 196)
                } else {
                    Color32::from_rgb(224, 242, 255)
                },
                if self.is_dark {
                    Color32::from_rgb(206, 238, 255)
                } else {
                    Color32::from_rgb(16, 102, 182)
                },
                "Azure F0".to_string(),
            );
        }
        if lower.contains("google") {
            return (
                self.accent_violet_soft,
                if self.is_dark {
                    Color32::from_rgb(226, 214, 255)
                } else {
                    self.accent_violet
                },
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
                    Color32::from_rgba_unmultiplied(92, 58, 138, 196)
                } else {
                    Color32::from_rgb(243, 232, 255)
                },
                if self.is_dark {
                    Color32::from_rgb(236, 222, 255)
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

/// Builds a smooth, zero-banding rounded-rectangle `egui::Mesh` with per-vertex colors
/// computed by `color_fn(u, v)` where `u ∈ [0, 1]` horizontally and `v ∈ [0, 1]` vertically.
fn rounded_rect_gradient_mesh(
    rect: Rect,
    radius: f32,
    mut color_fn: impl FnMut(f32, f32) -> Color32,
) -> egui::Shape {
    let w = rect.width();
    let h = rect.height();
    if w < 2.0 || h < 2.0 {
        return egui::Shape::Noop;
    }
    let r = radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let arc_steps = 7usize;

    let mut rows: Vec<(f32, f32)> = Vec::with_capacity(arc_steps * 2 + 8);
    // Top circular corner arc
    for i in 0..=arc_steps {
        let theta = (i as f32 / arc_steps as f32) * std::f32::consts::FRAC_PI_2;
        let y = rect.top() + r * (1.0 - theta.cos());
        let inset = r * (1.0 - theta.sin());
        rows.push((y, inset));
    }

    // Smooth interior control stops between top and bottom corners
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

    // Bottom circular corner arc
    for i in 0..=arc_steps {
        let theta = (i as f32 / arc_steps as f32) * std::f32::consts::FRAC_PI_2;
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

    egui::Shape::mesh(mesh)
}

/// Builds a clean, soft **Frosted Pastel Glass** surface as a single `egui::Shape`
/// so callers can paint it directly or commit it into a background `ShapeIdx` behind
/// dynamic-height cards with zero flicker and zero harsh neon glare:
/// 1. Gentle neutral ambient drop shadow
/// 2. Smooth velvety frosted translucent body (subtle matte warmth, zero banding)
/// 3. Hair-thin soft pearl glass border (`1.0px`)
/// 4. Ultra-delicate top silk edge sheen (calm & modern — no glaring white or cyan bars)
pub fn liquid_glass_surface_shape(
    rect: Rect,
    radius: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
    elevated: bool,
) -> egui::Shape {
    let a = alpha_scale.clamp(0.0, 1.0);
    if rect.width() < 8.0 || rect.height() < 8.0 || a <= 0.01 {
        return egui::Shape::Noop;
    }
    let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let cr = CornerRadius::same(r.round() as u8);
    let mut shapes = Vec::with_capacity(16);

    // 1. Soft neutral ambient elevation shadow (NO neon blue glow!)
    if palette.is_dark {
        shapes.push(egui::Shape::rect_filled(
            rect.expand(1.5).translate(Vec2::new(0.0, 3.0)),
            CornerRadius::same((r + 1.5).round() as u8),
            Color32::from_rgba_unmultiplied(8, 7, 14, (74.0 * a).round() as u8),
        ));
    } else {
        shapes.push(egui::Shape::rect_filled(
            rect.expand(1.0).translate(Vec2::new(0.0, 2.5)),
            CornerRadius::same((r + 1.0).round() as u8),
            Color32::from_rgba_unmultiplied(46, 36, 68, (22.0 * a).round() as u8),
        ));
    }

    // 2. Smooth matte-silky frosted glass body (gentle vertical softness, zero harsh sheen)
    let is_dark = palette.is_dark;
    shapes.push(rounded_rect_gradient_mesh(rect, r, |_u, v| {
        if is_dark {
            let top_soft = (1.0 - v).powf(1.6);
            let (br, bg, bb, ba) = if elevated {
                (38.0_f32, 36.0_f32, 52.0_f32, 224.0_f32)
            } else {
                (27.0_f32, 26.0_f32, 38.0_f32, 232.0_f32)
            };
            let cr_f = br + top_soft * 10.0;
            let cg_f = bg + top_soft * 9.0;
            let cb_f = bb + top_soft * 13.0;
            let ca_f = (ba * a).clamp(0.0, 255.0);
            Color32::from_rgba_unmultiplied(
                cr_f.clamp(0.0, 255.0).round() as u8,
                cg_f.clamp(0.0, 255.0).round() as u8,
                cb_f.clamp(0.0, 255.0).round() as u8,
                ca_f.round() as u8,
            )
        } else {
            let top_soft = (1.0 - v).powf(1.5);
            let cr_f = 249.0 + top_soft * 5.0;
            let cg_f = 245.0 + top_soft * 7.0;
            let cb_f = 253.0 + top_soft * 2.0;
            let ca_f = ((if elevated { 236.0 } else { 244.0 }) * a).clamp(0.0, 255.0);
            Color32::from_rgba_unmultiplied(
                cr_f.clamp(0.0, 255.0).round() as u8,
                cg_f.clamp(0.0, 255.0).round() as u8,
                cb_f.clamp(0.0, 255.0).round() as u8,
                ca_f.round() as u8,
            )
        }
    }));

    // 3. Hair-thin delicate frosted pearl rim
    let rim_col = if palette.is_dark {
        Color32::from_rgba_unmultiplied(255, 245, 252, (38.0 * a).round() as u8)
    } else {
        Color32::from_rgba_unmultiplied(212, 202, 230, (186.0 * a).round() as u8)
    };
    shapes.push(egui::Shape::rect_stroke(
        rect,
        cr,
        Stroke::new(1.0_f32, rim_col),
        StrokeKind::Inside,
    ));

    // 4. Whisper-soft top silk highlight (barely-there modern glass feel — never harsh!)
    let crown_inset = (r * 0.85).max(12.0).min(rect.width() * 0.36);
    if rect.width() > crown_inset * 2.0 + 16.0 {
        let top_y = rect.top() + 1.0;
        let left_x = rect.left() + crown_inset;
        let right_x = rect.right() - crown_inset;
        let segs = 10usize;
        let seg_w = (right_x - left_x) / segs as f32;
        for i in 0..segs {
            let mid = (i as f32 + 0.5) / segs as f32;
            let arch = (mid * std::f32::consts::PI).sin().powf(0.8);
            let spec_a = ((if palette.is_dark { 52.0 } else { 180.0 }) * arch * a).round() as u8;
            let p0 = Pos2::new(left_x + i as f32 * seg_w, top_y);
            let p1 = Pos2::new(left_x + (i + 1) as f32 * seg_w, top_y);
            shapes.push(egui::Shape::line_segment(
                [p0, p1],
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 248, 254, spec_a),
                ),
            ));
        }
    }

    egui::Shape::Vec(shapes)
}

/// Paints a soft Frosted Pastel Glass surface onto `painter`.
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

/// Paints a whisper-subtle top silk glass edge highlight over a completed `Frame` rect.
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
    if rect.width() > inset * 2.0 + 16.0 {
        let top_y = rect.top() + 1.0;
        let lx = rect.left() + inset;
        let rx = rect.right() - inset;
        let segs = 8usize;
        let sw = (rx - lx) / segs as f32;
        for i in 0..segs {
            let mid = (i as f32 + 0.5) / segs as f32;
            let arch = (mid * std::f32::consts::PI).sin().powf(0.85);
            let sa = ((if palette.is_dark { 38.0 } else { 150.0 }) * arch * a).round() as u8;
            painter.line_segment(
                [
                    Pos2::new(lx + i as f32 * sw, top_y),
                    Pos2::new(lx + (i + 1) as f32 * sw, top_y),
                ],
                Stroke::new(
                    1.0_f32,
                    Color32::from_rgba_unmultiplied(255, 248, 254, sa),
                ),
            );
        }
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

/// Applies the Soft Frosted Glass Dark or Light theme, spacing, typography, and smooth pill radii.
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

    visuals.window_corner_radius = CornerRadius::same(18);
    visuals.menu_corner_radius = CornerRadius::same(14);
    visuals.window_stroke = Stroke::new(1.0_f32, palette.btn_rim());
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 86 } else { 24 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 74 } else { 20 }),
    };

    visuals.selection.bg_fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(234, 114, 158, 76)
    } else {
        Color32::from_rgba_unmultiplied(224, 94, 142, 48)
    };
    visuals.selection.stroke = Stroke::new(1.1_f32, palette.border_accent);

    let glass_inactive_fill = palette.btn_fill();
    let glass_hover_fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(62, 59, 84, 224)
    } else {
        Color32::from_rgba_unmultiplied(244, 238, 252, 240)
    };
    let glass_stroke = palette.btn_rim();

    visuals.widgets.noninteractive.bg_fill = palette.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = glass_inactive_fill;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, glass_stroke);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(12);

    visuals.widgets.inactive.bg_fill = glass_inactive_fill;
    visuals.widgets.inactive.weak_bg_fill = glass_inactive_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, glass_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(12);

    visuals.widgets.hovered.bg_fill = glass_hover_fill;
    visuals.widgets.hovered.weak_bg_fill = glass_hover_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.1_f32, palette.border_accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.1_f32, palette.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(12);

    visuals.widgets.active.bg_fill = palette.accent_violet_soft;
    visuals.widgets.active.weak_bg_fill = palette.accent_violet_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2_f32, palette.border_accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.2_f32, palette.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(12);

    visuals.widgets.open.bg_fill = glass_hover_fill;
    visuals.widgets.open.weak_bg_fill = glass_hover_fill;
    visuals.widgets.open.bg_stroke = Stroke::new(1.1_f32, palette.border_accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.1_f32, palette.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(12);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(8.0, 7.0);
    style.spacing.button_padding = Vec2::new(11.0, 5.5);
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

/// Renders a cute rounded capsule pill badge with subtle silk rim.
pub fn pill_badge(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    let rim = Color32::from_rgba_unmultiplied(255, 248, 254, 34);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(0.85_f32, rim))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.6).strong());
        });
}

/// Standard rounded Soft Glass card container frame.
pub fn card_frame(palette: &ThemePalette) -> Frame {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(29, 28, 41, 236)
    } else {
        Color32::from_rgba_unmultiplied(253, 250, 255, 246)
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, palette.btn_rim()))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(14))
}

/// Cozy translucent sub-card container (for settings groups, dictionary boxes, history rows).
pub fn subcard_frame(palette: &ThemePalette) -> Frame {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(39, 37, 54, 200)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 224)
    };
    let border = if palette.is_dark {
        Color32::from_rgba_unmultiplied(255, 244, 252, 28)
    } else {
        Color32::from_rgba_unmultiplied(214, 204, 230, 172)
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(11))
}

/// Styled soft sakura-rose primary capsule button.
pub fn primary_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fill = palette.primary_fill();
    let rim = Color32::from_rgba_unmultiplied(255, 246, 250, 74);
    egui::Button::new(RichText::new(label.to_string()).color(Color32::WHITE).strong())
        .fill(fill)
        .stroke(Stroke::new(0.9_f32, rim))
        .corner_radius(CornerRadius::same(12))
}

/// Styled soft sky-blue Azure action button (for "Test kết nối Azure").
pub fn azure_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(88, 178, 244, 236)
    } else {
        palette.azure_blue
    };
    let fg = if palette.is_dark {
        Color32::from_rgb(16, 24, 38)
    } else {
        Color32::WHITE
    };
    egui::Button::new(RichText::new(label.to_string()).color(fg).strong())
        .fill(fill)
        .stroke(Stroke::new(
            0.9_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 76),
        ))
        .corner_radius(CornerRadius::same(12))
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
