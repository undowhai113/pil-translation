//! Optional free local LLM translator via Ollama (`ollama_local`).
//!
//! Calls `{ollama_url}/api/generate` (default `http://localhost:11434`) only
//! when `AppConfig::ollama_enabled` is `true`, failing fast when Ollama is
//! offline or unreachable so the manager falls back seamlessly.

use std::sync::RwLock;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use reqwest::Client;
use serde_json::{json, Value};
use unicode_normalization::UnicodeNormalization;

use crate::models::{AppConfig, TranslationResult};
use crate::smart_text::detect_language;
use crate::translators::TranslatorBackend;

/// Local Ollama LLM translator backend.
pub struct OllamaLocalTranslator {
    config: RwLock<AppConfig>,
    client: Client,
}

impl OllamaLocalTranslator {
    /// Creates a new `OllamaLocalTranslator` from `config`.
    pub fn new(config: AppConfig) -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(25))
            .connect_timeout(Duration::from_secs(2))
            .user_agent("PiliTranslator/0.2")
            .build()
            .unwrap_or_else(|_| Client::new());
        Self {
            config: RwLock::new(config),
            client,
        }
    }

    /// Updates the stored configuration in place.
    pub fn update_config(&self, config: AppConfig) {
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    fn settings(&self) -> (bool, String, String) {
        let cfg = self
            .config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        (
            cfg.ollama_enabled,
            cfg.ollama_url.trim().trim_end_matches('/').to_string(),
            cfg.ollama_model.trim().to_string(),
        )
    }
}

#[async_trait]
impl TranslatorBackend for OllamaLocalTranslator {
    fn name(&self) -> &'static str {
        "ollama_local"
    }

    fn is_available(&self) -> bool {
        let (enabled, url, model) = self.settings();
        enabled && !url.is_empty() && !model.is_empty()
    }

    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String> {
        let start = Instant::now();
        let (enabled, url, model) = self.settings();
        if !enabled {
            return Err("Ollama local translator is disabled".to_string());
        }
        if url.is_empty() || model.is_empty() {
            return Err("Ollama URL or model is empty".to_string());
        }
        if text.trim().is_empty() {
            return Err("Empty text to translate".to_string());
        }

        let resolved_src = if source_lang.trim().is_empty()
            || source_lang.trim().eq_ignore_ascii_case("auto")
        {
            detect_language(text).to_string()
        } else {
            source_lang.trim().to_ascii_lowercase()
        };

        let target_label = lang_display_name(target_lang);
        let source_clause = if resolved_src == "auto" {
            String::new()
        } else {
            format!(" from {}", lang_display_name(&resolved_src))
        };

        let prompt = format!(
            "Translate the following text{source_clause} into {target_label}. \
             Output ONLY the natural, accurate translation without quotes, markdown, or extra commentary:\n\n{text}"
        );

        let endpoint = format!("{url}/api/generate");
        let payload = json!({
            "model": model,
            "prompt": prompt,
            "stream": false,
            "options": {
                "temperature": 0.2
            }
        });

        let resp = self
            .client
            .post(&endpoint)
            .json(&payload)
            .send()
            .await
            .map_err(|e| format!("Ollama connection error ({endpoint}): {e}"))?;

        let status = resp.status();
        if !status.is_success() {
            return Err(format!("Ollama HTTP {}", status.as_u16()));
        }

        let body = resp
            .text()
            .await
            .map_err(|e| format!("Failed reading Ollama body: {e}"))?;

        let parsed: Value =
            serde_json::from_str(&body).map_err(|e| format!("Invalid Ollama JSON: {e}"))?;

        let raw_output = parsed
            .get("response")
            .and_then(Value::as_str)
            .ok_or_else(|| "Ollama response missing 'response' field".to_string())?;

        let cleaned = clean_llm_output(raw_output);
        if cleaned.is_empty() {
            return Err("Ollama returned an empty translation".to_string());
        }

        Ok(TranslationResult {
            source_text: text.to_string(),
            translated_text: cleaned,
            source_lang: resolved_src,
            target_lang: target_lang.trim().to_ascii_lowercase(),
            engine: "ollama_local".to_string(),
            transliteration: String::new(),
            dictionary: None,
            from_cache: false,
            is_code: false,
            duration_ms: start.elapsed().as_secs_f64() * 1000.0,
            alternatives: Vec::new(),
            error: None,
        })
    }
}

fn clean_llm_output(raw: &str) -> String {
    let trimmed = raw.trim();
    let unquoted = if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    unquoted.trim().nfc().collect()
}

fn lang_display_name(code: &str) -> String {
    match code.trim().to_ascii_lowercase().as_str() {
        "vi" => "Vietnamese".to_string(),
        "en" => "English".to_string(),
        "ja" => "Japanese".to_string(),
        "ko" => "Korean".to_string(),
        "zh" | "zh-cn" | "zh-hans" => "Simplified Chinese".to_string(),
        "zh-tw" | "zh-hant" => "Traditional Chinese".to_string(),
        "fr" => "French".to_string(),
        "de" => "German".to_string(),
        "es" => "Spanish".to_string(),
        "ru" => "Russian".to_string(),
        "th" => "Thai".to_string(),
        other => other.to_string(),
    }
}
