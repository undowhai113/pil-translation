//! Free Google Translate GTX API translator (`google_free`).
//!
//! Uses `translate.googleapis.com/translate_a/single?client=gtx` with chunking
//! for long text (>1800 characters), Unicode NFC normalization for crisp
//! Vietnamese diacritics, detected language extraction, transliteration, and
//! alternative translations.

use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::Value;
use unicode_normalization::UnicodeNormalization;

use crate::models::TranslationResult;
use crate::translators::{split_text_chunks, TranslatorBackend};

const GOOGLE_GTX_ENDPOINT: &str = "https://translate.googleapis.com/translate_a/single";
const GOOGLE_CLIENTS5_ENDPOINT: &str = "https://clients5.google.com/translate_a/t";
const GOOGLE_MAX_CHUNK_CHARS: usize = 1_800;

/// Free Google Translate GTX client (no API key required).
pub struct GoogleFreeTranslator {
    client: Client,
}

impl Default for GoogleFreeTranslator {
    fn default() -> Self {
        Self::new()
    }
}

impl GoogleFreeTranslator {
    /// Creates a new `GoogleFreeTranslator` with sensible timeouts.
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(5))
            .user_agent(
                "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
                 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36",
            )
            .build()
            .unwrap_or_else(|_| Client::new());
        Self { client }
    }

    async fn translate_chunk(
        &self,
        chunk: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String> {
        let sl = map_google_lang(source_lang, "auto");
        let tl = map_google_lang(target_lang, "vi");
        let url = format!(
            "{GOOGLE_GTX_ENDPOINT}?client=gtx&sl={}&tl={}&dt=t&dt=bd&dt=rm&q={}",
            urlencoding::encode(&sl),
            urlencoding::encode(&tl),
            urlencoding::encode(chunk)
        );

        let gtx_err = match self.client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let body = resp
                    .text()
                    .await
                    .map_err(|e| format!("Failed to read Google Free body: {e}"))?;
                return parse_google_response(&body, chunk, source_lang, target_lang);
            }
            Ok(resp) => format!("Google Free HTTP {}", resp.status().as_u16()),
            Err(e) => format!("Google Free network error: {e}"),
        };

        // Fallback to Google's dict-chrome-ex endpoint (works cleanly even over HTTP/1.1 or GTX 429).
        let fallback_url = format!(
            "{GOOGLE_CLIENTS5_ENDPOINT}?client=dict-chrome-ex&sl={}&tl={}&q={}",
            urlencoding::encode(&sl),
            urlencoding::encode(&tl),
            urlencoding::encode(chunk)
        );
        let fb_resp = self
            .client
            .get(&fallback_url)
            .send()
            .await
            .map_err(|e| format!("{gtx_err}; clients5 fallback network error: {e}"))?;

        if !fb_resp.status().is_success() {
            return Err(format!(
                "{gtx_err}; clients5 fallback HTTP {}",
                fb_resp.status().as_u16()
            ));
        }

        let fb_body = fb_resp
            .text()
            .await
            .map_err(|e| format!("Failed to read Google clients5 body: {e}"))?;
        parse_google_clients5_response(&fb_body, chunk, source_lang, target_lang)
    }
}

#[async_trait]
impl TranslatorBackend for GoogleFreeTranslator {
    fn name(&self) -> &'static str {
        "google_free"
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
        let chunks = split_text_chunks(text, GOOGLE_MAX_CHUNK_CHARS);
        if chunks.is_empty() {
            return Err("Empty text to translate".to_string());
        }
        if chunks.len() == 1 {
            let mut res = self.translate_chunk(&chunks[0], source_lang, target_lang).await?;
            res.source_text = text.to_string();
            res.duration_ms = start.elapsed().as_secs_f64() * 1000.0;
            return Ok(res);
        }

        let mut translated_parts: Vec<String> = Vec::with_capacity(chunks.len());
        let mut translit_parts: Vec<String> = Vec::new();
        let mut detected_source: Option<String> = None;

        for chunk in &chunks {
            let chunk_res = self.translate_chunk(chunk, source_lang, target_lang).await?;
            if detected_source.is_none()
                && !chunk_res.source_lang.is_empty()
                && chunk_res.source_lang != "auto"
            {
                detected_source = Some(chunk_res.source_lang);
            }
            translated_parts.push(chunk_res.translated_text);
            if !chunk_res.transliteration.is_empty() {
                translit_parts.push(chunk_res.transliteration);
            }
        }

        let combined: String = translated_parts.join("\n").nfc().collect();
        Ok(TranslationResult {
            source_text: text.to_string(),
            translated_text: combined,
            source_lang: detected_source.unwrap_or_else(|| source_lang.to_string()),
            target_lang: target_lang.trim().to_ascii_lowercase(),
            engine: "google_free".to_string(),
            transliteration: translit_parts.join(" "),
            dictionary: None,
            from_cache: false,
            is_code: false,
            duration_ms: start.elapsed().as_secs_f64() * 1000.0,
            alternatives: Vec::new(),
            error: None,
        })
    }
}

/// Parses a `translate_a/single` JSON payload into a [`TranslationResult`].
pub fn parse_google_response(
    raw_body: &str,
    original_text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Result<TranslationResult, String> {
    let parsed: Value = serde_json::from_str(raw_body)
        .map_err(|e| format!("Invalid Google Free JSON response: {e}"))?;
    let root = parsed
        .as_array()
        .ok_or_else(|| "Google Free response was not a JSON array".to_string())?;

    let mut translated = String::new();
    let mut transliteration = String::new();

    if let Some(segments) = root.first().and_then(Value::as_array) {
        for seg in segments {
            if let Some(arr) = seg.as_array() {
                if let Some(part) = arr.first().and_then(Value::as_str) {
                    translated.push_str(part);
                    // Preserve explicit newlines present at the end of the source segment
                    // if Google GTX omitted them on the translated segment.
                    if let Some(src_part) = arr.get(1).and_then(Value::as_str) {
                        let src_nl = src_part.chars().rev().take_while(|&c| c == '\n').count();
                        let tr_nl = part.chars().rev().take_while(|&c| c == '\n').count();
                        if src_nl > tr_nl {
                            for _ in 0..(src_nl - tr_nl) {
                                translated.push('\n');
                            }
                        }
                    }
                }
                // `dt=rm` appends a trailing segment whose index 2 (target) or 3 (source)
                // contains romanization / transliteration.
                if transliteration.is_empty() {
                    let candidate = arr
                        .get(2)
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| {
                            arr.get(3)
                                .and_then(Value::as_str)
                                .filter(|s| !s.trim().is_empty())
                        });
                    if let Some(lit) = candidate {
                        transliteration = lit.trim().nfc().collect();
                    }
                }
            }
        }
    }

    let translated_nfc: String = translated.trim().nfc().collect();
    if translated_nfc.is_empty() {
        return Err("Google Free returned empty translation".to_string());
    }

    let detected = root
        .get(2)
        .and_then(Value::as_str)
        .map(normalize_google_detected)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            let s = source_lang.trim().to_ascii_lowercase();
            if s.is_empty() {
                "auto".to_string()
            } else {
                s
            }
        });

    let mut alternatives: Vec<String> = Vec::new();
    if let Some(bd_groups) = root.get(1).and_then(Value::as_array) {
        for group in bd_groups {
            if let Some(terms) = group.get(1).and_then(Value::as_array) {
                for term in terms {
                    if let Some(word) = term.as_str() {
                        let norm: String = word.trim().nfc().collect();
                        if !norm.is_empty()
                            && !norm.eq_ignore_ascii_case(&translated_nfc)
                            && !alternatives.iter().any(|a| a.eq_ignore_ascii_case(&norm))
                        {
                            alternatives.push(norm);
                            if alternatives.len() >= 6 {
                                break;
                            }
                        }
                    }
                }
            }
            if alternatives.len() >= 6 {
                break;
            }
        }
    }

    Ok(TranslationResult {
        source_text: original_text.to_string(),
        translated_text: translated_nfc,
        source_lang: detected,
        target_lang: target_lang.trim().to_ascii_lowercase(),
        engine: "google_free".to_string(),
        transliteration,
        dictionary: None,
        from_cache: false,
        is_code: false,
        duration_ms: 0.0,
        alternatives,
        error: None,
    })
}

/// Parses a `clients5.google.com/translate_a/t?client=dict-chrome-ex` JSON response
/// (handles both `["translated"]` and `[["translated", "detected_lang"]]` forms).
pub fn parse_google_clients5_response(
    raw_body: &str,
    original_text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Result<TranslationResult, String> {
    let parsed: Value = serde_json::from_str(raw_body)
        .map_err(|e| format!("Invalid Google clients5 JSON response: {e}"))?;
    let arr = parsed
        .as_array()
        .ok_or_else(|| "Google clients5 response was not a JSON array".to_string())?;

    let mut translated_parts: Vec<String> = Vec::new();
    let mut detected_lang: Option<String> = None;

    for item in arr {
        match item {
            Value::String(s) => translated_parts.push(s.clone()),
            Value::Array(pair) => {
                if let Some(tr) = pair.first().and_then(Value::as_str) {
                    translated_parts.push(tr.to_string());
                }
                if detected_lang.is_none() {
                    if let Some(lang) = pair.get(1).and_then(Value::as_str) {
                        let norm = normalize_google_detected(lang);
                        if !norm.is_empty() {
                            detected_lang = Some(norm);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    let joined = if translated_parts.len() > 1
        && original_text.contains('\n')
        && !translated_parts.iter().any(|p| p.contains('\n'))
    {
        translated_parts.join("\n")
    } else {
        translated_parts.join("")
    };
    let translated_nfc: String = joined.trim().nfc().collect();
    if translated_nfc.is_empty() {
        return Err("Google clients5 returned empty translation".to_string());
    }

    let resolved_src = detected_lang.unwrap_or_else(|| {
        let s = source_lang.trim().to_ascii_lowercase();
        if s.is_empty() {
            "auto".to_string()
        } else {
            s
        }
    });

    Ok(TranslationResult {
        source_text: original_text.to_string(),
        translated_text: translated_nfc,
        source_lang: resolved_src,
        target_lang: target_lang.trim().to_ascii_lowercase(),
        engine: "google_free".to_string(),
        transliteration: String::new(),
        dictionary: None,
        from_cache: false,
        is_code: false,
        duration_ms: 0.0,
        alternatives: Vec::new(),
        error: None,
    })
}

fn map_google_lang(lang: &str, default: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "" => default.to_string(),
        "zh" | "zh-hans" => "zh-CN".to_string(),
        "zh-hant" => "zh-TW".to_string(),
        other => other.to_string(),
    }
}

fn normalize_google_detected(lang: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "zh-cn" | "zh-tw" => "zh".to_string(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_google_response_preserves_multiline_breaks_even_when_segment_drops_newline() {
        // Simulate Google GTX where arr[1] (source) ends with '\n' but arr[0] (translated) omitted it
        let body = r#"[
            [
                ["Xin chào bạn", "Hello friend\n", null, null, 1],
                ["Hôm nay thế nào?", "How are you today?", null, null, 1]
            ],
            null,
            "en"
        ]"#;
        let res = parse_google_response(body, "Hello friend\nHow are you today?", "auto", "vi")
            .expect("valid gtx json");
        assert_eq!(res.translated_text, "Xin chào bạn\nHôm nay thế nào?");
    }

    #[test]
    fn parse_google_clients5_preserves_multiline_parts() {
        let body = r#"["Dòng một", "Dòng hai"]"#;
        let res = parse_google_clients5_response(body, "Line one\nLine two", "en", "vi")
            .expect("valid clients5 json");
        assert_eq!(res.translated_text, "Dòng một\nDòng hai");
    }
}
