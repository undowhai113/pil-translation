//! Smart OCR image preprocessing, perceptual change detection, and image hashing.
//!
//! Automatically detects dark-mode screenshots (mean luminance < 110) and inverts
//! them to crisp dark-on-light text, upscales small crops (< 120 px tall) with
//! Lanczos3 resampling, applies robust contrast stretching + mild unsharp masking,
//! adds a quiet white margin, and preserves exact coordinate back-mapping.

use image::imageops::{self, FilterType};
use image::{DynamicImage, GenericImageView, GrayImage, Luma};
use imageproc::contrast::stretch_contrast_mut;
use sha2::{Digest, Sha256};

/// Quiet white border added around preprocessed images (in pixels).
const QUIET_BORDER_PX: u32 = 16;

/// Mean luminance threshold below which an image is treated as dark-mode and inverted.
pub const DARK_MODE_LUMINANCE_THRESHOLD: f32 = 110.0;

/// Metadata recorded during [`preprocess_for_ocr`] so OCR bounding boxes can be
/// mapped accurately back onto original screenshot coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PreprocessMeta {
    pub orig_width: u32,
    pub orig_height: u32,
    pub scale: f32,
    pub pad_x: u32,
    pub pad_y: u32,
    pub inverted: bool,
    pub mean_luminance: f32,
}

impl PreprocessMeta {
    /// Maps a bounding box `(x, y, w, h)` in preprocessed coordinates back into
    /// the original image coordinate space, clamped cleanly to image bounds.
    pub fn map_box_to_original(&self, x: i32, y: i32, w: u32, h: u32) -> (i32, i32, u32, u32) {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        let ox = ((x as f32 - self.pad_x as f32) / scale).round() as i32;
        let oy = ((y as f32 - self.pad_y as f32) / scale).round() as i32;
        let ow = ((w as f32) / scale).round().max(1.0) as u32;
        let oh = ((h as f32) / scale).round().max(1.0) as u32;

        if self.orig_width == 0 || self.orig_height == 0 {
            return (0, 0, 0, 0);
        }

        let clamped_x = ox.clamp(0, self.orig_width.saturating_sub(1) as i32);
        let clamped_y = oy.clamp(0, self.orig_height.saturating_sub(1) as i32);
        let max_w = self.orig_width.saturating_sub(clamped_x as u32).max(1);
        let max_h = self.orig_height.saturating_sub(clamped_y as u32).max(1);

        (clamped_x, clamped_y, ow.min(max_w), oh.min(max_h))
    }
}

/// Preprocesses an image for OCR using automatic dark-mode detection.
pub fn preprocess_for_ocr(img: &DynamicImage) -> (DynamicImage, PreprocessMeta) {
    preprocess_for_ocr_with_invert(img, None)
}

/// Preprocesses an image for OCR, optionally overriding dark-mode inversion
/// (used by `OcrManager` when auto-retrying the opposite polarity).
pub fn preprocess_for_ocr_with_invert(
    img: &DynamicImage,
    force_invert: Option<bool>,
) -> (DynamicImage, PreprocessMeta) {
    let (orig_width, orig_height) = img.dimensions();
    if orig_width == 0 || orig_height == 0 {
        let blank = GrayImage::from_pixel(1, 1, Luma([255u8]));
        return (
            DynamicImage::ImageLuma8(blank),
            PreprocessMeta {
                orig_width: 0,
                orig_height: 0,
                scale: 1.0,
                pad_x: 0,
                pad_y: 0,
                inverted: false,
                mean_luminance: 255.0,
            },
        );
    }

    let mut gray = img.to_luma8();
    let mean_luminance = compute_mean_luminance(&gray);
    let inverted = force_invert.unwrap_or(mean_luminance < DARK_MODE_LUMINANCE_THRESHOLD);

    if inverted {
        for px in gray.as_mut() {
            *px = 255u8.saturating_sub(*px);
        }
    }

    // 1. Upscale small crops (height < 120 px) with Lanczos3 so thin diacritics stay sharp.
    let raw_scale: f32 = if orig_height < 40 {
        3.0
    } else if orig_height < 80 {
        2.5
    } else if orig_height < 120 {
        2.0
    } else {
        1.0
    };

    // Guard against huge aspect ratios exceeding reasonable OCR canvas size.
    let max_dim_cap = 2400.0_f32;
    let capped_scale = raw_scale
        .min(max_dim_cap / (orig_width.max(1) as f32))
        .min(max_dim_cap / (orig_height.max(1) as f32))
        .max(1.0);

    let (mut working, actual_scale) = if capped_scale > 1.01 {
        let new_w = ((orig_width as f32) * capped_scale).round().max(1.0) as u32;
        let new_h = ((orig_height as f32) * capped_scale).round().max(1.0) as u32;
        let resized = imageops::resize(&gray, new_w, new_h, FilterType::Lanczos3);
        let eff_scale = new_h as f32 / orig_height as f32;
        (resized, eff_scale)
    } else {
        (gray, 1.0)
    };

    // 2. Robust contrast stretch (near-min to near-max, preserving thin text strokes).
    let (low, high) = robust_intensity_bounds(&working);
    if high > low.saturating_add(16) && (low > 8 || high < 247) {
        stretch_contrast_mut(&mut working, low, high, 0, 255);
    }

    // 3. Mild unsharp mask to crisp letter edges without halos on Vietnamese accents.
    let sharpened = imageops::unsharpen(&working, 0.8, 5);

    // 4. Add a quiet white border around the text canvas.
    let pad = QUIET_BORDER_PX;
    let out_w = sharpened.width().saturating_add(pad * 2);
    let out_h = sharpened.height().saturating_add(pad * 2);
    let mut padded = GrayImage::from_pixel(out_w, out_h, Luma([255u8]));
    imageops::overlay(&mut padded, &sharpened, i64::from(pad), i64::from(pad));

    let meta = PreprocessMeta {
        orig_width,
        orig_height,
        scale: actual_scale,
        pad_x: pad,
        pad_y: pad,
        inverted,
        mean_luminance,
    };

    (DynamicImage::ImageLuma8(padded), meta)
}

/// Computes a fast, deterministic SHA-256 hex fingerprint for an image
/// (incorporating dimensions and a 32x32 grayscale thumbnail).
pub fn compute_image_hash(img: &DynamicImage) -> String {
    let (w, h) = img.dimensions();
    let mut hasher = Sha256::new();
    hasher.update(w.to_le_bytes());
    hasher.update(h.to_le_bytes());

    if w > 0 && h > 0 {
        let thumb = imageops::resize(&img.to_luma8(), 32, 32, FilterType::Triangle);
        hasher.update(thumb.as_raw());
    }

    let digest = hasher.finalize();
    let mut hex = String::with_capacity(32);
    for byte in &digest[..16] {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

/// Returns `true` if two captured frames differ visually by at least `threshold`.
///
/// `threshold` is expected in `0.0..=1.0` (e.g. `0.02` for 2% difference). Values
/// greater than `1.0` are normalized by dividing by `255.0` for ergonomic safety.
pub fn images_changed(a: &DynamicImage, b: &DynamicImage, threshold: f32) -> bool {
    let (aw, ah) = a.dimensions();
    let (bw, bh) = b.dimensions();
    if aw != bw || ah != bh {
        return true;
    }
    if aw == 0 || ah == 0 {
        return false;
    }

    let norm_threshold = if threshold > 1.0 {
        (threshold / 255.0).clamp(0.0, 1.0)
    } else {
        threshold.max(0.0)
    };

    let ta = imageops::resize(&a.to_luma8(), 64, 64, FilterType::Triangle);
    let tb = imageops::resize(&b.to_luma8(), 64, 64, FilterType::Triangle);

    let raw_a = ta.as_raw();
    let raw_b = tb.as_raw();
    let total = raw_a.len().max(1) as f32;

    let mut abs_diff_sum: u64 = 0;
    let mut significant_pixels: u64 = 0;

    for (&pa, &pb) in raw_a.iter().zip(raw_b.iter()) {
        let diff = pa.abs_diff(pb);
        abs_diff_sum += u64::from(diff);
        if diff >= 16 {
            significant_pixels += 1;
        }
    }

    let mean_abs_diff = (abs_diff_sum as f32) / (total * 255.0);
    let changed_pixel_ratio = (significant_pixels as f32) / total;

    if norm_threshold <= 0.0 {
        return abs_diff_sum > 0;
    }

    mean_abs_diff >= norm_threshold || changed_pixel_ratio >= norm_threshold
}

fn compute_mean_luminance(gray: &GrayImage) -> f32 {
    let raw = gray.as_raw();
    if raw.is_empty() {
        return 255.0;
    }
    let sum: u64 = raw.iter().map(|&v| u64::from(v)).sum();
    (sum as f32) / (raw.len() as f32)
}

fn robust_intensity_bounds(gray: &GrayImage) -> (u8, u8) {
    let raw = gray.as_raw();
    if raw.is_empty() {
        return (0, 255);
    }

    let mut hist = [0u64; 256];
    for &v in raw {
        hist[usize::from(v)] += 1;
    }

    let total = raw.len() as u64;
    // Use 0.05% tail cutoffs so even sparse text strokes keep full contrast while
    // ignoring single hot/dead outlier pixels.
    let low_cutoff = (total / 2000).max(1);
    let high_cutoff = total.saturating_sub(low_cutoff);

    let mut acc = 0u64;
    let mut low = 0u8;
    for (idx, &count) in hist.iter().enumerate() {
        acc += count;
        if acc >= low_cutoff {
            low = idx as u8;
            break;
        }
    }

    let mut acc_hi = 0u64;
    let mut high = 255u8;
    for (idx, &count) in hist.iter().enumerate() {
        acc_hi += count;
        if acc_hi >= high_cutoff {
            high = idx as u8;
            break;
        }
    }

    (low, high)
}
