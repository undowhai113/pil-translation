//! Native Windows 10/11 WinRT OCR backend (`windows::Media::Ocr::OcrEngine`).
//!
//! Runs directly against Windows' built-in OCR engine with zero external binaries
//! required on Windows, and compiles to a clean unavailable stub on Linux/macOS.

use image::DynamicImage;

use crate::models::OcrResult;
use crate::ocr::preprocess::PreprocessMeta;

/// Native Windows 10/11 WinRT OCR engine wrapper.
#[derive(Debug, Default)]
pub struct WindowsOcr;

impl WindowsOcr {
    /// Creates a new `WindowsOcr` wrapper.
    pub fn new() -> Self {
        Self
    }

    /// Returns `true` if Windows WinRT OCR is available with at least one recognizer language.
    #[cfg(target_os = "windows")]
    pub fn is_available(&self) -> bool {
        use windows::Media::Ocr::OcrEngine;

        OcrEngine::AvailableRecognizerLanguages()
            .and_then(|langs| langs.Size())
            .map(|count| count > 0)
            .unwrap_or(false)
            || OcrEngine::TryCreateFromUserProfileLanguages().is_ok()
    }

    /// Always returns `false` on non-Windows platforms.
    #[cfg(not(target_os = "windows"))]
    pub fn is_available(&self) -> bool {
        false
    }

    /// Lists installed Windows OCR language tags (e.g., `"en-US"`, `"vi-VN"`).
    #[cfg(target_os = "windows")]
    pub fn available_languages(&self) -> Vec<String> {
        use windows::Media::Ocr::OcrEngine;

        let Ok(langs) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let Ok(size) = langs.Size() else {
            return Vec::new();
        };
        let mut out = Vec::with_capacity(size as usize);
        for idx in 0..size {
            if let Ok(lang) = langs.GetAt(idx) {
                if let Ok(tag) = lang.LanguageTag() {
                    out.push(tag.to_string());
                }
            }
        }
        out
    }

    /// Returns an empty list on non-Windows platforms.
    #[cfg(not(target_os = "windows"))]
    pub fn available_languages(&self) -> Vec<String> {
        Vec::new()
    }

    /// Runs native Windows WinRT OCR on a preprocessed image and maps boxes back to original coords.
    #[cfg(target_os = "windows")]
    pub fn recognize(
        &self,
        preprocessed: &DynamicImage,
        configured_langs: &[String],
        meta: &PreprocessMeta,
    ) -> OcrResult {
        use std::time::Instant;

        use image::imageops::{self, FilterType};
        use unicode_normalization::UnicodeNormalization;
        use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
        use windows::Media::Ocr::OcrEngine;
        use windows::Storage::Streams::DataWriter;

        use crate::models::OcrBox;

        let start = Instant::now();

        let engine = match create_winrt_engine(configured_langs) {
            Ok(eng) => eng,
            Err(err) => {
                return OcrResult {
                    engine: "windows_ocr".to_string(),
                    duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                    error: Some(err),
                    ..OcrResult::default()
                };
            }
        };

        // Respect WinRT OcrEngine::MaxImageDimension (typically 2600px) to prevent E_INVALIDARG.
        let max_dim = OcrEngine::MaxImageDimension().unwrap_or(2600).max(64);
        let (pw, ph) = (preprocessed.width(), preprocessed.height());
        let (img_for_ocr, extra_scale) = if pw > max_dim || ph > max_dim {
            let ratio = (max_dim as f32 / pw as f32).min(max_dim as f32 / ph as f32);
            let nw = ((pw as f32) * ratio).floor().max(1.0) as u32;
            let nh = ((ph as f32) * ratio).floor().max(1.0) as u32;
            let resized = DynamicImage::ImageRgb8(imageops::resize(
                &preprocessed.to_rgb8(),
                nw,
                nh,
                FilterType::Lanczos3,
            ));
            (resized, nw as f32 / pw.max(1) as f32)
        } else {
            (preprocessed.clone(), 1.0_f32)
        };

        // Convert to Bgra8 (alpha=255) which is universally supported by Windows OcrEngine.
        let rgb = img_for_ocr.to_rgb8();
        let width = rgb.width() as i32;
        let height = rgb.height() as i32;
        let mut bgra = Vec::with_capacity((rgb.width() * rgb.height() * 4) as usize);
        for pixel in rgb.pixels() {
            bgra.push(pixel[2]); // B
            bgra.push(pixel[1]); // G
            bgra.push(pixel[0]); // R
            bgra.push(255u8); // A
        }

        let bitmap_result: windows::core::Result<SoftwareBitmap> = (|| {
            let writer = DataWriter::new()?;
            writer.WriteBytes(&bgra)?;
            let buffer = writer.DetachBuffer()?;
            SoftwareBitmap::CreateCopyWithAlphaFromBuffer(
                &buffer,
                BitmapPixelFormat::Bgra8,
                width,
                height,
                BitmapAlphaMode::Premultiplied,
            )
        })();

        let bitmap = match bitmap_result {
            Ok(bmp) => bmp,
            Err(err) => {
                return OcrResult {
                    engine: "windows_ocr".to_string(),
                    duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                    error: Some(format!("Failed to build WinRT SoftwareBitmap: {err}")),
                    ..OcrResult::default()
                };
            }
        };

        let winrt_result = match engine.RecognizeAsync(&bitmap).and_then(|op| op.get()) {
            Ok(res) => res,
            Err(err) => {
                return OcrResult {
                    engine: "windows_ocr".to_string(),
                    duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                    error: Some(format!("Windows OCR recognition failed: {err}")),
                    ..OcrResult::default()
                };
            }
        };

        let mut lines_text: Vec<String> = Vec::new();
        let mut boxes: Vec<OcrBox> = Vec::new();
        let inv_extra = if extra_scale > 0.0 {
            1.0 / extra_scale
        } else {
            1.0
        };

        if let Ok(lines) = winrt_result.Lines() {
            let line_count = lines.Size().unwrap_or(0);
            for li in 0..line_count {
                let Ok(line) = lines.GetAt(li) else {
                    continue;
                };
                if let Ok(line_text) = line.Text() {
                    let clean_line: String = line_text.to_string().trim().nfc().collect();
                    if !clean_line.is_empty() {
                        lines_text.push(clean_line);
                    }
                }
                if let Ok(words) = line.Words() {
                    let word_count = words.Size().unwrap_or(0);
                    for wi in 0..word_count {
                        let Ok(word) = words.GetAt(wi) else {
                            continue;
                        };
                        let Ok(word_text) = word.Text() else {
                            continue;
                        };
                        let clean_word: String = word_text.to_string().trim().nfc().collect();
                        if clean_word.is_empty() {
                            continue;
                        }
                        if let Ok(rect) = word.BoundingRect() {
                            let pre_x = (rect.X * inv_extra).round() as i32;
                            let pre_y = (rect.Y * inv_extra).round() as i32;
                            let pre_w = (rect.Width * inv_extra).round().max(1.0) as u32;
                            let pre_h = (rect.Height * inv_extra).round().max(1.0) as u32;
                            let (ox, oy, ow, oh) =
                                meta.map_box_to_original(pre_x, pre_y, pre_w, pre_h);
                            boxes.push(OcrBox {
                                text: clean_word,
                                x: ox,
                                y: oy,
                                width: ow,
                                height: oh,
                                confidence: 0.92,
                            });
                        }
                    }
                }
            }
        }

        let full_text: String = if lines_text.is_empty() {
            winrt_result
                .Text()
                .map(|t| t.to_string().trim().nfc().collect())
                .unwrap_or_default()
        } else {
            lines_text.join("\n")
        };

        let confidence = if full_text.is_empty() { 0.0 } else { 0.92 };

        OcrResult {
            text: full_text,
            boxes,
            engine: "windows_ocr".to_string(),
            confidence,
            duration_ms: start.elapsed().as_secs_f64() * 1000.0,
            image_hash: String::new(),
            error: None,
        }
    }

    /// Unavailable stub on Linux/macOS.
    #[cfg(not(target_os = "windows"))]
    pub fn recognize(
        &self,
        _preprocessed: &DynamicImage,
        _configured_langs: &[String],
        _meta: &PreprocessMeta,
    ) -> OcrResult {
        OcrResult {
            engine: "windows_ocr".to_string(),
            error: Some("Windows OCR is only available on Windows".to_string()),
            ..OcrResult::default()
        }
    }
}

#[cfg(target_os = "windows")]
fn create_winrt_engine(
    configured_langs: &[String],
) -> Result<windows::Media::Ocr::OcrEngine, String> {
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Media::Ocr::OcrEngine;

    for code in configured_langs {
        for tag in candidate_winrt_tags(code) {
            if let Ok(lang) = Language::CreateLanguage(&HSTRING::from(tag)) {
                if OcrEngine::IsLanguageSupported(&lang).unwrap_or(false) {
                    if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                        return Ok(eng);
                    }
                }
            }
        }
    }
    OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|e| format!("No supported Windows OCR language pack installed: {e}"))
}

#[cfg(target_os = "windows")]
fn candidate_winrt_tags(code: &str) -> Vec<&str> {
    match code.trim().to_ascii_lowercase().as_str() {
        "en" => vec!["en-US", "en-GB", "en"],
        "vi" => vec!["vi-VN", "vi"],
        "ja" => vec!["ja-JP", "ja"],
        "ko" => vec!["ko-KR", "ko"],
        "zh" | "zh-cn" | "zh-hans" => vec!["zh-Hans-CN", "zh-CN", "zh"],
        "zh-tw" | "zh-hant" => vec!["zh-Hant-TW", "zh-TW"],
        "fr" => vec!["fr-FR", "fr"],
        "de" => vec!["de-DE", "de"],
        "es" => vec!["es-ES", "es"],
        "ru" => vec!["ru-RU", "ru"],
        _ => vec![code.trim()],
    }
}
