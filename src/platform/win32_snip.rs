//! Native Windows `UpdateLayeredWindow` Liquid Glass Snip-to-Translate overlay.
//!
//! Why this exists on Windows 10/11:
//! Fullscreen borderless transparent OpenGL (`eframe`/`winit`) windows covering a monitor at
//! `(0, 0)` with full monitor dimensions are frequently promoted by NVIDIA/AMD/Intel WGL drivers
//! into DirectFlip / fullscreen-exclusive presentation, which disables DWM alpha compositing and
//! renders transparent clear color `(0, 0, 0, 0)` as a **solid pitch-black screen**.
//!
//! Using Win32 `WS_EX_LAYERED` + `UpdateLayeredWindow(ULW_ALPHA)` bypasses OpenGL completely,
//! compositing a crystal-clear live Liquid Glass selection overlay natively through Windows DWM
//! across all monitors and DPI scales with zero flash, zero freeze, and zero black-screen bugs!

use std::sync::OnceLock;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use image::DynamicImage;

use crate::models::ScreenRect;

const NOTO_SANS_BYTES: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");

/// Outcome delivered back to the UI thread when a native Windows snip overlay completes.
#[derive(Debug)]
pub enum NativeSnipOutcome {
    Captured {
        image: DynamicImage,
        phys_rect: ScreenRect,
    },
    Cancelled,
    Error(String),
}

/// Color specification for the 3-mode flagship Screen Snip Lens (`Obsidian`, `Porcelain`, `Sakura`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiquidSnipTheme {
    pub idle_veil: [u8; 4],
    pub focus_veil: [u8; 4],
    pub hairline_border: [u8; 4],
    pub bracket_color: [u8; 4],
    pub pill_bg: [u8; 4],
    pub pill_border: [u8; 4],
    pub pill_shadow: [u8; 4],
    pub pill_text: [u8; 3],
    pub pill_muted_text: [u8; 3],
    pub hud_accent_pill_bg: [u8; 4],
    pub hud_accent_text: [u8; 3],
    pub hud_sparkle: [u8; 3],
    pub is_dark: bool,
}

impl LiquidSnipTheme {
    /// Obsidian Frost: smoked deep dusk veil, silver-pearl hairline, mint-silver L-brackets,
    /// dark obsidian floating `W × H` pill and `Dịch ngay · Esc` HUD.
    pub const fn obsidian() -> Self {
        Self {
            idle_veil: [14, 17, 26, 38],
            focus_veil: [14, 17, 26, 64],
            hairline_border: [212, 224, 236, 215],
            bracket_color: [142, 234, 210, 242],
            pill_bg: [24, 28, 38, 236],
            pill_border: [255, 255, 255, 42],
            pill_shadow: [6, 8, 14, 72],
            pill_text: [238, 243, 250],
            pill_muted_text: [164, 174, 190],
            hud_accent_pill_bg: [46, 114, 102, 118],
            hud_accent_text: [236, 250, 246],
            hud_sparkle: [142, 236, 212],
            is_dark: true,
        }
    }

    /// Porcelain Milk: airy cool-slate veil, Apple sky-blue thin L-brackets,
    /// crisp pure-white floating `W × H` pill and `Dịch ngay · Esc` HUD.
    pub const fn porcelain() -> Self {
        Self {
            idle_veil: [24, 34, 52, 30],
            focus_veil: [24, 34, 52, 48],
            hairline_border: [88, 166, 255, 212],
            bracket_color: [10, 132, 255, 240],
            pill_bg: [252, 253, 255, 246],
            pill_border: [196, 210, 228, 195],
            pill_shadow: [18, 28, 46, 42],
            pill_text: [28, 36, 50],
            pill_muted_text: [108, 120, 138],
            hud_accent_pill_bg: [224, 239, 255, 255],
            hud_accent_text: [16, 86, 178],
            hud_sparkle: [10, 132, 255],
            is_dark: false,
        }
    }

    /// Sakura Atelier: soft twilight-lavender veil, thin rose-gold L-brackets,
    /// warm cream-blush floating `W × H` pill and `Dịch ngay · Esc` HUD.
    pub const fn sakura() -> Self {
        Self {
            idle_veil: [52, 44, 68, 38],
            focus_veil: [52, 44, 68, 62],
            hairline_border: [236, 178, 172, 224],
            bracket_color: [224, 160, 154, 242],
            pill_bg: [253, 246, 244, 246],
            pill_border: [228, 186, 180, 188],
            pill_shadow: [42, 28, 38, 46],
            pill_text: [72, 48, 56],
            pill_muted_text: [132, 104, 112],
            hud_accent_pill_bg: [245, 212, 208, 255],
            hud_accent_text: [86, 44, 54],
            hud_sparkle: [136, 62, 74],
            is_dark: false,
        }
    }

    /// Resolves a theme name (`obsidian` / `dark`, `porcelain` / `light`, `sakura`) into its snip theme.
    pub fn from_theme_name(theme: &str) -> Self {
        match theme.trim().to_ascii_lowercase().as_str() {
            "porcelain" | "light" => Self::porcelain(),
            "sakura" | "sakura_atelier" | "blush" => Self::sakura(),
            _ => Self::obsidian(),
        }
    }
}

/// Returns `true` if this platform provides the native `UpdateLayeredWindow` snip overlay.
pub const fn supports_native_win32_snip() -> bool {
    cfg!(target_os = "windows")
}

/// Launches the native Win32 Liquid Glass live snip overlay on a dedicated UI thread (Windows only).
/// Returns `true` if launched, or `false` if already open or unsupported on this OS.
pub fn launch_native_win32_snip<F>(theme_name: &str, on_complete: F) -> bool
where
    F: FnOnce(NativeSnipOutcome) + Send + 'static,
{
    #[cfg(target_os = "windows")]
    {
        let theme = LiquidSnipTheme::from_theme_name(theme_name);
        win32_impl::launch_native_win32_snip(theme, on_complete)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (theme_name, on_complete);
        false
    }
}

// ============================================================================
// Pure-Rust Liquid Glass Premultiplied-BGRA Overlay Renderer (cross-platform)
// ============================================================================

fn cached_font() -> Option<&'static FontRef<'static>> {
    static FONT: OnceLock<Option<FontRef<'static>>> = OnceLock::new();
    FONT.get_or_init(|| FontRef::try_from_slice(NOTO_SANS_BYTES).ok())
        .as_ref()
}

#[inline]
pub fn pack_premul_bgra(r: u8, g: u8, b: u8, a: u8) -> u32 {
    let a32 = a as u32;
    let rp = ((r as u32 * a32 + 127) / 255) as u8;
    let gp = ((g as u32 * a32 + 127) / 255) as u8;
    let bp = ((b as u32 * a32 + 127) / 255) as u8;
    u32::from_le_bytes([bp, gp, rp, a])
}

#[inline]
fn blend_premul_bgra(dst: u32, r: u8, g: u8, b: u8, a: u8) -> u32 {
    if a == 0 {
        return dst;
    }
    if a == 255 {
        return u32::from_le_bytes([b, g, r, 255]);
    }
    let [db, dg, dr, da] = dst.to_le_bytes();
    let sa = a as u32;
    let inv = 255 - sa;
    let srp = (r as u32 * sa + 127) / 255;
    let sgp = (g as u32 * sa + 127) / 255;
    let sbp = (b as u32 * sa + 127) / 255;

    let ob = (sbp + (db as u32 * inv + 127) / 255).min(255) as u8;
    let og = (sgp + (dg as u32 * inv + 127) / 255).min(255) as u8;
    let or = (srp + (dr as u32 * inv + 127) / 255).min(255) as u8;
    let oa = (sa + (da as u32 * inv + 127) / 255).min(255) as u8;
    u32::from_le_bytes([ob, og, or, oa])
}

/// Renders one complete Liquid Glass snip frame with the default Obsidian theme.
pub fn render_liquid_glass_snip_frame(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    selection: Option<(i32, i32, i32, i32)>,
    banner_center_x: i32,
    banner_top_y: i32,
    dpi_scale: f32,
) {
    render_liquid_snip_frame(
        pixels,
        width,
        height,
        selection,
        banner_center_x,
        banner_top_y,
        dpi_scale,
        &LiquidSnipTheme::obsidian(),
    );
}

/// Renders one complete 3-mode flagship Screen Snip Lens frame into a premultiplied-BGRA
/// pixel buffer (`pixels.len() == width * height`) suitable for Win32 `UpdateLayeredWindow(ULW_ALPHA)`.
///
/// - `selection`: optional normalized `(x0, y0, x1, y1)` inside `[0..width, 0..height]`.
/// - `banner_center_x` & `banner_top_y`: anchor for the top floating hint capsule when idle.
/// - `theme`: active [`LiquidSnipTheme`] (`Obsidian`, `Porcelain`, or `Sakura`).
#[allow(clippy::too_many_arguments)]
pub fn render_liquid_snip_frame(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    selection: Option<(i32, i32, i32, i32)>,
    banner_center_x: i32,
    banner_top_y: i32,
    dpi_scale: f32,
    theme: &LiquidSnipTheme,
) {
    if width == 0 || height == 0 || pixels.len() < width * height {
        return;
    }
    let scale = dpi_scale.clamp(1.0, 3.0);

    let idle_veil = pack_premul_bgra(
        theme.idle_veil[0],
        theme.idle_veil[1],
        theme.idle_veil[2],
        theme.idle_veil[3],
    );
    let focus_veil = pack_premul_bgra(
        theme.focus_veil[0],
        theme.focus_veil[1],
        theme.focus_veil[2],
        theme.focus_veil[3],
    );
    // Crystal-clear unblurred cutout (`alpha == 0`); during drag `SetCapture(hwnd)` holds pointer focus.
    let clear_lens = pack_premul_bgra(0, 0, 0, 0);

    let mut has_active_selection = false;

    if let Some((rx0, ry0, rx1, ry1)) = selection {
        let x0 = rx0.min(rx1).clamp(0, width as i32) as usize;
        let y0 = ry0.min(ry1).clamp(0, height as i32) as usize;
        let x1 = rx0.max(rx1).clamp(0, width as i32) as usize;
        let y1 = ry0.max(ry1).clamp(0, height as i32) as usize;

        if x1 > x0 + 1 && y1 > y0 + 1 {
            has_active_selection = true;

            // Fast row-wise fill: soft veil outside selection, 100% transparent live lens inside
            for y in 0..y0 {
                let row = &mut pixels[y * width..(y + 1) * width];
                row.fill(focus_veil);
            }
            for y in y0..y1 {
                let row = &mut pixels[y * width..(y + 1) * width];
                row[0..x0].fill(focus_veil);
                row[x0..x1].fill(clear_lens);
                row[x1..width].fill(focus_veil);
            }
            for y in y1..height {
                let row = &mut pixels[y * width..(y + 1) * width];
                row.fill(focus_veil);
            }

            // Razor-clean hairline border + delicate rounded L-shaped corner brackets
            draw_snip_selection_frame(pixels, width, height, x0, y0, x1, y1, scale, theme);

            // Floating `W × H` dimension pill above top-left of selection
            let sel_w = x1 - x0;
            let sel_h = y1 - y0;
            let dim_label = format!("{sel_w} × {sel_h}");
            let font_px = 13.0 * scale;
            let pill_h = (font_px * 1.15).ceil() as i32 + ((6.0 * scale).round() as i32) * 2;
            let gap = (10.0 * scale).round() as i32;
            let pill_y = if (y0 as i32) > pill_h + gap + 6 {
                y0 as i32 - pill_h - gap
            } else {
                y0 as i32 + gap
            };
            draw_glass_text_pill(
                pixels,
                width,
                height,
                x0 as i32,
                pill_y,
                false,
                &dim_label,
                font_px,
                scale,
                (11.0 * scale).round() as i32,
                (6.0 * scale).round() as i32,
                (8.0 * scale).round(),
                theme,
            );

            // Sleek floating `✦ Dịch ngay  ·  Esc` HUD capsule below bottom-right of selection
            let hud_h = (34.0 * scale).round() as i32;
            let hud_gap = (12.0 * scale).round() as i32;
            if sel_w >= (96.0 * scale) as usize && sel_h >= (24.0 * scale) as usize {
                let hud_y = if (y1 as i32) + hud_gap + hud_h + 6 < height as i32 {
                    y1 as i32 + hud_gap
                } else {
                    (y0 as i32 - hud_h - hud_gap).max(8)
                };
                draw_action_hud_bar(
                    pixels,
                    width,
                    height,
                    x1 as i32,
                    hud_y,
                    scale,
                    theme,
                );
            }
        } else {
            pixels[..width * height].fill(idle_veil);
        }
    } else {
        pixels[..width * height].fill(idle_veil);
    }

    // Floating top soft-frosted instruction capsule (shown cleanly when idle before dragging)
    if !has_active_selection && banner_top_y >= 0 {
        draw_glass_text_pill(
            pixels,
            width,
            height,
            banner_center_x,
            banner_top_y,
            true,
            "Kéo khoanh vùng chữ cần dịch  ·  Esc hoặc Chuột phải để hủy",
            13.5 * scale,
            scale,
            (16.0 * scale).round() as i32,
            (8.0 * scale).round() as i32,
            (16.0 * scale).round(),
            theme,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_snip_selection_frame(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    scale: f32,
    theme: &LiquidSnipTheme,
) {
    // 1. Crisp hairline selection border hugging the cutout edge
    let [hr, hg, hb, ha] = theme.hairline_border;
    let border_px = (1.5 * scale).round().max(1.0) as i32;
    for d in 0..border_px {
        stroke_rect_alpha(
            pixels,
            width,
            height,
            x0 as i32 - d,
            y0 as i32 - d,
            x1 as i32 + d,
            y1 as i32 + d,
            hr,
            hg,
            hb,
            ha,
        );
    }

    // 2. Delicate rounded L-shaped corner brackets offset slightly outside the hairline frame
    let offset = (4.0 * scale).round();
    let arm_x = (((x1 - x0) as f32 * 0.22).clamp(11.0 * scale, 18.0 * scale)).round();
    let arm_y = (((y1 - y0) as f32 * 0.22).clamp(11.0 * scale, 18.0 * scale)).round();
    let half_thick = (0.95 * scale).max(0.85);
    let corner_r = 5.5 * scale;

    let bx0 = x0 as f32 - offset;
    let by0 = y0 as f32 - offset;
    let bx1 = x1 as f32 + offset;
    let by1 = y1 as f32 + offset;
    let cx = (bx0 + bx1) * 0.5;
    let cy = (by0 + by1) * 0.5;
    let hx = (bx1 - bx0) * 0.5;
    let hy = (by1 - by0) * 0.5;

    let [br, bg, bb, ba] = theme.bracket_color;
    let margin = (half_thick + 2.0).ceil() as i32;

    let corners = [
        (
            (bx0 - margin as f32) as i32,
            (by0 - margin as f32) as i32,
            (bx0 + arm_x + margin as f32) as i32,
            (by0 + arm_y + margin as f32) as i32,
        ),
        (
            (bx1 - arm_x - margin as f32) as i32,
            (by0 - margin as f32) as i32,
            (bx1 + margin as f32) as i32,
            (by0 + arm_y + margin as f32) as i32,
        ),
        (
            (bx0 - margin as f32) as i32,
            (by1 - arm_y - margin as f32) as i32,
            (bx0 + arm_x + margin as f32) as i32,
            (by1 + margin as f32) as i32,
        ),
        (
            (bx1 - arm_x - margin as f32) as i32,
            (by1 - arm_y - margin as f32) as i32,
            (bx1 + margin as f32) as i32,
            (by1 + margin as f32) as i32,
        ),
    ];

    for (rx0, ry0, rx1, ry1) in corners {
        let min_x = rx0.max(0).min(width as i32 - 1);
        let max_x = rx1.max(0).min(width as i32 - 1);
        let min_y = ry0.max(0).min(height as i32 - 1);
        let max_y = ry1.max(0).min(height as i32 - 1);

        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            // Smooth fade-off at the tips of the vertical arms
            let dist_from_top = fy - by0;
            let dist_from_bot = by1 - fy;
            let tip_y = (arm_y - dist_from_top.min(dist_from_bot)).clamp(0.0, 1.5) / 1.5;

            let row_off = py as usize * width;
            for px in min_x..=max_x {
                let fx = px as f32 + 0.5;
                let dist_from_left = fx - bx0;
                let dist_from_right = bx1 - fx;
                let tip_x = (arm_x - dist_from_left.min(dist_from_right)).clamp(0.0, 1.5) / 1.5;
                let tip_cov = tip_x.min(tip_y);
                if tip_cov <= 0.01 {
                    continue;
                }

                let d = sd_rounded_box(fx - cx, fy - cy, hx, hy, corner_r);
                let stroke_cov = (half_thick + 0.75 - d.abs()).clamp(0.0, 1.0);
                let cov = stroke_cov * tip_cov;
                if cov > 0.02 {
                    let a = (ba as f32 * cov).round() as u8;
                    let idx = row_off + px as usize;
                    pixels[idx] = blend_premul_bgra(pixels[idx], br, bg, bb, a);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_rounded_glass_box(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    radius: f32,
    scale: f32,
    bg: [u8; 4],
    border: [u8; 4],
    shadow: [u8; 4],
    is_dark: bool,
) {
    let box_w = (x1 - x0).max(1);
    let box_h = (y1 - y0).max(1);
    let cx = (x0 + x1) as f32 * 0.5;
    let cy = (y0 + y1) as f32 * 0.5;
    let hx = box_w as f32 * 0.5;
    let hy = box_h as f32 * 0.5;
    let r = radius.min(hx).min(hy);
    let shadow_spread = 6.0 * scale;
    let shadow_y_off = 2.0 * scale;

    let min_x = (x0 - shadow_spread.ceil() as i32 - 1).max(0);
    let max_x = (x1 + shadow_spread.ceil() as i32 + 1).min(width as i32 - 1);
    let min_y = (y0 - shadow_spread.ceil() as i32).max(0);
    let max_y = (y1 + shadow_spread.ceil() as i32 + 3).min(height as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5 - cy;
        let norm_y = ((py - y0) as f32 / box_h as f32).clamp(0.0, 1.0);
        let row_off = py as usize * width;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5 - cx;
            let dist = sd_rounded_box(fx, fy, hx, hy, r);
            let idx = row_off + px as usize;

            if dist > 0.0 {
                // Soft ambient shadow offset slightly downward
                let sdist = sd_rounded_box(fx, fy - shadow_y_off, hx, hy, r);
                if sdist < shadow_spread && shadow[3] > 0 {
                    let t = (1.0 - (sdist.max(0.0) / shadow_spread)).powf(2.0);
                    let sa = (shadow[3] as f32 * t).round() as u8;
                    pixels[idx] =
                        blend_premul_bgra(pixels[idx], shadow[0], shadow[1], shadow[2], sa);
                }
                continue;
            }

            let cov = (-dist).clamp(0.0, 1.0);
            let top_lift = if is_dark {
                (1.0 - norm_y).powf(1.6) * 8.0
            } else {
                (1.0 - norm_y).powf(1.6) * 3.0
            };
            let mut cr = (bg[0] as f32 + top_lift).min(255.0);
            let mut cg = (bg[1] as f32 + top_lift).min(255.0);
            let mut cb = (bg[2] as f32 + top_lift).min(255.0);
            let mut ca = bg[3] as f32;

            // Delicate hairline rim
            let edge = -dist;
            let rim_w = 1.15 * scale;
            if edge < rim_w && border[3] > 0 {
                let rt = (1.0 - edge / rim_w).clamp(0.0, 1.0) * (border[3] as f32 / 255.0);
                cr = cr * (1.0 - rt) + border[0] as f32 * rt;
                cg = cg * (1.0 - rt) + border[1] as f32 * rt;
                cb = cb * (1.0 - rt) + border[2] as f32 * rt;
                ca = ca.max(border[3] as f32 * 0.9);
            }

            let final_a = (ca * cov).clamp(0.0, 255.0).round() as u8;
            pixels[idx] = blend_premul_bgra(
                pixels[idx],
                cr.clamp(0.0, 255.0) as u8,
                cg.clamp(0.0, 255.0) as u8,
                cb.clamp(0.0, 255.0) as u8,
                final_a,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_glass_text_pill(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    anchor_x: i32,
    top_y: i32,
    center_horizontally: bool,
    text: &str,
    font_px: f32,
    scale: f32,
    pad_x: i32,
    pad_y: i32,
    radius: f32,
    theme: &LiquidSnipTheme,
) {
    let text_w = measure_text_width(text, font_px);
    let pill_w = (text_w.ceil() as i32 + pad_x * 2).max((54.0 * scale) as i32);
    let pill_h = (font_px * 1.15).ceil() as i32 + pad_y * 2;

    let left = if center_horizontally {
        anchor_x - pill_w / 2
    } else {
        anchor_x
    }
    .clamp(8, (width as i32 - pill_w - 8).max(8));
    let top = top_y.clamp(8, (height as i32 - pill_h - 8).max(8));

    draw_rounded_glass_box(
        pixels,
        width,
        height,
        left,
        top,
        left + pill_w,
        top + pill_h,
        radius,
        scale,
        theme.pill_bg,
        theme.pill_border,
        theme.pill_shadow,
        theme.is_dark,
    );

    let cy = top as f32 + pill_h as f32 * 0.5;
    let text_x = (left + pad_x) as f32;
    draw_text_premul_bgra(
        pixels,
        width,
        height,
        text_x,
        cy,
        text,
        font_px,
        theme.pill_text[0],
        theme.pill_text[1],
        theme.pill_text[2],
    );
}

/// Draws the flagship bottom-right `✦ Dịch ngay  ·  Esc` HUD capsule matching Concept C.
fn draw_action_hud_bar(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    right_anchor_x: i32,
    top_y: i32,
    scale: f32,
    theme: &LiquidSnipTheme,
) {
    let font_px = 13.0 * scale;
    let action_label = "Dịch ngay";
    let esc_label = "·  Esc";

    let action_w = measure_text_width(action_label, font_px);
    let esc_w = measure_text_width(esc_label, font_px);

    let sparkle_w = 14.0 * scale;
    let inner_pad_x = (10.0 * scale).round() as i32;
    let outer_pad_x = (5.0 * scale).round() as i32;
    let outer_pad_y = (5.0 * scale).round() as i32;
    let esc_gap = (10.0 * scale).round() as i32;
    let esc_right_pad = (12.0 * scale).round() as i32;

    let inner_pill_w = (sparkle_w + action_w).ceil() as i32 + inner_pad_x * 2;
    let inner_pill_h = (25.0 * scale).round() as i32;
    let hud_w = outer_pad_x + inner_pill_w + esc_gap + esc_w.ceil() as i32 + esc_right_pad;
    let hud_h = inner_pill_h + outer_pad_y * 2;

    let left = (right_anchor_x - hud_w).clamp(8, (width as i32 - hud_w - 8).max(8));
    let top = top_y.clamp(8, (height as i32 - hud_h - 8).max(8));

    // Outer frosted capsule
    draw_rounded_glass_box(
        pixels,
        width,
        height,
        left,
        top,
        left + hud_w,
        top + hud_h,
        (11.0 * scale).round(),
        scale,
        theme.pill_bg,
        theme.pill_border,
        theme.pill_shadow,
        theme.is_dark,
    );

    // Inner soft accent pill (`✦ Dịch ngay`)
    let ix0 = left + outer_pad_x;
    let iy0 = top + outer_pad_y;
    let ix1 = ix0 + inner_pill_w;
    let iy1 = iy0 + inner_pill_h;
    draw_rounded_glass_box(
        pixels,
        width,
        height,
        ix0,
        iy0,
        ix1,
        iy1,
        (7.5 * scale).round(),
        scale,
        theme.hud_accent_pill_bg,
        [0, 0, 0, 0],
        [0, 0, 0, 0],
        theme.is_dark,
    );

    let cy = top as f32 + hud_h as f32 * 0.5;
    // Crisp anti-aliased 4-point sparkle icon (no emoji font dependency!)
    draw_sparkle_icon(
        pixels,
        width,
        height,
        ix0 as f32 + inner_pad_x as f32 + 4.5 * scale,
        cy,
        4.6 * scale,
        theme.hud_sparkle,
    );
    draw_sparkle_icon(
        pixels,
        width,
        height,
        ix0 as f32 + inner_pad_x as f32 + 9.2 * scale,
        cy - 3.6 * scale,
        2.2 * scale,
        theme.hud_sparkle,
    );

    draw_text_premul_bgra(
        pixels,
        width,
        height,
        ix0 as f32 + inner_pad_x as f32 + sparkle_w,
        cy,
        action_label,
        font_px,
        theme.hud_accent_text[0],
        theme.hud_accent_text[1],
        theme.hud_accent_text[2],
    );

    draw_text_premul_bgra(
        pixels,
        width,
        height,
        (ix1 + esc_gap) as f32,
        cy,
        esc_label,
        font_px,
        theme.pill_muted_text[0],
        theme.pill_muted_text[1],
        theme.pill_muted_text[2],
    );
}

/// Draws a crisp anti-aliased 4-point sparkle star (`✦`) into the premultiplied-BGRA buffer.
fn draw_sparkle_icon(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    cx: f32,
    cy: f32,
    radius: f32,
    color: [u8; 3],
) {
    let pad = (radius + 2.0).ceil() as i32;
    let min_x = (cx.floor() as i32 - pad).max(0);
    let max_x = (cx.ceil() as i32 + pad).min(width as i32 - 1);
    let min_y = (cy.floor() as i32 - pad).max(0);
    let max_y = (cy.ceil() as i32 + pad).min(height as i32 - 1);

    for py in min_y..=max_y {
        let dy = ((py as f32 + 0.5 - cy) / radius).abs();
        let row_off = py as usize * width;
        for px in min_x..=max_x {
            let dx = ((px as f32 + 0.5 - cx) / radius).abs();
            // Astroid / 4-point star shape: dx^0.62 + dy^0.62 <= 1.0
            let metric = dx.powf(0.62) + dy.powf(0.62);
            let cov = ((1.06 - metric) * (radius * 0.9)).clamp(0.0, 1.0);
            if cov > 0.02 {
                let a = (cov * 245.0).round() as u8;
                let idx = row_off + px as usize;
                pixels[idx] = blend_premul_bgra(pixels[idx], color[0], color[1], color[2], a);
            }
        }
    }
}

#[inline]
fn sd_rounded_box(px: f32, py: f32, bx: f32, by: f32, r: f32) -> f32 {
    let qx = px.abs() - (bx - r);
    let qy = py.abs() - (by - r);
    let out = (qx.max(0.0).hypot(qy.max(0.0))) - r;
    let inside = qx.max(qy).min(0.0);
    out + inside
}

fn measure_text_width(text: &str, font_px: f32) -> f32 {
    let Some(font) = cached_font() else {
        return text.chars().count() as f32 * font_px * 0.55;
    };
    let scaled = font.as_scaled(PxScale::from(font_px));
    let mut x = 0.0_f32;
    let mut prev = None;
    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            x += scaled.kern(p, gid);
        }
        x += scaled.h_advance(gid);
        prev = Some(gid);
    }
    x
}

#[allow(clippy::too_many_arguments)]
fn draw_text_premul_bgra(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    start_x: f32,
    center_y: f32,
    text: &str,
    font_px: f32,
    r: u8,
    g: u8,
    b: u8,
) {
    let Some(font) = cached_font() else {
        return;
    };
    let scale = PxScale::from(font_px);
    let scaled = font.as_scaled(scale);
    let baseline = center_y + (scaled.ascent() + scaled.descent()) * 0.5;
    let mut caret_x = start_x;
    let mut prev = None;

    for ch in text.chars() {
        let gid = font.glyph_id(ch);
        if let Some(p) = prev {
            caret_x += scaled.kern(p, gid);
        }
        let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline));
        if let Some(outlined) = font.outline_glyph(glyph) {
            let bounds = outlined.px_bounds();
            let ox = bounds.min.x.floor() as i32;
            let oy = bounds.min.y.floor() as i32;
            outlined.draw(|gx, gy, cov| {
                let px = ox + gx as i32;
                let py = oy + gy as i32;
                if px >= 0 && py >= 0 && (px as usize) < width && (py as usize) < height {
                    let a = (cov * 255.0).clamp(0.0, 255.0).round() as u8;
                    if a > 2 {
                        let idx = py as usize * width + px as usize;
                        pixels[idx] = blend_premul_bgra(pixels[idx], r, g, b, a);
                    }
                }
            });
        }
        caret_x += scaled.h_advance(gid);
        prev = Some(gid);
    }
}

#[allow(clippy::too_many_arguments)]
fn stroke_rect_alpha(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) {
    fill_rect_blend(pixels, width, height, x0, y0, x1, y0 + 1, r, g, b, a);
    fill_rect_blend(pixels, width, height, x0, y1 - 1, x1, y1, r, g, b, a);
    fill_rect_blend(pixels, width, height, x0, y0 + 1, x0 + 1, y1 - 1, r, g, b, a);
    fill_rect_blend(pixels, width, height, x1 - 1, y0 + 1, x1, y1 - 1, r, g, b, a);
}

#[allow(clippy::too_many_arguments)]
fn fill_rect_blend(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    r: u8,
    g: u8,
    b: u8,
    a: u8,
) {
    let cx0 = x0.max(0).min(width as i32) as usize;
    let cy0 = y0.max(0).min(height as i32) as usize;
    let cx1 = x1.max(0).min(width as i32) as usize;
    let cy1 = y1.max(0).min(height as i32) as usize;
    if cx1 <= cx0 || cy1 <= cy0 {
        return;
    }
    for y in cy0..cy1 {
        let row = &mut pixels[y * width..(y + 1) * width];
        for px in &mut row[cx0..cx1] {
            *px = blend_premul_bgra(*px, r, g, b, a);
        }
    }
}

// ============================================================================
// Native Windows `UpdateLayeredWindow` Fullscreen Snip Implementation
// ============================================================================

#[cfg(target_os = "windows")]
mod win32_impl {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use tracing::warn;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        COLORREF, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC,
        SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
        BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        ReleaseCapture, SetCapture, SetFocus, VK_ESCAPE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        GetSystemMetrics, GetWindowLongPtrW, LoadCursorW, PostQuitMessage, RegisterClassW,
        SetCursor, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow,
        TranslateMessage, UpdateLayeredWindow, CREATESTRUCTW, CS_HREDRAW, CS_VREDRAW,
        GWLP_USERDATA, HCURSOR, HMENU, HWND_TOPMOST, IDC_CROSS, MSG, SM_CXSCREEN,
        SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        SWP_SHOWWINDOW, SW_SHOW, ULW_ALPHA, WM_CAPTURECHANGED, WM_DESTROY, WM_KEYDOWN,
        WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_RBUTTONUP, WM_SETCURSOR,
        WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    use super::{render_liquid_snip_frame, LiquidSnipTheme, NativeSnipOutcome};
    use crate::models::ScreenRect;
    use crate::platform::ScreenCapture;

    static SNIP_ACTIVE: AtomicBool = AtomicBool::new(false);
    const SNIP_CLASS_NAME: &str = "PiliLiquidGlassSnipOverlayClass";

    struct SnipGuard;
    impl Drop for SnipGuard {
        fn drop(&mut self) {
            SNIP_ACTIVE.store(false, Ordering::SeqCst);
        }
    }

    struct OverlayState {
        vx: i32,
        vy: i32,
        vw: i32,
        vh: i32,
        banner_cx: i32,
        banner_ty: i32,
        dpi_scale: f32,
        theme: LiquidSnipTheme,
        mem_dc: HDC,
        pixels: *mut u32,
        cursor: HCURSOR,
        dragging: bool,
        start_x: i32,
        start_y: i32,
        cur_x: i32,
        cur_y: i32,
        last_paint_at: Instant,
        selected_rect: Option<ScreenRect>,
    }

    impl OverlayState {
        unsafe fn repaint(&mut self, hwnd: HWND) {
            self.last_paint_at = Instant::now();
            let len = (self.vw as usize).saturating_mul(self.vh as usize);
            if len == 0 || self.pixels.is_null() {
                return;
            }
            let slice = std::slice::from_raw_parts_mut(self.pixels, len);
            let sel = if self.dragging {
                Some((self.start_x, self.start_y, self.cur_x, self.cur_y))
            } else {
                None
            };
            render_liquid_snip_frame(
                slice,
                self.vw as usize,
                self.vh as usize,
                sel,
                self.banner_cx,
                self.banner_ty,
                self.dpi_scale,
                &self.theme,
            );

            let dst_pt = POINT {
                x: self.vx,
                y: self.vy,
            };
            let size = SIZE {
                cx: self.vw,
                cy: self.vh,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                Some(&dst_pt),
                Some(&size),
                self.mem_dc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    pub fn launch_native_win32_snip<F>(theme: LiquidSnipTheme, on_complete: F) -> bool
    where
        F: FnOnce(NativeSnipOutcome) + Send + 'static,
    {
        if SNIP_ACTIVE
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }

        let spawn_res = thread::Builder::new()
            .name("pili-win32-snip".to_string())
            .spawn(move || {
                let _guard = SnipGuard;
                let outcome = run_layered_snip_modal(theme);
                on_complete(outcome);
            });

        if spawn_res.is_err() {
            SNIP_ACTIVE.store(false, Ordering::SeqCst);
            return false;
        }
        true
    }

    fn run_layered_snip_modal(theme: LiquidSnipTheme) -> NativeSnipOutcome {
        // SAFETY: Standard Win32 per-pixel alpha layered window on a dedicated thread.
        unsafe {
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(320);
            let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(240);
            let primary_w = GetSystemMetrics(SM_CXSCREEN).max(320);
            let dpi_scale = ScreenCapture::primary_scale_factor();

            // Center the top instruction capsule cleanly over the primary monitor (`x = 0..primary_w`).
            let banner_cx = (-vx + primary_w / 2).clamp(180, (vw - 180).max(180));
            let banner_ty = (-vy + (24.0 * dpi_scale).round() as i32).clamp(16, (vh - 80).max(16));

            let screen_dc = GetDC(HWND::default());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: vw,
                    biHeight: -vh, // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let mut bits_ptr: *mut c_void = ptr::null_mut();
            let dib: HBITMAP = match CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                HANDLE::default(),
                0,
            ) {
                Ok(bmp) => bmp,
                Err(err) => {
                    let _ = DeleteDC(mem_dc);
                    let _ = ReleaseDC(HWND::default(), screen_dc);
                    return NativeSnipOutcome::Error(format!("CreateDIBSection failed: {err}"));
                }
            };
            let _ = ReleaseDC(HWND::default(), screen_dc);

            if bits_ptr.is_null() {
                let _ = DeleteObject(HGDIOBJ(dib.0));
                let _ = DeleteDC(mem_dc);
                return NativeSnipOutcome::Error("DIB pixel buffer pointer was null".to_string());
            }

            let old_obj = SelectObject(mem_dc, HGDIOBJ(dib.0));
            let cursor = LoadCursorW(HINSTANCE::default(), IDC_CROSS).unwrap_or_default();
            let hinstance = GetModuleHandleW(PCWSTR::null())
                .map(|m| HINSTANCE(m.0))
                .unwrap_or_default();

            let class_w: Vec<u16> = SNIP_CLASS_NAME
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();

            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW,
                lpfnWndProc: Some(snip_wnd_proc),
                hInstance: hinstance,
                hCursor: cursor,
                lpszClassName: PCWSTR(class_w.as_ptr()),
                ..Default::default()
            };
            RegisterClassW(&wc);

            let mut state = Box::new(OverlayState {
                vx,
                vy,
                vw,
                vh,
                banner_cx,
                banner_ty,
                dpi_scale,
                theme,
                mem_dc,
                pixels: bits_ptr.cast::<u32>(),
                cursor,
                dragging: false,
                start_x: 0,
                start_y: 0,
                cur_x: 0,
                cur_y: 0,
                last_paint_at: Instant::now(),
                selected_rect: None,
            });
            let state_ptr: *mut OverlayState = &mut *state;

            let hwnd = match CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
                PCWSTR(class_w.as_ptr()),
                PCWSTR::null(),
                WS_POPUP,
                vx,
                vy,
                vw,
                vh,
                HWND::default(),
                HMENU::default(),
                hinstance,
                Some(state_ptr.cast::<c_void>()),
            ) {
                Ok(h) => h,
                Err(err) => {
                    SelectObject(mem_dc, old_obj);
                    let _ = DeleteObject(HGDIOBJ(dib.0));
                    let _ = DeleteDC(mem_dc);
                    return NativeSnipOutcome::Error(format!(
                        "CreateWindowExW for snip overlay failed: {err}"
                    ));
                }
            };

            state.repaint(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, vx, vy, vw, vh, SWP_SHOWWINDOW);
            let _ = SetForegroundWindow(hwnd);
            let _ = SetFocus(hwnd);
            SetCursor(cursor);

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let selected_rect = state.selected_rect;
            SelectObject(mem_dc, old_obj);
            let _ = DeleteObject(HGDIOBJ(dib.0));
            let _ = DeleteDC(mem_dc);

            let Some(phys_rect) = selected_rect else {
                return NativeSnipOutcome::Cancelled;
            };

            // Give Windows DWM ~35ms so the destroyed layered window is 100% gone before capture!
            thread::sleep(Duration::from_millis(35));
            match ScreenCapture::capture_region(phys_rect) {
                Ok(image) => NativeSnipOutcome::Captured { image, phys_rect },
                Err(err) => {
                    warn!("Native Win32 region capture failed: {err}");
                    NativeSnipOutcome::Error(format!("Không thể chụp vùng màn hình: {err}"))
                }
            }
        }
    }

    #[inline]
    fn lparam_xy(lparam: LPARAM) -> (i32, i32) {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        (x, y)
    }

    unsafe extern "system" fn snip_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCREATE {
            let cs = lparam.0 as *const CREATESTRUCTW;
            if !cs.is_null() {
                let ptr = (*cs).lpCreateParams as isize;
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut OverlayState;
        if state_ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &mut *state_ptr;

        match msg {
            WM_SETCURSOR => {
                SetCursor(state.cursor);
                return LRESULT(1);
            }
            WM_LBUTTONDOWN => {
                let (x, y) = lparam_xy(lparam);
                state.dragging = true;
                state.start_x = x.clamp(0, state.vw);
                state.start_y = y.clamp(0, state.vh);
                state.cur_x = state.start_x;
                state.cur_y = state.start_y;
                SetCapture(hwnd);
                state.repaint(hwnd);
                return LRESULT(0);
            }
            WM_MOUSEMOVE => {
                if state.dragging {
                    let (x, y) = lparam_xy(lparam);
                    let nx = x.clamp(0, state.vw);
                    let ny = y.clamp(0, state.vh);
                    if ((nx - state.cur_x).abs() >= 1 || (ny - state.cur_y).abs() >= 1)
                        && state.last_paint_at.elapsed() >= Duration::from_millis(12)
                    {
                        state.cur_x = nx;
                        state.cur_y = ny;
                        state.repaint(hwnd);
                    }
                }
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                if state.dragging {
                    state.dragging = false;
                    let _ = ReleaseCapture();
                    let (x, y) = lparam_xy(lparam);
                    state.cur_x = x.clamp(0, state.vw);
                    state.cur_y = y.clamp(0, state.vh);

                    let x0 = state.start_x.min(state.cur_x);
                    let y0 = state.start_y.min(state.cur_y);
                    let x1 = state.start_x.max(state.cur_x);
                    let y1 = state.start_y.max(state.cur_y);
                    let w = (x1 - x0).max(0) as u32;
                    let h = (y1 - y0).max(0) as u32;
                    let min_px = (8.0 * state.dpi_scale).round() as u32;

                    if w >= min_px && h >= min_px {
                        state.selected_rect = Some(ScreenRect {
                            x: state.vx + x0,
                            y: state.vy + y0,
                            width: w,
                            height: h,
                        });
                        let _ = DestroyWindow(hwnd);
                    } else {
                        // Tiny click: clear and let user drag again cleanly
                        state.repaint(hwnd);
                    }
                }
                return LRESULT(0);
            }
            WM_RBUTTONUP => {
                if state.dragging {
                    state.dragging = false;
                    let _ = ReleaseCapture();
                }
                state.selected_rect = None;
                let _ = DestroyWindow(hwnd);
                return LRESULT(0);
            }
            WM_KEYDOWN => {
                if (wparam.0 as u16) == VK_ESCAPE.0 {
                    if state.dragging {
                        state.dragging = false;
                        let _ = ReleaseCapture();
                    }
                    state.selected_rect = None;
                    let _ = DestroyWindow(hwnd);
                    return LRESULT(0);
                }
            }
            WM_CAPTURECHANGED => {
                if state.dragging {
                    state.dragging = false;
                    state.repaint(hwnd);
                }
            }
            WM_DESTROY => {
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                PostQuitMessage(0);
                return LRESULT(0);
            }
            _ => {}
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liquid_glass_snip_renderer_keeps_cutout_clear_and_veil_translucent() {
        let w = 640usize;
        let h = 360usize;
        let mut buf = vec![0u32; w * h];

        for (name, expected_veil_alpha) in [("obsidian", 64u8), ("porcelain", 48u8), ("sakura", 62u8)]
        {
            let theme = LiquidSnipTheme::from_theme_name(name);
            render_liquid_snip_frame(
                &mut buf,
                w,
                h,
                Some((120, 90, 440, 170)),
                320,
                18,
                1.0,
                &theme,
            );

            // Outside selection must be translucent dim (never opaque pitch black!)
            let corner = buf[0].to_le_bytes();
            assert_eq!(corner[3], expected_veil_alpha, "theme={name}");

            // Inside selection cutout must be crystal-clear live lens (cutout_alpha == 0)
            let center = buf[130 * w + 280].to_le_bytes();
            assert_eq!(center[3], 0, "theme={name}");

            // Hairline border right along top edge of selection must be crisp & visible
            let border = buf[90 * w + 280].to_le_bytes();
            assert!(
                border[3] >= 200,
                "expected crisp snip border for theme={name}, got alpha={}",
                border[3]
            );
        }
    }
}
