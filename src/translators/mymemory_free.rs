//! Free MyMemory Translated API backend (`mymemory_free`).
//!
//! Uses `crate::smart_text::detect_language` when `source_lang == "auto"` since
//! MyMemory requires an explicit `src|tgt` language pair.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::models::TranslationResult;
use crate::smart_text::detect_language;
use crate::translators::{split_text_chunks, TranslatorBackend};

const MYMEMORY_ENDPOINT: &str = "https://api.mymemory.translated.net/get";
const MYMEMORY_MAX_CHUNK_CHARS: usize = 450;

/// Free MyMemory translation backend (no API key required).
pub struct MyMemoryFreeTranslator {
    client: Client,
}

impl Default for MyMemoryFreeTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl MyMemoryFreeTranslator {
    /// Creates a new `MyMemoryFreeTranslator`.
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(5))
            .user_agent("PiliTranslator/0.2")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client }
    }

    async fn translate_chunk(
        &self,
        chunk: &str,
        src: &str,
        tgt: &str,
    ) -> Result<(String, Vec<String>), String> {
        let langpair = format!("{src}|{tgt}");
        let url = format!(
            "{MYMEMORY_ENDPOINT}?q={}&langpair={}",
            urlencoding::encode(chunk),
            urlencoding::encode(&langpair)
        );

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("MyMemory network error: {e}"))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(format!("MyMemory HTTP {}", status.as_u16()));
        }

        let body = resp
            .text()
            .await
            .map_err(|e| format!("Failed reading MyMemory body: {e}"))?;

        parse_mymemory_response(&body)
    }
}

#[async_trait]
impl TranslatorBackend for MyMemoryFreeTranslator {
    fn name(&self) -> &'static str {
        "mymemory_free"
    }

    fn is_available(&self) -> bool {
        true
    }

    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String> {
        let start = Instant::now();
        if text.trim().is_empty() {
            return Err("Empty text to translate".to_string());
        }
        let tgt = map_mymemory_lang(target_lang, "vi");
        let resolved_src = if source_lang.trim().is_empty()
            || source_lang.trim().eq_ignore_ascii_case("auto")
        {
            let detected = detect_language(text);
            if detected == "auto" {
                if tgt == "en" {
                    "vi".to_string()
                } else {
                    "en".to_string()
                }
            } else {
                detected.to_string()
            }
        } else {
            source_lang.trim().to_ascii_lowercase()
        };

        let src_pair = map_mymemory_lang(&resolved_src, "en");
        if src_pair.eq_ignore_ascii_case(&tgt) {
            return Ok(TranslationResult {
                source_text: text.to_string(),
                translated_text: text.nfc().collect(),
                source_lang: resolved_src,
                target_lang: target_lang.trim().to_ascii_lowercase(),
                engine: "mymemory_free".to_string(),
                transliteration: String::new(),
                dictionary: None,
                from_cache: false,
                is_code: false,
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                alternatives: Vec::new(),
                error: None,
            });
        }

        let normalized_input = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut alternatives: Vec<String> = Vec::new();
        let translated_text: String = if normalized_input.contains('\n')
            && normalized_input.lines().count() <= 12
        {
            let mut out_lines: Vec<String> = Vec::new();
            for line in normalized_input.split('\n') {
                if line.trim().is_empty() {
                    out_lines.push(String::new());
                    continue;
                }
                let chunks = split_text_chunks(line, MYMEMORY_MAX_CHUNK_CHARS);
                let mut line_parts: Vec<String> = Vec::with_capacity(chunks.len());
                for chunk in &chunks {
                    let (tr, _) = self.translate_chunk(chunk, &src_pair, &tgt).await?;
                    line_parts.push(tr);
                }
                out_lines.push(line_parts.join(" "));
            }
            out_lines.join("\n").trim().nfc().collect()
        } else {
            let chunks = split_text_chunks(&normalized_input, MYMEMORY_MAX_CHUNK_CHARS);
            let mut translated_parts: Vec<String> = Vec::with_capacity(chunks.len());
            for (idx, chunk) in chunks.iter().enumerate() {
                let (tr, alts) = self.translate_chunk(chunk, &src_pair, &tgt).await?;
                translated_parts.push(tr);
                if idx == 0 && chunks.len() == 1 {
                    alternatives = alts;
                }
            }
            translated_parts.join("\n").trim().nfc().collect()
        };
        if translated_text.is_empty() {
            return Err("MyMemory returned empty translation".to_string());
        }

        Ok(TranslationResult {
            source_text: text.to_string(),
            translated_text,
            source_lang: resolved_src,
            target_lang: target_lang.trim().to_ascii_lowercase(),
            engine: "mymemory_free".to_string(),
            transliteration: String::new(),
            dictionary: None,
            from_cache: false,
            is_code: false,
            duration_ms: start.elapsed().as_secs_f64() * 1000.0,
            alternatives,
            error: None,
        })
    }
}

/// Parses a MyMemory `/get` JSON payload into `(translated_text, alternatives)`.
pub fn parse_mymemory_response(raw_body: &str) -> Result<(String, Vec<String>), String> {
    let parsed: Value =
        serde_json::from_str(raw_body).map_err(|e| format!("Invalid MyMemory JSON: {e}"))?;

    let status_ok = match parsed.get("responseStatus") {
        Some(Value::Number(n)) => n.as_i64() == Some(200),
        Some(Value::String(s)) => s.trim() == "200",
        _ => true,
    };
    if !status_ok {
        let details = parsed
            .get("responseDetails")
            .and_then(Value::as_str)
            .unwrap_or("MyMemory error");
        return Err(format!("MyMemory rejected request: {details}"));
    }

    let translated = parsed
        .get("responseData")
        .and_then(|d| d.get("translatedText"))
        .and_then(Value::as_str)
        .map(|s| s.trim().nfc().collect::<String>())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "MyMemory missing translatedText".to_string())?;

    let upper = translated.to_ascii_uppercase();
    if upper.starts_with("MYMEMORY WARNING:")
        || upper.contains("PLEASE SELECT TWO DISTINCT LANGUAGES")
        || upper.contains("INVALID LANGUAGE PAIR")
    {
        return Err(format!("MyMemory service warning: {translated}"));
    }

    let mut alternatives: Vec<String> = Vec::new();
    if let Some(matches) = parsed.get("matches").and_then(Value::as_array) {
        for m in matches {
            if let Some(alt) = m.get("translation").and_then(Value::as_str) {
                let norm: String = alt.trim().nfc().collect();
                if !norm.is_empty()
                    && !norm.eq_ignore_ascii_case(&translated)
                    && !alternatives.iter().any(|a| a.eq_ignore_ascii_case(&norm))
                {
                    alternatives.push(norm);
                    if alternatives.len() >= 4 {
                        break;
                    }
                }
            }
        }
    }

    Ok((translated, alternatives))
}

fn map_mymemory_lang(lang: &str, default: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => default.to_string(),
        "zh" | "zh-hans" => "zh-CN".to_string(),
        "zh-hant" => "zh-TW".to_string(),
        other => other.to_string(),
    }
}
