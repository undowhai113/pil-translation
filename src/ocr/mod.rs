//! OCR orchestration manager (`OcrManager`) and smart image preprocessing utilities.
//!
//! Prioritizes native Windows 10/11 WinRT OCR on Windows and Tesseract CLI
//! cross-platform, with automatic dark/light polarity retry when the first pass
//! yields empty text.

pub mod preprocess;
pub mod tesseract;
pub mod windows_ocr;

use std::sync::RwLock;
use std::time::Instant;

use image::{DynamicImage, GenericImageView};

use crate::models::{AppConfig, OcrResult};

pub use preprocess::{
    compute_image_hash, images_changed, preprocess_for_ocr, preprocess_for_ocr_with_invert,
    PreprocessMeta,
};
pub use tesseract::TesseractOcr;
pub use windows_ocr::WindowsOcr;

/// Thread-safe OCR manager supporting native Windows OCR and Tesseract CLI.
pub struct OcrManager {
    config: RwLock<AppConfig>,
    windows_ocr: WindowsOcr,
    tesseract: TesseractOcr,
}

impl OcrManager {
    /// Creates a new `OcrManager` backed by `config`.
    pub fn new(config: AppConfig) -> Self {
        Self {
            config: RwLock::new(config),
            windows_ocr: WindowsOcr::new(),
            tesseract: TesseractOcr::new(),
        }
    }

    /// Updates OCR settings atomically (thread-safe).
    pub fn update_config(&self, config: AppConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    /// Returns the list of currently available OCR engine identifiers.
    pub fn available_engines(&self) -> Vec<String> {
        let mut engines = Vec::new();
        if self.windows_ocr.is_available() {
            engines.push("windows_ocr".to_string());
        }
        if self.tesseract.is_available() {
            engines.push("tesseract".to_string());
        }
        engines
    }

    /// Extracts text and original-space bounding boxes from `img`.
    ///
    /// Automatically preprocesses the image (upscaling small crops, inverting
    /// dark-mode backgrounds, contrast stretching, quiet white padding) and
    /// retries the opposite polarity if the initial pass produces empty text.
    pub fn recognize(&self, img: &DynamicImage) -> OcrResult {
        let start = Instant::now();
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return OcrResult {
                error: Some("Empty image provided to OCR".to_string()),
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                ..OcrResult::default()
            };
        }

        let image_hash = compute_image_hash(img);
        let cfg = self
            .config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let order = self.engine_order(&cfg.ocr_engine);
        if order.is_empty() {
            return OcrResult {
                image_hash,
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                error: Some("No OCR engine is available (install Tesseract or use Windows 10/11 OCR)".to_string()),
                ..OcrResult::default()
            };
        }

        let (primary_img, primary_meta) = preprocess_for_ocr(img);
        let mut opposite_cache: Option<(DynamicImage, PreprocessMeta)> = None;
        let mut last_result: Option<OcrResult> = None;

        for engine_name in order {
            // Pass 1: auto-detected polarity.
            let mut first =
                self.run_engine(engine_name, &primary_img, &cfg.ocr_langs, &primary_meta);
            if !first.text.trim().is_empty() && first.error.is_none() {
                first.image_hash = image_hash;
                first.duration_ms = start.elapsed().as_secs_f64() * 1000.0;
                return first;
            }

            // Pass 2: auto-retry opposite polarity if first pass yielded empty text.
            if first.error.is_none() {
                let (opp_img, opp_meta) = opposite_cache.get_or_insert_with(|| {
                    preprocess_for_ocr_with_invert(img, Some(!primary_meta.inverted))
                });
                let mut retry = self.run_engine(engine_name, opp_img, &cfg.ocr_langs, opp_meta);
                if !retry.text.trim().is_empty() && retry.error.is_none() {
                    retry.image_hash = image_hash;
                    retry.duration_ms = start.elapsed().as_secs_f64() * 1000.0;
                    return retry;
                }
                last_result = Some(retry);
            } else {
                last_result = Some(first);
            }
        }

        let mut fallback = last_result.unwrap_or_default();
        fallback.image_hash = image_hash;
        fallback.duration_ms = start.elapsed().as_secs_f64() * 1000.0;
        fallback
    }

    fn engine_order(&self, preferred: &str) -> Vec<&'static str> {
        let mut order: Vec<&'static str> = Vec::new();
        let pref = preferred.trim().to_ascii_lowercase();

        let candidates: [&'static str; 2] = if pref == "tesseract" {
            ["tesseract", "windows_ocr"]
        } else {
            ["windows_ocr", "tesseract"]
        };

        for name in candidates {
            let available = match name {
                "windows_ocr" => self.windows_ocr.is_available(),
                "tesseract" => self.tesseract.is_available(),
                _ => false,
            };
            if available {
                order.push(name);
            }
        }
        order
    }

    fn run_engine(
        &self,
        engine_name: &str,
        preprocessed: &DynamicImage,
        langs: &[String],
        meta: &PreprocessMeta,
    ) -> OcrResult {
        match engine_name {
            "windows_ocr" => self.windows_ocr.recognize(preprocessed, langs, meta),
            "tesseract" => self.tesseract.recognize(preprocessed, langs, meta),
            _ => OcrResult {
                engine: engine_name.to_string(),
                error: Some(format!("Unknown OCR engine: {engine_name}")),
                ..OcrResult::default()
            },
        }
    }
}
