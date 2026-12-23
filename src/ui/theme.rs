//! Vietnamese-ready typography (`NotoSans-Regular.ttf`) and Apple-inspired **Liquid Glass**
//! translucent crystal theme system (Dark Smoked Crystal & Light Porcelain Crystal).

use std::sync::Arc;

use egui::epaint::Shadow;
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin,
    Painter, Pos2, Rect, RichText, Stroke, StrokeKind, TextStyle, Ui, Vec2, Visuals,
};

/// Embedded Noto Sans Regular font (full Vietnamese diacritics + IPA phonetics).
const NOTO_SANS_REGULAR: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");

/// Semantic color palette for Pili's Liquid Glass Dark & Crisp Liquid Light themes.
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
    /// Luminous Dark **Liquid Glass** smoked-crystal palette with specular ice-white & liquid-cyan accents.
    pub const fn dark() -> Self {
        Self {
            is_dark: true,
            bg_base: Color32::from_rgb(13, 18, 32),          // #0D1220 Deep Crystal Backdrop
            bg_surface: Color32::from_rgb(20, 27, 46),       // #141B2E Frosted Glass Panel
            bg_elevated: Color32::from_rgb(30, 39, 64),      // #1E2740 Elevated Glass Tile
            bg_subtle: Color32::from_rgb(42, 54, 86),        // #2A3656 Hover Crystal Tint
            border: Color32::from_rgb(84, 106, 152),         // #546A98 Glass Refraction Rim
            border_accent: Color32::from_rgb(154, 214, 255), // Luminous Liquid Ice Rim
            text_primary: Color32::from_rgb(244, 248, 255),  // Pure Crystal White
            text_secondary: Color32::from_rgb(198, 214, 242),
            text_muted: Color32::from_rgb(144, 162, 198),
            accent_violet: Color32::from_rgb(132, 198, 255), // Liquid Sapphire-Ice Accent
            accent_violet_soft: Color32::from_rgba_premultiplied(52, 114, 186, 196),
            accent_teal: Color32::from_rgb(112, 238, 224),
            accent_teal_soft: Color32::from_rgba_premultiplied(28, 92, 102, 206),
            azure_blue: Color32::from_rgb(88, 200, 255),     // Luminous Liquid Azure F0
            azure_bg_soft: Color32::from_rgb(18, 46, 78),    // Translucent Azure Crystal Card
            azure_fg: Color32::from_rgb(210, 240, 255),      // Crisp Ice Sky Ink
            success: Color32::from_rgb(134, 244, 184),
            success_soft: Color32::from_rgb(20, 68, 56),
            warning: Color32::from_rgb(255, 220, 108),
            warning_soft: Color32::from_rgb(76, 58, 24),
            danger: Color32::from_rgb(255, 126, 146),
            danger_soft: Color32::from_rgb(82, 30, 46),
            gold: Color32::from_rgb(254, 218, 112),
            subtitle_bg: Color32::from_rgb(12, 18, 32),
        }
    }

    /// Airy Daylight **Liquid Glass** porcelain-crystal palette with soft refraction edges.
    pub const fn light() -> Self {
        Self {
            is_dark: false,
            bg_base: Color32::from_rgb(236, 242, 252),
            bg_surface: Color32::from_rgb(250, 252, 255),
            bg_elevated: Color32::from_rgb(238, 245, 255),
            bg_subtle: Color32::from_rgb(224, 235, 250),
            border: Color32::from_rgb(188, 206, 232),
            border_accent: Color32::from_rgb(56, 142, 248),
            text_primary: Color32::from_rgb(18, 26, 42),
            text_secondary: Color32::from_rgb(56, 70, 98),
            text_muted: Color32::from_rgb(98, 114, 146),
            accent_violet: Color32::from_rgb(26, 122, 242),
            accent_violet_soft: Color32::from_rgb(218, 238, 255),
            accent_teal: Color32::from_rgb(13, 148, 136),
            accent_teal_soft: Color32::from_rgb(210, 246, 240),
            azure_blue: Color32::from_rgb(0, 120, 212),
            azure_bg_soft: Color32::from_rgb(228, 244, 255),
            azure_fg: Color32::from_rgb(0, 90, 166),
            success: Color32::from_rgb(21, 128, 61),
            success_soft: Color32::from_rgb(218, 250, 230),
            warning: Color32::from_rgb(180, 83, 9),
            warning_soft: Color32::from_rgb(254, 243, 199),
            danger: Color32::from_rgb(190, 18, 60),
            danger_soft: Color32::from_rgb(255, 228, 234),
            gold: Color32::from_rgb(217, 119, 6),
            subtitle_bg: Color32::from_rgb(16, 22, 36),
        }
    }

    /// Resolves `"light"` vs `"dark"` (defaulting to dark Liquid Glass).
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
                    Color32::from_rgba_unmultiplied(24, 108, 168, 195)
                } else {
                    Color32::from_rgb(219, 239, 255)
                },
                if self.is_dark {
                    Color32::from_rgb(214, 244, 255)
                } else {
                    Color32::from_rgb(0, 96, 178)
                },
                "Azure F0".to_string(),
            );
        }
        if lower.contains("google") {
            return (
                self.accent_violet_soft,
                if self.is_dark {
                    Color32::from_rgb(220, 240, 255)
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
                    Color32::from_rgba_unmultiplied(92, 54, 146, 195)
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

    // Smooth interior optical control stops between top and bottom corners
    let mid_min = rect.top() + r + 1.0;
    let mid_max = rect.bottom() - r - 1.0;
    if mid_max > mid_min {
        for frac in [0.22_f32, 0.40_f32, 0.62_f32, 0.82_f32] {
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
        // Left half quad
        mesh.add_triangle(r0, r0 + 1, r1 + 1);
        mesh.add_triangle(r0, r1 + 1, r1);
        // Right half quad
        mesh.add_triangle(r0 + 1, r0 + 2, r1 + 2);
        mesh.add_triangle(r0 + 1, r1 + 2, r1 + 1);
    }

    egui::Shape::mesh(mesh)
}

/// Builds a genuine multi-layer **Liquid Glass** optical crystal surface as a single `egui::Shape`
/// so callers can either paint it directly or place it into a reserved background `ShapeIdx`
/// (`let slot = ui.painter().add(Shape::Noop); ... ui.painter().set(slot, shape);`) behind
/// dynamic-height widgets with zero flicker!
///
/// Uses a smooth vertex-interpolated rounded-rectangle `Mesh` for zero-banding optical gradients:
/// 1. Soft outer ambient depth shadow + subtle ice-cyan Fresnel outer bloom
/// 2. Smoothly graded translucent smoked-crystal (dark) or porcelain-ice (light) glass slab
/// 3. Silky top domed crystal specular glaze + gentle bottom aquatic caustic tint
/// 4. Crisp outer Fresnel glass refraction border + subtle inner crystal bevel
/// 5. Tapered pure-white top specular crown highlight + cool liquid-aqua bottom caustic bounce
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
    let mut shapes = Vec::with_capacity(32);

    // 1. Subtle outer ambient depth shadow & soft refraction bloom
    if palette.is_dark {
        shapes.push(egui::Shape::rect_filled(
            rect.expand(1.5).translate(Vec2::new(0.0, 2.5)),
            CornerRadius::same((r + 1.5).round() as u8),
            Color32::from_rgba_unmultiplied(3, 6, 16, (96.0 * a).round() as u8),
        ));
        shapes.push(egui::Shape::rect_stroke(
            rect.expand(1.0),
            CornerRadius::same((r + 1.0).round() as u8),
            Stroke::new(
                1.8_f32,
                Color32::from_rgba_unmultiplied(120, 198, 255, (30.0 * a).round() as u8),
            ),
            StrokeKind::Outside,
        ));
    } else {
        shapes.push(egui::Shape::rect_filled(
            rect.expand(1.0).translate(Vec2::new(0.0, 2.0)),
            CornerRadius::same((r + 1.0).round() as u8),
            Color32::from_rgba_unmultiplied(30, 56, 104, (24.0 * a).round() as u8),
        ));
    }

    // 2. Smooth vertex-interpolated Liquid Glass optical crystal body + domed sheen + aqua caustic
    let is_dark = palette.is_dark;
    shapes.push(rounded_rect_gradient_mesh(rect, r, |u, v| {
        // Horizontal arch peaks softly in the middle for curved 3D glass refraction
        let h_dome = 1.0 - ((u - 0.5).abs() * 2.0).powf(1.8) * 0.25;
        if is_dark {
            // Smooth top glossy sheen (peaks at top, melts seamlessly into deep obsidian-sapphire)
            let top_glaze = (1.0 - (v / 0.42).min(1.0)).powf(2.1) * h_dome;
            // Gentle cool liquid-aqua refraction near bottom edge
            let bot_caustic = ((v - 0.68).max(0.0) / 0.32).powf(1.8) * h_dome;

            let (br, bg, bb, ba) = if elevated {
                (22.0_f32, 33.0_f32, 58.0_f32, 198.0_f32)
            } else {
                (12.0_f32, 20.0_f32, 38.0_f32, 214.0_f32)
            };

            let cr_f = br + top_glaze * 42.0 + bot_caustic * 8.0;
            let cg_f = bg + top_glaze * 54.0 + bot_caustic * 28.0;
            let cb_f = bb + top_glaze * 70.0 + bot_caustic * 44.0;
            let ca_f = (ba + top_glaze * 16.0).min(238.0) * a;
            Color32::from_rgba_unmultiplied(
                cr_f.clamp(0.0, 255.0).round() as u8,
                cg_f.clamp(0.0, 255.0).round() as u8,
                cb_f.clamp(0.0, 255.0).round() as u8,
                ca_f.clamp(0.0, 255.0).round() as u8,
            )
        } else {
            let top_glaze = (1.0 - (v / 0.45).min(1.0)).powf(1.9) * h_dome;
            let bot_tint = ((v - 0.65).max(0.0) / 0.35).powf(1.7);
            let cr_f = 244.0 + top_glaze * 11.0 - bot_tint * 8.0;
            let cg_f = 248.0 + top_glaze * 7.0 - bot_tint * 3.0;
            let cb_f = 255.0_f32;
            let ca_f = ((if elevated { 226.0 } else { 238.0 }) + top_glaze * 10.0).min(250.0) * a;
            Color32::from_rgba_unmultiplied(
                cr_f.clamp(0.0, 255.0).round() as u8,
                cg_f.clamp(0.0, 255.0).round() as u8,
                cb_f.clamp(0.0, 255.0).round() as u8,
                ca_f.clamp(0.0, 255.0).round() as u8,
            )
        }
    }));

    // 3. Crisp outer Fresnel glass refraction border
    let rim_col = if palette.is_dark {
        Color32::from_rgba_unmultiplied(214, 236, 255, (92.0 * a).round() as u8)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, (224.0 * a).round() as u8)
    };
    shapes.push(egui::Shape::rect_stroke(
        rect,
        cr,
        Stroke::new(1.15_f32, rim_col),
        StrokeKind::Inside,
    ));

    // 4. Luminous tapered top specular crown highlight + cool liquid-aqua bottom caustic bounce
    let crown_inset = (r * 0.72).max(10.0).min(rect.width() * 0.35);
    if rect.width() > crown_inset * 2.0 + 12.0 {
        let top_y = rect.top() + 1.0;
        let left_x = rect.left() + crown_inset;
        let right_x = rect.right() - crown_inset;
        let segs = 12usize;
        let seg_w = (right_x - left_x) / segs as f32;
        for i in 0..segs {
            let mid = (i as f32 + 0.5) / segs as f32;
            let arch = (mid * std::f32::consts::PI).sin().powf(0.62);
            let spec_a = ((if palette.is_dark { 200.0 } else { 245.0 }) * arch * a).round() as u8;
            let p0 = Pos2::new(left_x + i as f32 * seg_w, top_y);
            let p1 = Pos2::new(left_x + (i + 1) as f32 * seg_w, top_y);
            shapes.push(egui::Shape::line_segment(
                [p0, p1],
                Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, spec_a)),
            ));
        }

        let bot_y = rect.bottom() - 1.0;
        let bot_inset = (r * 0.9).max(14.0).min(rect.width() * 0.38);
        if rect.width() > bot_inset * 2.0 + 12.0 {
            let bl = rect.left() + bot_inset;
            let br = rect.right() - bot_inset;
            let bseg_w = (br - bl) / 8.0;
            for i in 0..8 {
                let mid = (i as f32 + 0.5) / 8.0;
                let arch = (mid * std::f32::consts::PI).sin();
                let ca = ((if palette.is_dark { 116.0 } else { 88.0 }) * arch * a).round() as u8;
                let p0 = Pos2::new(bl + i as f32 * bseg_w, bot_y);
                let p1 = Pos2::new(bl + (i + 1) as f32 * bseg_w, bot_y);
                shapes.push(egui::Shape::line_segment(
                    [p0, p1],
                    Stroke::new(1.25_f32, Color32::from_rgba_unmultiplied(126, 214, 255, ca)),
                ));
            }
        }
    }

    egui::Shape::Vec(shapes)
}

/// Paints a genuine multi-layer **Liquid Glass** optical crystal surface onto `painter`.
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

/// Paints subtle Liquid Glass specular crown + cool aqua caustic bounce over a completed `Frame` rect.
pub fn decorate_liquid_glass_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    palette: &ThemePalette,
    alpha_scale: f32,
) {
    let a = alpha_scale.clamp(0.0, 1.0);
    if rect.width() < 24.0 || rect.height() < 16.0 || a <= 0.01 {
        return;
    }
    let r = radius.min(rect.height() * 0.5).min(rect.width() * 0.5);
    let inset = (r * 0.72).max(10.0).min(rect.width() * 0.35);
    if rect.width() > inset * 2.0 + 12.0 {
        let top_y = rect.top() + 1.0;
        let lx = rect.left() + inset;
        let rx = rect.right() - inset;
        let segs = 12usize;
        let sw = (rx - lx) / segs as f32;
        for i in 0..segs {
            let mid = (i as f32 + 0.5) / segs as f32;
            let arch = (mid * std::f32::consts::PI).sin().powf(0.62);
            let sa = ((if palette.is_dark { 190.0 } else { 240.0 }) * arch * a).round() as u8;
            painter.line_segment(
                [
                    Pos2::new(lx + i as f32 * sw, top_y),
                    Pos2::new(lx + (i + 1) as f32 * sw, top_y),
                ],
                Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 255, 255, sa)),
            );
        }

        let bot_y = rect.bottom() - 1.0;
        let bw = (rx - lx) / 8.0;
        for i in 0..8 {
            let mid = (i as f32 + 0.5) / 8.0;
            let arch = (mid * std::f32::consts::PI).sin();
            let ca = ((if palette.is_dark { 108.0 } else { 78.0 }) * arch * a).round() as u8;
            painter.line_segment(
                [
                    Pos2::new(lx + i as f32 * bw, bot_y),
                    Pos2::new(lx + (i + 1) as f32 * bw, bot_y),
                ],
                Stroke::new(1.25_f32, Color32::from_rgba_unmultiplied(126, 214, 255, ca)),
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

/// Applies the Liquid Glass Dark or Crisp Liquid Light theme, spacing, typography, and capsule radii.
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
    visuals.window_stroke = Stroke::new(
        1.1_f32,
        if palette.is_dark {
            Color32::from_rgba_unmultiplied(210, 232, 255, 76)
        } else {
            palette.border
        },
    );
    visuals.window_shadow = Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 116 } else { 32 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if palette.is_dark { 104 } else { 26 }),
    };

    visuals.selection.bg_fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(92, 182, 255, 92)
    } else {
        Color32::from_rgba_unmultiplied(40, 134, 248, 52)
    };
    visuals.selection.stroke = Stroke::new(1.2_f32, palette.accent_violet);

    let glass_inactive_fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(20, 32, 58, 178)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 214)
    };
    let glass_hover_fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(36, 56, 94, 206)
    } else {
        Color32::from_rgba_unmultiplied(232, 242, 255, 238)
    };
    let glass_stroke = if palette.is_dark {
        Color32::from_rgba_unmultiplied(204, 228, 255, 74)
    } else {
        palette.border
    };

    visuals.widgets.noninteractive.bg_fill = palette.bg_surface;
    visuals.widgets.noninteractive.weak_bg_fill = glass_inactive_fill;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, glass_stroke);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(11);

    visuals.widgets.inactive.bg_fill = glass_inactive_fill;
    visuals.widgets.inactive.weak_bg_fill = glass_inactive_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, glass_stroke);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, palette.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(11);

    visuals.widgets.hovered.bg_fill = glass_hover_fill;
    visuals.widgets.hovered.weak_bg_fill = glass_hover_fill;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, palette.border_accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.2_f32, palette.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(11);

    visuals.widgets.active.bg_fill = palette.accent_violet_soft;
    visuals.widgets.active.weak_bg_fill = palette.accent_violet_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.3_f32, palette.border_accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.3_f32, palette.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(11);

    visuals.widgets.open.bg_fill = glass_hover_fill;
    visuals.widgets.open.weak_bg_fill = glass_hover_fill;
    visuals.widgets.open.bg_stroke = Stroke::new(1.2_f32, palette.border_accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.2_f32, palette.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(11);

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

/// Renders a crisp Liquid Glass capsule pill badge with translucent rim highlight.
pub fn pill_badge(ui: &mut Ui, text: &str, bg: Color32, fg: Color32) {
    let rim = Color32::from_rgba_unmultiplied(255, 255, 255, 52);
    Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(0.9_f32, rim))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::symmetric(9, 3))
        .show(ui, |ui| {
            ui.label(RichText::new(text).color(fg).size(11.6).strong());
        });
}

/// Standard rounded Liquid Glass card container frame.
pub fn card_frame(palette: &ThemePalette) -> Frame {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(16, 24, 42, 232)
    } else {
        Color32::from_rgba_unmultiplied(248, 251, 255, 244)
    };
    let border = if palette.is_dark {
        Color32::from_rgba_unmultiplied(212, 234, 255, 76)
    } else {
        Color32::from_rgba_unmultiplied(168, 194, 228, 180)
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.1_f32, border))
        .corner_radius(CornerRadius::same(18))
        .inner_margin(Margin::same(14))
}

/// Translucent Liquid Glass sub-card container (for settings groups, dictionary boxes, history rows).
pub fn subcard_frame(palette: &ThemePalette) -> Frame {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(18, 29, 54, 178)
    } else {
        Color32::from_rgba_unmultiplied(255, 255, 255, 200)
    };
    let border = if palette.is_dark {
        Color32::from_rgba_unmultiplied(198, 226, 255, 62)
    } else {
        Color32::from_rgba_unmultiplied(178, 202, 234, 168)
    };
    Frame::NONE
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::same(11))
}

/// Styled primary Liquid Glass sapphire-ice capsule button.
pub fn primary_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(74, 158, 255, 232)
    } else {
        Color32::from_rgb(24, 126, 246)
    };
    let rim = Color32::from_rgba_unmultiplied(255, 255, 255, 128);
    egui::Button::new(RichText::new(label.to_string()).color(Color32::WHITE).strong())
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, rim))
        .corner_radius(CornerRadius::same(12))
}

/// Styled Liquid Azure crystal action button (for "Test kết nối Azure").
pub fn azure_button(palette: &ThemePalette, label: &str) -> egui::Button<'static> {
    let fill = if palette.is_dark {
        Color32::from_rgba_unmultiplied(54, 178, 255, 232)
    } else {
        palette.azure_blue
    };
    let fg = if palette.is_dark {
        Color32::from_rgb(8, 22, 38)
    } else {
        Color32::WHITE
    };
    egui::Button::new(RichText::new(label.to_string()).color(fg).strong())
        .fill(fill)
        .stroke(Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(255, 255, 255, 130),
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
