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

/// Returns `true` if this platform provides the native `UpdateLayeredWindow` snip overlay.
pub const fn supports_native_win32_snip() -> bool {
    cfg!(target_os = "windows")
}

/// Launches the native Win32 Liquid Glass live snip overlay on a dedicated UI thread (Windows only).
/// Returns `true` if launched, or `false` if already open or unsupported on this OS.
pub fn launch_native_win32_snip<F>(on_complete: F) -> bool
where
    F: FnOnce(NativeSnipOutcome) + Send + 'static,
{
    #[cfg(target_os = "windows")]
    {
        win32_impl::launch_native_win32_snip(on_complete)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = on_complete;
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

/// Renders one complete Liquid Glass snip frame into a premultiplied-BGRA pixel buffer
/// (`pixels.len() == width * height`) suitable for Win32 `UpdateLayeredWindow(ULW_ALPHA)`.
///
/// - `selection`: optional normalized `(x0, y0, x1, y1)` inside `[0..width, 0..height]`.
/// - `banner_center_x` & `banner_top_y`: anchor for the top floating Liquid Glass hint capsule
///   (typically centered on the primary monitor).
pub fn render_liquid_glass_snip_frame(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    selection: Option<(i32, i32, i32, i32)>,
    banner_center_x: i32,
    banner_top_y: i32,
    dpi_scale: f32,
) {
    if width == 0 || height == 0 || pixels.len() < width * height {
        return;
    }
    let scale = dpi_scale.clamp(1.0, 3.0);

    // Subtle, airy translucent midnight-glass tint (NEVER opaque/black!)
    let idle_veil = pack_premul_bgra(10, 16, 30, 42);
    let focus_veil = pack_premul_bgra(8, 14, 28, 76);
    // Alpha=2 inside cutout: invisible to the eye, 100% live screen underneath, still hit-testable!
    let clear_lens = pack_premul_bgra(255, 255, 255, 2);

    if let Some((rx0, ry0, rx1, ry1)) = selection {
        let x0 = rx0.min(rx1).clamp(0, width as i32) as usize;
        let y0 = ry0.min(ry1).clamp(0, height as i32) as usize;
        let x1 = rx0.max(rx1).clamp(0, width as i32) as usize;
        let y1 = ry0.max(ry1).clamp(0, height as i32) as usize;

        if x1 > x0 + 1 && y1 > y0 + 1 {
            // Fast row-wise fill: dim outside selection, crystal-clear lens inside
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

            // Liquid Glass glowing lens frame around the selection cutout
            draw_liquid_glass_selection_frame(pixels, width, height, x0, y0, x1, y1, scale);

            // Compact Liquid Glass `W × H` pill above the selection
            let sel_w = x1 - x0;
            let sel_h = y1 - y0;
            let dim_label = format!("{sel_w} × {sel_h} px");
            let pill_h = (28.0 * scale).round() as i32;
            let pill_y = if (y0 as i32) > pill_h + (12.0 * scale) as i32 {
                y0 as i32 - pill_h - (8.0 * scale).round() as i32
            } else {
                y0 as i32 + (8.0 * scale).round() as i32
            };
            draw_liquid_glass_pill(
                pixels,
                width,
                height,
                x0 as i32,
                pill_y,
                false,
                &dim_label,
                13.0 * scale,
                scale,
                false,
            );

            // Subtle Liquid Glass indicator right below the box showing where translation will dock
            let below_y = y1 as i32 + (10.0 * scale).round() as i32;
            if sel_w >= (68.0 * scale) as usize
                && sel_h >= (18.0 * scale) as usize
                && below_y + pill_h + 8 < height as i32
            {
                draw_liquid_glass_pill(
                    pixels,
                    width,
                    height,
                    x0 as i32,
                    below_y,
                    false,
                    "Thả chuột • bản dịch hiện ngay bên dưới",
                    12.5 * scale,
                    scale,
                    true,
                );
            }
        } else {
            pixels[..width * height].fill(idle_veil);
        }
    } else {
        pixels[..width * height].fill(idle_veil);
    }

    // Floating top Liquid Glass instruction capsule
    draw_liquid_glass_pill(
        pixels,
        width,
        height,
        banner_center_x,
        banner_top_y,
        true,
        "Kéo khoanh vùng chữ cần dịch  •  ESC hoặc Chuột phải để hủy",
        14.0 * scale,
        scale,
        false,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_liquid_glass_selection_frame(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    scale: f32,
) {
    let glow_px = (3.0 * scale).round().max(2.0) as i32;
    let border_px = (2.0 * scale).round().max(1.0) as i32;

    // 1. Soft diffuse ice-cyan Liquid Glass outer bloom
    for d in 1..=glow_px {
        let a = (76 - (d * 18).min(64)).max(12) as u8;
        stroke_rect_alpha(
            pixels,
            width,
            height,
            x0 as i32 - d,
            y0 as i32 - d,
            x1 as i32 + d,
            y1 as i32 + d,
            118,
            202,
            255,
            a,
        );
    }

    // 2. Crisp frosted crystal rim (brighter top edge, cool cyan bottom edge)
    for d in 0..border_px {
        stroke_rect_alpha(
            pixels,
            width,
            height,
            x0 as i32 - d,
            y0 as i32 - d,
            x1 as i32 + d,
            y1 as i32 + d,
            228,
            244,
            255,
            232,
        );
    }

    // 3. Bright Liquid Glass specular L-shaped corner brackets
    let arm_x = (((x1 - x0) as f32 * 0.28).clamp(8.0 * scale, 20.0 * scale)).round() as i32;
    let arm_y = (((y1 - y0) as f32 * 0.28).clamp(8.0 * scale, 20.0 * scale)).round() as i32;
    let thick = (3.0 * scale).round().max(2.0) as i32;

    let bx0 = x0 as i32 - 1;
    let by0 = y0 as i32 - 1;
    let bx1 = x1 as i32 + 1;
    let by1 = y1 as i32 + 1;

    // Top-left
    fill_rect_blend(pixels, width, height, bx0, by0, bx0 + arm_x, by0 + thick, 255, 255, 255, 250);
    fill_rect_blend(pixels, width, height, bx0, by0, bx0 + thick, by0 + arm_y, 255, 255, 255, 250);
    // Top-right
    fill_rect_blend(pixels, width, height, bx1 - arm_x, by0, bx1, by0 + thick, 255, 255, 255, 250);
    fill_rect_blend(pixels, width, height, bx1 - thick, by0, bx1, by0 + arm_y, 255, 255, 255, 250);
    // Bottom-left
    fill_rect_blend(pixels, width, height, bx0, by1 - thick, bx0 + arm_x, by1, 178, 228, 255, 245);
    fill_rect_blend(pixels, width, height, bx0, by1 - arm_y, bx0 + thick, by1, 178, 228, 255, 245);
    // Bottom-right
    fill_rect_blend(pixels, width, height, bx1 - arm_x, by1 - thick, bx1, by1, 178, 228, 255, 245);
    fill_rect_blend(pixels, width, height, bx1 - thick, by1 - arm_y, bx1, by1, 178, 228, 255, 245);
}

#[allow(clippy::too_many_arguments)]
fn draw_liquid_glass_pill(
    pixels: &mut [u32],
    width: usize,
    height: usize,
    anchor_x: i32,
    top_y: i32,
    center_horizontally: bool,
    text: &str,
    font_px: f32,
    scale: f32,
    warm_accent: bool,
) {
    let text_w = measure_text_width(text, font_px);
    let pad_x = (15.0 * scale).round() as i32;
    let pad_y = (7.0 * scale).round() as i32;
    let pill_w = (text_w.ceil() as i32 + pad_x * 2).max((56.0 * scale) as i32);
    let pill_h = (font_px * 1.18).ceil() as i32 + pad_y * 2;
    let radius = (pill_h as f32 * 0.48).min(18.0 * scale);

    let left = if center_horizontally {
        anchor_x - pill_w / 2
    } else {
        anchor_x
    }
    .clamp(8, (width as i32 - pill_w - 8).max(8));
    let top = top_y.clamp(8, (height as i32 - pill_h - 8).max(8));

    let x0 = left;
    let y0 = top;
    let x1 = left + pill_w;
    let y1 = top + pill_h;
    let cx = (x0 + x1) as f32 * 0.5;
    let cy = (y0 + y1) as f32 * 0.5;
    let hx = pill_w as f32 * 0.5;
    let hy = pill_h as f32 * 0.5;

    let min_x = (x0 - 4).max(0);
    let max_x = (x1 + 4).min(width as i32 - 1);
    let min_y = (y0 - 4).max(0);
    let max_y = (y1 + 4).min(height as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5 - cy;
        let norm_y = ((py - y0) as f32 / pill_h.max(1) as f32).clamp(0.0, 1.0);
        let row_off = py as usize * width;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5 - cx;
            let dist = sd_rounded_box(fx, fy, hx, hy, radius);
            if dist > 2.5 {
                continue;
            }

            let idx = row_off + px as usize;
            if dist > 0.0 {
                // Soft outer ambient glass drop glow
                let glow = (1.0 - dist / 2.5).powf(1.8);
                let ga = (glow * 54.0).round() as u8;
                pixels[idx] = blend_premul_bgra(pixels[idx], 10, 18, 36, ga);
                continue;
            }

            let cov = (-dist).clamp(0.0, 1.0);
            // Frosted Liquid Glass body + subtle upper specular sheen gradient
            let sheen = ((1.0 - norm_y * 2.1).clamp(0.0, 1.0)).powf(1.6);
            let mut r = 18.0 + sheen * 46.0;
            let mut g = 26.0 + sheen * 54.0;
            let mut b = 46.0 + sheen * 64.0;
            let mut a = 204.0;

            // Crisp Fresnel specular edge highlight (bright white at top, cyan/gold caustic at bottom)
            let edge = -dist;
            let rim_w = 1.45 * scale;
            if edge < rim_w {
                let rt = (1.0 - edge / rim_w).clamp(0.0, 1.0);
                if norm_y < 0.45 {
                    let top_boost = (1.0 - norm_y / 0.45) * 0.78 + 0.22;
                    let mix = rt * top_boost;
                    r = r * (1.0 - mix) + 255.0 * mix;
                    g = g * (1.0 - mix) + 255.0 * mix;
                    b = b * (1.0 - mix) + 255.0 * mix;
                    a = (a + 44.0 * mix).min(248.0);
                } else {
                    let bot_mix = rt * 0.62;
                    let (cr, cg, cb) = if warm_accent {
                        (252.0, 218.0, 134.0)
                    } else {
                        (134.0, 206.0, 255.0)
                    };
                    r = r * (1.0 - bot_mix) + cr * bot_mix;
                    g = g * (1.0 - bot_mix) + cg * bot_mix;
                    b = b * (1.0 - bot_mix) + cb * bot_mix;
                    a = (a + 32.0 * bot_mix).min(244.0);
                }
            }

            let final_a = (a * cov).clamp(0.0, 255.0).round() as u8;
            pixels[idx] = blend_premul_bgra(
                pixels[idx],
                r.clamp(0.0, 255.0) as u8,
                g.clamp(0.0, 255.0) as u8,
                b.clamp(0.0, 255.0) as u8,
                final_a,
            );
        }
    }

    // Crisp anti-aliased Vietnamese text centered vertically inside the Liquid Glass capsule
    let text_x = (left + pad_x) as f32;
    let (tr, tg, tb) = if warm_accent {
        (252, 244, 224)
    } else {
        (244, 248, 255)
    };
    draw_text_premul_bgra(pixels, width, height, text_x, cy, text, font_px, tr, tg, tb);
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

    use super::{render_liquid_glass_snip_frame, NativeSnipOutcome};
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
            render_liquid_glass_snip_frame(
                slice,
                self.vw as usize,
                self.vh as usize,
                sel,
                self.banner_cx,
                self.banner_ty,
                self.dpi_scale,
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

    pub fn launch_native_win32_snip<F>(on_complete: F) -> bool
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
                let outcome = run_layered_snip_modal();
                on_complete(outcome);
            });

        if spawn_res.is_err() {
            SNIP_ACTIVE.store(false, Ordering::SeqCst);
            return false;
        }
        true
    }

    fn run_layered_snip_modal() -> NativeSnipOutcome {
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

        render_liquid_glass_snip_frame(&mut buf, w, h, Some((120, 90, 440, 170)), 320, 18, 1.0);

        // Outside selection must be translucent dim (alpha ~ 76, never opaque pitch black!)
        let corner = buf[0].to_le_bytes();
        assert_eq!(corner[3], 76);

        // Inside selection cutout must be crystal-clear live lens (alpha == 2)
        let center = buf[130 * w + 280].to_le_bytes();
        assert_eq!(center[3], 2);

        // Luminous glass border right along top edge of selection must be bright & crisp
        let border = buf[90 * w + 280].to_le_bytes();
        assert!(border[3] >= 220, "expected bright Liquid Glass border, got alpha={}", border[3]);
    }
}
