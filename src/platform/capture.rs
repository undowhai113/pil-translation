//! Native multi-monitor screen capture and HiDPI awareness utilities for Pili.

use image::{imageops, DynamicImage, RgbaImage};
use thiserror::Error;
use tracing::warn;

use crate::models::ScreenRect;

/// Default fallback screen geometry used on headless/CI systems where no monitor is attached.
pub const DEFAULT_FALLBACK_SCREEN: ScreenRect = ScreenRect {
    x: 0,
    y: 0,
    width: 1920,
    height: 1080,
};

/// Errors produced by [`ScreenCapture`].
#[derive(Debug, Error)]
pub enum CaptureError {
    #[error("No active display or monitor available: {0}")]
    NoDisplay(String),
    #[error("Failed to capture monitor image: {0}")]
    CaptureFailed(String),
    #[error("Invalid capture region: {0:?}")]
    InvalidRegion(ScreenRect),
}

/// Snapshot of a single monitor's geometry and captured pixels, used for pure
/// multi-monitor compositing and unit testing.
#[derive(Debug, Clone)]
pub struct MonitorSnapshot {
    pub rect: ScreenRect,
    pub image: RgbaImage,
}

/// Enables Per-Monitor V2 DPI awareness on Windows so virtual desktop coordinates and
/// captured pixels align crisply on scaled/multi-monitor setups.
///
/// This is a no-op on Linux and macOS.
#[cfg(target_os = "windows")]
pub fn enable_windows_dpi_awareness() {
    use windows::Win32::UI::HiDpi::{
        SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    };
    use windows::Win32::UI::WindowsAndMessaging::SetProcessDPIAware;

    // SAFETY: Process-wide Win32 DPI awareness configuration invoked once at startup
    // prior to creating any windows.
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_err() {
            let _ = SetProcessDPIAware();
        }
    }
}

/// Enables Per-Monitor V2 DPI awareness on Windows. No-op on non-Windows targets.
#[cfg(not(target_os = "windows"))]
pub fn enable_windows_dpi_awareness() {}

/// Cross-platform native screen capture built on [`xcap`].
pub struct ScreenCapture;

impl ScreenCapture {
    /// Enables Per-Monitor V2 DPI awareness on Windows (no-op on Linux/macOS).
    pub fn enable_windows_dpi_awareness() {
        enable_windows_dpi_awareness();
    }

    /// Returns the primary monitor's DPI scale factor (e.g. `1.0`, `1.25`, `1.5`, `2.0`).
    pub fn primary_scale_factor() -> f32 {
        let Ok(monitors) = xcap::Monitor::all() else {
            return 1.0;
        };
        monitors
            .iter()
            .find(|m| m.is_primary() && m.width() > 0 && m.height() > 0)
            .or_else(|| monitors.iter().find(|m| m.width() > 0 && m.height() > 0))
            .map(|m| sanitize_scale_factor(m.scale_factor()))
            .unwrap_or(1.0)
    }

    /// Returns the bounding rectangle covering all attached monitors in virtual desktop
    /// **physical** pixel coordinates (supporting negative X/Y origins on multi-monitor setups).
    ///
    /// Gracefully falls back to [`DEFAULT_FALLBACK_SCREEN`] in headless environments.
    pub fn virtual_screen_rect() -> ScreenRect {
        let Ok(monitors) = xcap::Monitor::all() else {
            return DEFAULT_FALLBACK_SCREEN;
        };
        if monitors.is_empty() {
            return DEFAULT_FALLBACK_SCREEN;
        }
        let rects: Vec<ScreenRect> = monitors
            .iter()
            .filter(|m| m.width() > 0 && m.height() > 0)
            .map(|m| ScreenRect {
                x: m.x(),
                y: m.y(),
                width: m.width(),
                height: m.height(),
            })
            .collect();
        compute_virtual_bounds(&rects).unwrap_or(DEFAULT_FALLBACK_SCREEN)
    }

    /// Returns the virtual desktop bounding rectangle converted into **logical UI points**
    /// (suitable for `egui::ViewportBuilder::with_position` / `with_inner_size`).
    pub fn virtual_screen_logical_rect() -> ScreenRect {
        let phys = Self::virtual_screen_rect();
        let scale = Self::primary_scale_factor();
        scale_rect_to_logical(phys, scale)
    }

    /// Returns the primary monitor's rectangle in **physical** pixel coordinates, falling back
    /// to the first monitor or [`DEFAULT_FALLBACK_SCREEN`] when running headless.
    pub fn primary_screen_rect() -> ScreenRect {
        let Ok(monitors) = xcap::Monitor::all() else {
            return DEFAULT_FALLBACK_SCREEN;
        };
        if let Some(primary) = monitors
            .iter()
            .find(|m| m.is_primary() && m.width() > 0 && m.height() > 0)
            .or_else(|| monitors.iter().find(|m| m.width() > 0 && m.height() > 0))
        {
            return ScreenRect {
                x: primary.x(),
                y: primary.y(),
                width: primary.width(),
                height: primary.height(),
            };
        }
        DEFAULT_FALLBACK_SCREEN
    }

    /// Returns the primary monitor's visible work area in **logical UI points**
    /// (`physical_pixels / scale_factor`).
    ///
    /// Using logical points prevents `egui`/`winit` windows from spawning off-screen on
    /// HiDPI Windows setups (125% / 150% / 200% scaling).
    pub fn primary_screen_logical_rect() -> ScreenRect {
        let scale = Self::primary_scale_factor();
        #[cfg(target_os = "windows")]
        {
            if let Some(work_area_phys) = windows_primary_work_area_physical() {
                return scale_rect_to_logical(work_area_phys, scale);
            }
        }
        scale_rect_to_logical(Self::primary_screen_rect(), scale)
    }

    /// Captures the full virtual desktop across all attached monitors, cleanly handling
    /// negative coordinates and multi-monitor layouts.
    pub fn capture_fullscreen() -> Result<(DynamicImage, ScreenRect), CaptureError> {
        let monitors = xcap::Monitor::all().map_err(|e| CaptureError::NoDisplay(e.to_string()))?;
        if monitors.is_empty() {
            return Err(CaptureError::NoDisplay("xcap returned 0 monitors".to_string()));
        }

        let mut snapshots = Vec::with_capacity(monitors.len());
        let mut last_err = None;
        for monitor in &monitors {
            if monitor.width() == 0 || monitor.height() == 0 {
                continue;
            }
            match monitor.capture_image() {
                Ok(img) => {
                    snapshots.push(MonitorSnapshot {
                        rect: ScreenRect {
                            x: monitor.x(),
                            y: monitor.y(),
                            width: monitor.width(),
                            height: monitor.height(),
                        },
                        image: img,
                    });
                }
                Err(err) => {
                    warn!("Failed to capture monitor '{}': {err}", monitor.name());
                    last_err = Some(err.to_string());
                }
            }
        }

        if snapshots.is_empty() {
            return Err(CaptureError::CaptureFailed(
                last_err.unwrap_or_else(|| "no valid monitors captured".to_string()),
            ));
        }

        composite_monitors(&snapshots)
    }

    /// Captures a specific rectangle in virtual desktop coordinates, clamping bounds safely.
    pub fn capture_region(rect: ScreenRect) -> Result<DynamicImage, CaptureError> {
        if rect.width == 0 || rect.height == 0 {
            return Err(CaptureError::InvalidRegion(rect));
        }

        // Fast path: if a single monitor fully contains the requested region, capture only
        // that monitor instead of every attached display.
        if let Ok(monitors) = xcap::Monitor::all() {
            let req_right = i64::from(rect.x) + i64::from(rect.width);
            let req_bottom = i64::from(rect.y) + i64::from(rect.height);

            if let Some(mon) = monitors.iter().find(|m| {
                let mx = i64::from(m.x());
                let my = i64::from(m.y());
                let mr = mx + i64::from(m.width());
                let mb = my + i64::from(m.height());
                m.width() > 0
                    && m.height() > 0
                    && i64::from(rect.x) >= mx
                    && i64::from(rect.y) >= my
                    && req_right <= mr
                    && req_bottom <= mb
            }) {
                if let Ok(img) = mon.capture_image() {
                    let mon_rect = ScreenRect {
                        x: mon.x(),
                        y: mon.y(),
                        width: mon.width(),
                        height: mon.height(),
                    };
                    return crop_from_virtual(&DynamicImage::ImageRgba8(img), mon_rect, rect);
                }
            }
        }

        let (full_img, virtual_rect) = Self::capture_fullscreen()?;
        crop_from_virtual(&full_img, virtual_rect, rect)
    }
}

/// Computes the union bounding box of a list of monitor rectangles.
pub fn compute_virtual_bounds(rects: &[ScreenRect]) -> Option<ScreenRect> {
    let mut min_x = i64::MAX;
    let mut min_y = i64::MAX;
    let mut max_x = i64::MIN;
    let mut max_y = i64::MIN;

    let mut found = false;
    for r in rects {
        if r.width == 0 || r.height == 0 {
            continue;
        }
        found = true;
        let x0 = i64::from(r.x);
        let y0 = i64::from(r.y);
        let x1 = x0 + i64::from(r.width);
        let y1 = y0 + i64::from(r.height);
        min_x = min_x.min(x0);
        min_y = min_y.min(y0);
        max_x = max_x.max(x1);
        max_y = max_y.max(y1);
    }

    if !found || max_x <= min_x || max_y <= min_y {
        return None;
    }

    Some(ScreenRect {
        x: min_x.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        y: min_y.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
        width: (max_x - min_x).min(i64::from(u32::MAX)) as u32,
        height: (max_y - min_y).min(i64::from(u32::MAX)) as u32,
    })
}

/// Composites one or more captured monitor snapshots into a single virtual desktop image.
///
/// Single-monitor captures preserve native HiDPI pixel resolution directly; multi-monitor
/// captures are placed into a unified canvas using `(monitor.x - min_x, monitor.y - min_y)`
/// so negative monitor coordinates are handled cleanly.
pub fn composite_monitors(
    snapshots: &[MonitorSnapshot],
) -> Result<(DynamicImage, ScreenRect), CaptureError> {
    if snapshots.is_empty() {
        return Err(CaptureError::NoDisplay("no monitor snapshots provided".to_string()));
    }

    if snapshots.len() == 1 {
        let snap = &snapshots[0];
        let rect = if snap.rect.width > 0 && snap.rect.height > 0 {
            snap.rect
        } else {
            ScreenRect {
                x: snap.rect.x,
                y: snap.rect.y,
                width: snap.image.width(),
                height: snap.image.height(),
            }
        };
        return Ok((DynamicImage::ImageRgba8(snap.image.clone()), rect));
    }

    let rects: Vec<ScreenRect> = snapshots.iter().map(|s| s.rect).collect();
    let bounds = compute_virtual_bounds(&rects)
        .ok_or_else(|| CaptureError::CaptureFailed("empty virtual screen bounds".to_string()))?;

    let mut canvas = RgbaImage::new(bounds.width, bounds.height);
    for snap in snapshots {
        if snap.rect.width == 0 || snap.rect.height == 0 {
            continue;
        }
        let offset_x = i64::from(snap.rect.x) - i64::from(bounds.x);
        let offset_y = i64::from(snap.rect.y) - i64::from(bounds.y);
        if snap.image.width() == snap.rect.width && snap.image.height() == snap.rect.height {
            imageops::overlay(&mut canvas, &snap.image, offset_x, offset_y);
        } else {
            let resized = imageops::resize(
                &snap.image,
                snap.rect.width,
                snap.rect.height,
                imageops::FilterType::Triangle,
            );
            imageops::overlay(&mut canvas, &resized, offset_x, offset_y);
        }
    }

    Ok((DynamicImage::ImageRgba8(canvas), bounds))
}

/// Crops `target` (in virtual desktop logical/screen coordinates) out of `full_img`
/// covering `virtual_rect`, clamping cleanly to image bounds and preserving HiDPI scale.
pub fn crop_from_virtual(
    full_img: &DynamicImage,
    virtual_rect: ScreenRect,
    target: ScreenRect,
) -> Result<DynamicImage, CaptureError> {
    if target.width == 0
        || target.height == 0
        || virtual_rect.width == 0
        || virtual_rect.height == 0
        || full_img.width() == 0
        || full_img.height() == 0
    {
        return Err(CaptureError::InvalidRegion(target));
    }

    let scale_x = full_img.width() as f64 / f64::from(virtual_rect.width);
    let scale_y = full_img.height() as f64 / f64::from(virtual_rect.height);

    let rel_x0 = (f64::from(target.x) - f64::from(virtual_rect.x)) * scale_x;
    let rel_y0 = (f64::from(target.y) - f64::from(virtual_rect.y)) * scale_y;
    let rel_x1 = rel_x0 + f64::from(target.width) * scale_x;
    let rel_y1 = rel_y0 + f64::from(target.height) * scale_y;

    let img_w = full_img.width() as f64;
    let img_h = full_img.height() as f64;

    let x0 = rel_x0.floor().clamp(0.0, img_w) as u32;
    let y0 = rel_y0.floor().clamp(0.0, img_h) as u32;
    let x1 = rel_x1.ceil().clamp(0.0, img_w) as u32;
    let y1 = rel_y1.ceil().clamp(0.0, img_h) as u32;

    if x1 <= x0 || y1 <= y0 {
        return Err(CaptureError::InvalidRegion(target));
    }

    Ok(full_img.crop_imm(x0, y0, x1 - x0, y1 - y0))
}

/// Clamps a reported monitor scale factor into a safe positive range (`[0.5, 6.0]`).
pub fn sanitize_scale_factor(raw: f32) -> f32 {
    if raw.is_finite() && (0.5..=6.0).contains(&raw) {
        raw
    } else {
        1.0
    }
}

/// Converts a physical-pixel [`ScreenRect`] into logical UI points by dividing by `scale_factor`.
pub fn scale_rect_to_logical(rect: ScreenRect, scale_factor: f32) -> ScreenRect {
    let scale = sanitize_scale_factor(scale_factor);
    ScreenRect {
        x: (rect.x as f32 / scale).round() as i32,
        y: (rect.y as f32 / scale).round() as i32,
        width: ((rect.width as f32 / scale).round().max(1.0)) as u32,
        height: ((rect.height as f32 / scale).round().max(1.0)) as u32,
    }
}

/// Converts a logical-point [`ScreenRect`] into physical pixels by multiplying by `scale_factor`.
pub fn scale_rect_to_physical(rect: ScreenRect, scale_factor: f32) -> ScreenRect {
    let scale = sanitize_scale_factor(scale_factor);
    ScreenRect {
        x: (rect.x as f32 * scale).round() as i32,
        y: (rect.y as f32 * scale).round() as i32,
        width: ((rect.width as f32 * scale).round().max(1.0)) as u32,
        height: ((rect.height as f32 * scale).round().max(1.0)) as u32,
    }
}

#[cfg(target_os = "windows")]
fn windows_primary_work_area_physical() -> Option<ScreenRect> {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPI_GETWORKAREA, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
    };

    let mut rect = RECT::default();
    // SAFETY: `rect` is a valid mutable Win32 `RECT` pointer passed to `SPI_GETWORKAREA`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&mut rect as *mut RECT).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .is_ok()
    };
    if !ok {
        return None;
    }
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    if width <= 0 || height <= 0 {
        return None;
    }
    Some(ScreenRect {
        x: rect.left,
        y: rect.top,
        width: width as u32,
        height: height as u32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn composite_handles_negative_multi_monitor_coords() {
        let mut left = RgbaImage::from_pixel(100, 80, Rgba([255, 0, 0, 255]));
        left.put_pixel(10, 10, Rgba([10, 20, 30, 255]));
        let right = RgbaImage::from_pixel(200, 100, Rgba([0, 255, 0, 255]));

        let (img, bounds) = composite_monitors(&[
            MonitorSnapshot {
                rect: ScreenRect {
                    x: -100,
                    y: 20,
                    width: 100,
                    height: 80,
                },
                image: left,
            },
            MonitorSnapshot {
                rect: ScreenRect {
                    x: 0,
                    y: 0,
                    width: 200,
                    height: 100,
                },
                image: right,
            },
        ])
        .expect("compositing succeeds");

        assert_eq!(
            bounds,
            ScreenRect {
                x: -100,
                y: 0,
                width: 300,
                height: 100
            }
        );
        let rgba = img.to_rgba8();
        assert_eq!(rgba.get_pixel(10, 30), &Rgba([10, 20, 30, 255]));
        assert_eq!(rgba.get_pixel(150, 50), &Rgba([0, 255, 0, 255]));
    }

    #[test]
    fn crop_clamps_out_of_bounds_and_scales_hidpi() {
        let img = DynamicImage::ImageRgba8(RgbaImage::from_pixel(400, 200, Rgba([1, 2, 3, 255])));
        let vrect = ScreenRect {
            x: -100,
            y: 0,
            width: 200,
            height: 100,
        };
        // Region extends past left and bottom edges; should clamp safely at 2x scale.
        let cropped = crop_from_virtual(
            &img,
            vrect,
            ScreenRect {
                x: -120,
                y: 50,
                width: 60,
                height: 100,
            },
        )
        .expect("clamped crop succeeds");
        assert_eq!(cropped.width(), 80); // (-100..-60) = 40 logical * 2 = 80px
        assert_eq!(cropped.height(), 100); // (50..100) = 50 logical * 2 = 100px
    }

    #[test]
    fn hidpi_logical_and_physical_rect_conversion_is_exact() {
        let phys_1080p = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let logical_150 = scale_rect_to_logical(phys_1080p, 1.5);
        assert_eq!(
            logical_150,
            ScreenRect {
                x: 0,
                y: 0,
                width: 1280,
                height: 720,
            }
        );

        let back_to_phys = scale_rect_to_physical(logical_150, 1.5);
        assert_eq!(back_to_phys, phys_1080p);

        // Invalid scale factors sanitize to 1.0 safely
        assert_eq!(scale_rect_to_logical(phys_1080p, 0.0), phys_1080p);
        assert_eq!(scale_rect_to_logical(phys_1080p, f32::NAN), phys_1080p);
    }
}
