//! Official Microsoft Azure Translator Text API v3.0 client.
//!
//! Supports the Free F0 tier (2,000,000 characters/month) with automatic
//! configuration / environment variable fallback (`AZURE_TRANSLATOR_KEY`,
//! `AZURE_TRANSLATOR_REGION`, `AZURE_TRANSLATOR_ENDPOINT`), bilingual
//! dictionary lookup (`/dictionary/lookup?api-version=3.0`), and 1-click
//! connection verification for the settings dialog.

use std::collections::BTreeMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;
use uuid::Uuid;

use crate::config::{effective_azure_endpoint, effective_azure_key, effective_azure_region};
use crate::models::{
    AppConfig, DictionaryEntry, DictionaryMeaning, TranslationResult, DEFAULT_AZURE_ENDPOINT,
};
use crate::smart_text::detect_language;
use crate::translators::{split_text_chunks, TranslatorBackend};

/// Maximum characters per single Azure Text element (official limit is 10,000;
/// we chunk conservatively at 4,500 chars for fast, reliable responses).
const AZURE_CHUNK_CHARS: usize = 4_500;

/// Official Microsoft Azure Translator Text API v3.0 backend.
pub struct AzureTranslator {
    config: RwLock<AppConfig>,
    client: Client,
}

impl AzureTranslator {
    /// Creates a new Azure Translator client backed by `config`.
    pub fn new(config: AppConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(12))
            .connect_timeout(Duration::from_secs(5))
            .user_agent("PiliTranslator/0.2")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            config: RwLock::new(config),
            client,
        }
    }

    /// Updates the stored configuration in place (thread-safe).
    pub fn update_config(&self, config: AppConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    /// Returns `(key, region, endpoint)` resolved from config + env fallbacks.
    pub fn effective_credentials(&self) -> (String, String, String) {
        let cfg = self
            .config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        (
            effective_azure_key(&cfg),
            effective_azure_region(&cfg),
            effective_azure_endpoint(&cfg),
        )
    }

    /// Returns `true` iff an effective Azure subscription key is configured.
    pub fn is_configured(&self) -> bool {
        let (key, _, _) = self.effective_credentials();
        !key.is_empty()
    }

    /// Looks up bilingual dictionary definitions via Azure `/dictionary/lookup?api-version=3.0`.
    pub async fn lookup_dictionary(
        &self,
        word: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Option<DictionaryEntry> {
        let trimmed = word.trim();
        if trimmed.is_empty() {
            return None;
        }

        let (key, region, endpoint) = self.effective_credentials();
        if key.is_empty() {
            return None;
        }

        let resolved_src = if source_lang.trim().is_empty()
            || source_lang.trim().eq_ignore_ascii_case("auto")
        {
            detect_language(trimmed).to_string()
        } else {
            source_lang.trim().to_ascii_lowercase()
        };

        let resolved_tgt = target_lang.trim().to_ascii_lowercase();
        if resolved_src == "auto" || resolved_tgt.is_empty() || resolved_src == resolved_tgt {
            return None;
        }

        let url = build_dictionary_url(&endpoint, &resolved_src, &resolved_tgt);
        let body = build_request_body(&[trimmed]);

        let mut req = self
            .client
            .post(&url)
            .header("Ocp-Apim-Subscription-Key", &key)
            .header("X-ClientTraceId", Uuid::new_v4().to_string())
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&body);

        if should_send_region_header(&region) {
            req = req.header("Ocp-Apim-Subscription-Region", region.trim());
        }

        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let text = resp.text().await.ok()?;
        parse_dictionary_response(&text, trimmed)
    }

    /// Resolves `(key, region, endpoint)` for Settings connection testing using the
    /// same `config::effective_azure_*` env fallbacks as live translation requests.
    pub fn resolve_test_credentials(key: &str, region: &str, endpoint: &str) -> (String, String, String) {
        let probe = AppConfig {
            azure_translator_key: key.trim().to_string(),
            azure_translator_region: region.trim().to_string(),
            azure_translator_endpoint: endpoint.trim().to_string(),
            ..AppConfig::default()
        };
        (
            effective_azure_key(&probe),
            effective_azure_region(&probe),
            effective_azure_endpoint(&probe),
        )
    }

    /// Verifies Azure Translator Free F0 credentials with a tiny live `"Hello" -> "vi"` call.
    ///
    /// Resolves blank/default inputs via `config::effective_azure_key/region/endpoint` so
    /// environment-variable setups can be verified directly from Settings, and omits the
    /// `Ocp-Apim-Subscription-Region` header when the effective region is empty or `"global"`.
    pub async fn test_connection(key: &str, region: &str, endpoint: &str) -> (bool, String) {
        let (eff_key, eff_region, eff_endpoint) =
            Self::resolve_test_credentials(key, region, endpoint);
        if eff_key.is_empty() {
            return (
                false,
                "Chưa nhập Azure Translator Key (hoặc biến môi trường AZURE_TRANSLATOR_KEY)."
                    .to_string(),
            );
        }

        let client = match Client::builder()
            .timeout(Duration::from_secs(8))
            .connect_timeout(Duration::from_secs(4))
            .user_agent("PiliTranslator/0.2")
            .build()
        {
            Ok(c) => c,
            Err(e) => return (false, format!("Không thể khởi tạo HTTP client: {e}")),
        };

        let url = build_translate_url(&eff_endpoint, "en", "vi");
        let body = build_request_body(&["Hello"]);
        let mut req = client
            .post(&url)
            .header("Ocp-Apim-Subscription-Key", &eff_key)
            .header("X-ClientTraceId", Uuid::new_v4().to_string())
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&body);

        if should_send_region_header(&eff_region) {
            req = req.header("Ocp-Apim-Subscription-Region", eff_region.trim());
        }

        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => return (false, format!("Lỗi kết nối mạng tới Azure Translator: {e}")),
        };

        let status = resp.status();
        let raw_body = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            let detail = extract_azure_error_message(&raw_body);
            let hint = match status.as_u16() {
                401 => "Key hoặc Region không khớp (401 Unauthorized).",
                403 => "Vượt hạn mức hoặc key chưa kích hoạt (403 Forbidden).",
                429 => "Quá nhiều yêu cầu (429 Too Many Requests).",
                _ => "Yêu cầu bị từ chối.",
            };
            return (
                false,
                if detail.is_empty() {
                    format!("Azure HTTP {}: {hint}", status.as_u16())
                } else {
                    format!("Azure HTTP {}: {hint} ({detail})", status.as_u16())
                },
            );
        }

        match parse_translate_response(&raw_body, "Hello", "en", "vi") {
            Ok(res) => (
                true,
                format!(
                    "Kết nối Azure Translator thành công! (\"Hello\" → \"{}\")",
                    res.translated_text
                ),
            ),
            Err(err) => (false, format!("Phản hồi Azure không hợp lệ: {err}")),
        }
    }
}

#[async_trait]
impl TranslatorBackend for AzureTranslator {
    fn name(&self) -> &'static str {
        "azure_translator"
    }

    fn is_available(&self) -> bool {
        self.is_configured()
    }

    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String> {
        let start = Instant::now();
        let (key, region, endpoint) = self.effective_credentials();
        if key.is_empty() {
            return Err("Azure Translator key is not configured".to_string());
        }

        let chunks = split_text_chunks(text, AZURE_CHUNK_CHARS);
        if chunks.is_empty() {
            return Err("Empty text to translate".to_string());
        }
        let chunk_refs: Vec<&str> = chunks.iter().map(String::as_str).collect();
        let url = build_translate_url(&endpoint, source_lang, target_lang);
        let body = build_request_body(&chunk_refs);

        let mut req = self
            .client
            .post(&url)
            .header("Ocp-Apim-Subscription-Key", &key)
            .header("X-ClientTraceId", Uuid::new_v4().to_string())
            .header("Content-Type", "application/json; charset=UTF-8")
            .json(&body);

        if should_send_region_header(&region) {
            req = req.header("Ocp-Apim-Subscription-Region", region.trim());
        }

        let resp = req
            .send()
            .await
            .map_err(|e| format!("Azure Translator request failed: {e}"))?;

        let status = resp.status();
        let raw_body = resp
            .text()
            .await
            .map_err(|e| format!("Failed reading Azure response body: {e}"))?;

        if !status.is_success() {
            let detail = extract_azure_error_message(&raw_body);
            return Err(if detail.is_empty() {
                format!("Azure Translator HTTP {}", status.as_u16())
            } else {
                format!("Azure Translator HTTP {}: {detail}", status.as_u16())
            });
        }

        let mut result = parse_translate_response(&raw_body, text, source_lang, target_lang)?;
        result.duration_ms = start.elapsed().as_secs_f64() * 1000.0;
        Ok(result)
    }
}

/// Returns `true` iff `Ocp-Apim-Subscription-Region` should be sent on Azure API requests.
///
/// Global Translator resources omit the region header (when `region` is empty or `"global"`).
pub fn should_send_region_header(region: &str) -> bool {
    let trimmed = region.trim();
    !trimmed.is_empty() && !trimmed.eq_ignore_ascii_case("global")
}

/// Maps Pili short language codes to Azure Translator v3 language tags.
pub fn map_azure_lang(lang: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "" | "auto" => "auto".to_string(),
        "zh" | "zh-cn" | "zh_cn" | "zh-hans" => "zh-Hans".to_string(),
        "zh-tw" | "zh_tw" | "zh-hant" => "zh-Hant".to_string(),
        "pt-br" => "pt".to_string(),
        other => other.to_string(),
    }
}

/// Builds the official Microsoft Translator Text API v3.0 `/translate` URL.
pub fn build_translate_url(endpoint: &str, source_lang: &str, target_lang: &str) -> String {
    let base = endpoint.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        DEFAULT_AZURE_ENDPOINT
    } else {
        base
    };
    let to = map_azure_lang(target_lang);
    let from = map_azure_lang(source_lang);
    if from.is_empty() || from == "auto" {
        format!(
            "{base}/translate?api-version=3.0&to={}",
            urlencoding::encode(&to)
        )
    } else {
        format!(
            "{base}/translate?api-version=3.0&from={}&to={}",
            urlencoding::encode(&from),
            urlencoding::encode(&to)
        )
    }
}

/// Builds the official Microsoft Translator Text API v3.0 `/dictionary/lookup` URL.
pub fn build_dictionary_url(endpoint: &str, source_lang: &str, target_lang: &str) -> String {
    let base = endpoint.trim().trim_end_matches('/');
    let base = if base.is_empty() {
        DEFAULT_AZURE_ENDPOINT
    } else {
        base
    };
    let from = map_azure_lang(source_lang);
    let to = map_azure_lang(target_lang);
    format!(
        "{base}/dictionary/lookup?api-version=3.0&from={}&to={}",
        urlencoding::encode(&from),
        urlencoding::encode(&to)
    )
}

/// Builds the JSON payload expected by Azure Translator v3: `[{"Text": "..."}]`.
pub fn build_request_body(texts: &[&str]) -> Value {
    let items: Vec<Value> = texts.iter().map(|t| json!({ "Text": t })).collect();
    Value::Array(items)
}

/// Extracts an Azure API error message from a JSON error body if present.
pub fn extract_azure_error_message(raw_body: &str) -> String {
    serde_json::from_str::<Value>(raw_body)
        .ok()
        .and_then(|v| {
            let err = v.get("error")?;
            let msg = err.get("message")?.as_str()?;
            if let Some(code) = err.get("code").and_then(Value::as_i64) {
                Some(format!("[{code}] {msg}"))
            } else {
                Some(msg.to_string())
            }
        })
        .unwrap_or_default()
}

/// Parses an Azure Translator Text API v3.0 `/translate` JSON response.
pub fn parse_translate_response(
    raw_body: &str,
    original_text: &str,
    source_lang: &str,
    target_lang: &str,
) -> Result<TranslationResult, String> {
    let parsed: Value = serde_json::from_str(raw_body)
        .map_err(|e| format!("Invalid Azure JSON response: {e}"))?;

    if let Some(err_obj) = parsed.get("error") {
        let msg = err_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Unknown Azure error");
        return Err(format!("Azure Translator error: {msg}"));
    }

    let items = parsed
        .as_array()
        .ok_or_else(|| "Azure Translator response was not a JSON array".to_string())?;
    if items.is_empty() {
        return Err("Azure Translator returned an empty array".to_string());
    }

    let mut translated_parts: Vec<String> = Vec::with_capacity(items.len());
    let mut translit_parts: Vec<String> = Vec::new();
    let mut detected_lang: Option<String> = None;

    for item in items {
        if detected_lang.is_none() {
            if let Some(lang) = item
                .get("detectedLanguage")
                .and_then(|d| d.get("language"))
                .and_then(Value::as_str)
            {
                if !lang.trim().is_empty() {
                    detected_lang = Some(normalize_detected_lang(lang));
                }
            }
        }

        if let Some(first_tr) = item
            .get("translations")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        {
            if let Some(tr_text) = first_tr.get("text").and_then(Value::as_str) {
                translated_parts.push(tr_text.nfc().collect());
            }
            if let Some(tr_lit) = first_tr
                .get("transliteration")
                .and_then(|t| t.get("text"))
                .and_then(Value::as_str)
            {
                if !tr_lit.trim().is_empty() {
                    translit_parts.push(tr_lit.trim().to_string());
                }
            }
        }
    }

    let translated_text = translated_parts.join("\n").trim().nfc().collect::<String>();
    if translated_text.is_empty() {
        return Err("Azure Translator returned empty translation text".to_string());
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
        translated_text,
        source_lang: resolved_src,
        target_lang: target_lang.trim().to_ascii_lowercase(),
        engine: "azure_translator".to_string(),
        transliteration: translit_parts.join(" "),
        dictionary: None,
        from_cache: false,
        is_code: false,
        duration_ms: 0.0,
        alternatives: Vec::new(),
        error: None,
    })
}

/// Parses an Azure Translator Text API v3.0 `/dictionary/lookup` JSON response
/// into a [`DictionaryEntry`].
pub fn parse_dictionary_response(raw_body: &str, fallback_word: &str) -> Option<DictionaryEntry> {
    let parsed: Value = serde_json::from_str(raw_body).ok()?;
    let first = parsed.as_array()?.first()?;
    let translations = first.get("translations")?.as_array()?;
    if translations.is_empty() {
        return None;
    }

    let word = first
        .get("displaySource")
        .and_then(Value::as_str)
        .or_else(|| first.get("normalizedSource").and_then(Value::as_str))
        .unwrap_or(fallback_word)
        .trim()
        .to_string();

    #[derive(Default)]
    struct PosGroup {
        defs: Vec<(f64, String)>,
        syns: Vec<String>,
    }

    // Group translations by normalized POS tag preserving deterministic order.
    let mut by_pos: BTreeMap<String, PosGroup> = BTreeMap::new();

    for entry in translations {
        let target = entry
            .get("displayTarget")
            .and_then(Value::as_str)
            .or_else(|| entry.get("normalizedTarget").and_then(Value::as_str))
            .map(str::trim)
            .unwrap_or("");
        if target.is_empty() {
            continue;
        }

        let pos = map_azure_pos(entry.get("posTag").and_then(Value::as_str).unwrap_or("OTHER"));
        let confidence = entry
            .get("confidence")
            .and_then(Value::as_f64)
            .unwrap_or(0.0);

        let group = by_pos.entry(pos).or_default();
        let target_nfc: String = target.nfc().collect();
        if !group
            .defs
            .iter()
            .any(|(_, existing)| existing.eq_ignore_ascii_case(&target_nfc))
        {
            group.defs.push((confidence, target_nfc));
        }

        if let Some(backs) = entry.get("backTranslations").and_then(Value::as_array) {
            for back in backs {
                if let Some(bt) = back
                    .get("displayText")
                    .and_then(Value::as_str)
                    .or_else(|| back.get("normalizedText").and_then(Value::as_str))
                {
                    let bt_clean = bt.trim();
                    if !bt_clean.is_empty()
                        && !bt_clean.eq_ignore_ascii_case(&word)
                        && !group.syns.iter().any(|s| s.eq_ignore_ascii_case(bt_clean))
                    {
                        group.syns.push(bt_clean.to_string());
                    }
                }
            }
        }
    }

    let mut meanings: Vec<DictionaryMeaning> = Vec::new();
    for (pos, mut group) in by_pos {
        group
            .defs
            .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
        let definitions: Vec<String> = group.defs.into_iter().take(6).map(|(_, d)| d).collect();
        group.syns.truncate(6);
        if !definitions.is_empty() {
            meanings.push(DictionaryMeaning {
                part_of_speech: pos,
                definitions,
                examples: Vec::new(),
                synonyms: group.syns,
            });
        }
    }

    if meanings.is_empty() {
        return None;
    }

    Some(DictionaryEntry {
        word,
        phonetic: String::new(),
        audio_url: String::new(),
        meanings,
    })
}

fn normalize_detected_lang(lang: &str) -> String {
    match lang.trim().to_ascii_lowercase().as_str() {
        "zh-hans" | "zh-hant" => "zh".to_string(),
        other => other.to_string(),
    }
}

fn map_azure_pos(tag: &str) -> String {
    match tag.trim().to_ascii_uppercase().as_str() {
        "NOUN" => "noun".to_string(),
        "VERB" => "verb".to_string(),
        "ADJ" => "adjective".to_string(),
        "ADV" => "adverb".to_string(),
        "PREP" => "preposition".to_string(),
        "PRON" => "pronoun".to_string(),
        "CONJ" => "conjunction".to_string(),
        "DET" => "determiner".to_string(),
        "MODAL" => "modal".to_string(),
        _ => "other".to_string(),
    }
}
