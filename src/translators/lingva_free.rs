//! Free Lingva Translate public-instance failover backend (`lingva_free`).

use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::models::TranslationResult;
use crate::translators::{split_text_chunks, TranslatorBackend};

const LINGVA_INSTANCES: &[&str] = &[
    "https://lingva.ml",
    "https://lingva.lunar.icu",
    "https://translate.plausibility.cloud",
    "https://lingva.thedaviddelta.com",
];

const LINGVA_MAX_CHUNK_CHARS: usize = 1_200;

/// Free Lingva Translate backend with automatic multi-instance failover.
pub struct LingvaFreeTranslator {
    client: Client,
    instances: Vec<String>,
}

impl Default for LingvaFreeTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl LingvaFreeTranslator {
    /// Creates a new `LingvaFreeTranslator` with default public instances.
    pub fn new() -> Self {
        Self::with_instances(
            LINGVA_INSTANCES
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        )
    }

    /// Creates a `LingvaFreeTranslator` using a custom list of instance base URLs.
    pub fn with_instances(instances: Vec<String>) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(3))
            .user_agent("PiliTranslator/0.2")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client, instances }
    }

    async fn query_instance(
        &self,
        instance: &str,
        chunk: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<(String, Option<String>), String> {
        let base = instance.trim_end_matches('/');
        let sl = map_lingva_lang(source_lang, "auto");
        let tl = map_lingva_lang(target_lang, "vi");
        let encoded = urlencoding::encode(chunk);
        let url = format!("{base}/api/v1/{sl}/{tl}/{encoded}");

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("{base}: {e}"))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(format!("{base}: HTTP {}", status.as_u16()));
        }

        let body = resp
            .text()
            .await
            .map_err(|e| format!("{base}: body read error: {e}"))?;

        parse_lingva_response(&body)
    }
}

#[async_trait]
impl TranslatorBackend for LingvaFreeTranslator {
    fn name(&self) -> &'static str {
        "lingva_free"
    }

    fn is_available(&self) -> bool {
        !self.instances.is_empty()
    }

    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String> {
        let start = Instant::now();
        let chunks = split_text_chunks(text, LINGVA_MAX_CHUNK_CHARS);
        if chunks.is_empty() {
            return Err("Empty text to translate".to_string());
        }
        let mut errors: Vec<String> = Vec::new();

        for instance in &self.instances {
            let mut translated_parts: Vec<String> = Vec::with_capacity(chunks.len());
            let mut detected_lang: Option<String> = None;
            let mut instance_ok = true;

            for chunk in &chunks {
                match self
                    .query_instance(instance, chunk, source_lang, target_lang)
                    .await
                {
                    Ok((tr, det)) => {
                        if detected_lang.is_none() {
                            detected_lang = det;
                        }
                        translated_parts.push(tr);
                    }
                    Err(err) => {
                        errors.push(err);
                        instance_ok = false;
                        break;
                    }
                }
            }

            if instance_ok {
                let translated_text: String = translated_parts.join("\n").trim().nfc().collect();
                if !translated_text.is_empty() {
                    let resolved_src = detected_lang.unwrap_or_else(|| {
                        let s = source_lang.trim().to_ascii_lowercase();
                        if s.is_empty() {
                            "auto".to_string()
                        } else {
                            s
                        }
                    });
                    return Ok(TranslationResult {
                        source_text: text.to_string(),
                        translated_text,
                        source_lang: resolved_src,
                        target_lang: target_lang.trim().to_ascii_lowercase(),
                        engine: "lingva_free".to_string(),
                        transliteration: String::new(),
                        dictionary: None,
                        from_cache: false,
                        is_code: false,
                        duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                        alternatives: Vec::new(),
                        error: None,
                    });
                }
            }
        }

        Err(format!(
            "All Lingva instances failed: {}",
            errors.join("; ")
        ))
    }
}

/// Parses a Lingva `/api/v1/...` JSON response into `(translated_text, detected_source)`.
pub fn parse_lingva_response(raw_body: &str) -> Result<(String, Option<String>), String> {
    let parsed: Value =
        serde_json::from_str(raw_body).map_err(|e| format!("Invalid Lingva JSON: {e}"))?;
    let translation = parsed
        .get("translation")
        .and_then(Value::as_str)
        .map(|s| s.trim().nfc().collect::<String>())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Lingva response missing translation field".to_string())?;

    let detected = parsed
        .get("info")
        .and_then(|i| i.get("detectedSource"))
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    Ok((translation, detected))
}

fn map_lingva_lang(lang: &str, default: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "" => default.to_string(),
        "zh-cn" | "zh-hans" => "zh".to_string(),
        "zh-tw" | "zh-hant" => "zh_HANT".to_string(),
        other => other.to_string(),
    }
}
