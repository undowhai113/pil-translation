//! Translation engines and orchestration manager (`TranslationManager`).
//!
//! Supports 100% free engines (`google_free`, `lingva_free`, `mymemory_free`,
//! optional local `ollama_local`) plus the official Microsoft Azure Translator
//! Text API v3.0 Free F0 tier (`azure_translator`, 2M chars/month) with
//! automatic prioritization, zero-error skipping when unconfigured, multi-tier
//! LRU + SQLite caching, and rich single-word dictionary enrichment.

pub mod azure;
pub mod dictionary_free;
pub mod google_free;
pub mod lingva_free;
pub mod mymemory_free;
pub mod ollama_local;

use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use async_trait::async_trait;
use lru::LruCache;
use tracing::{debug, warn};
use unicode_normalization::UnicodeNormalization;

use crate::models::{
    AppConfig, DictionaryEntry, DictionaryMeaning, TranslationRequest, TranslationResult,
};
use crate::smart_text::{clean_ocr_text, detect_language, is_code_like, is_single_word, resolve_target_lang};
use crate::storage::HistoryStore;

pub use azure::AzureTranslator;
pub use dictionary_free::FreeDictionaryClient;
pub use google_free::GoogleFreeTranslator;
pub use lingva_free::LingvaFreeTranslator;
pub use mymemory_free::MyMemoryFreeTranslator;
pub use ollama_local::OllamaLocalTranslator;

const MEMORY_CACHE_CAPACITY: usize = 512;

/// Uniform async interface implemented by every translation engine backend.
#[async_trait]
pub trait TranslatorBackend: Send + Sync {
    /// Stable engine identifier (e.g., `"azure_translator"`, `"google_free"`).
    fn name(&self) -> &'static str;

    /// Returns `true` if the engine is currently configured and ready to accept requests.
    fn is_available(&self) -> bool;

    /// Translates `text` from `source_lang` (may be `"auto"`) into `target_lang`.
    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String>;
}

/// Thread-safe translation orchestrator with automatic failover, caching,
/// Azure Free F0 prioritization, and dictionary enrichment.
pub struct TranslationManager {
    config: RwLock<AppConfig>,
    store: Option<Arc<HistoryStore>>,
    backends: HashMap<String, Arc<dyn TranslatorBackend>>,
    backend_order: Vec<String>,
    azure_backend: Option<Arc<AzureTranslator>>,
    ollama_backend: Option<Arc<OllamaLocalTranslator>>,
    free_dict: Option<FreeDictionaryClient>,
    mem_cache: Mutex<LruCache<(String, String, String), TranslationResult>>,
}

impl TranslationManager {
    /// Creates a production `TranslationManager` with all built-in free engines,
    /// Microsoft Azure Translator v3 (auto-skipped until configured), optional
    /// local Ollama, FreeDictionary client, and optional SQLite cache store.
    pub fn new(config: AppConfig, store: Option<Arc<HistoryStore>>) -> Self {
        let azure = Arc::new(AzureTranslator::new(config.clone()));
        let google: Arc<dyn TranslatorBackend> = Arc::new(GoogleFreeTranslator::new());
        let lingva: Arc<dyn TranslatorBackend> = Arc::new(LingvaFreeTranslator::new());
        let mymemory: Arc<dyn TranslatorBackend> = Arc::new(MyMemoryFreeTranslator::new());
        let ollama = Arc::new(OllamaLocalTranslator::new(config.clone()));

        let mut backends: HashMap<String, Arc<dyn TranslatorBackend>> = HashMap::new();
        backends.insert(azure.name().to_string(), Arc::clone(&azure) as Arc<dyn TranslatorBackend>);
        backends.insert(google.name().to_string(), google);
        backends.insert(lingva.name().to_string(), lingva);
        backends.insert(mymemory.name().to_string(), mymemory);
        backends.insert(ollama.name().to_string(), Arc::clone(&ollama) as Arc<dyn TranslatorBackend>);

        let backend_order = vec![
            "azure_translator".to_string(),
            "google_free".to_string(),
            "lingva_free".to_string(),
            "mymemory_free".to_string(),
            "ollama_local".to_string(),
        ];

        let cap = NonZeroUsize::new(MEMORY_CACHE_CAPACITY).expect("non-zero cache capacity");
        Self {
            config: RwLock::new(config),
            store,
            backends,
            backend_order,
            azure_backend: Some(azure),
            ollama_backend: Some(ollama),
            free_dict: Some(FreeDictionaryClient::new()),
            mem_cache: Mutex::new(LruCache::new(cap)),
        }
    }

    /// Creates a `TranslationManager` with custom backends (ideal for deterministic tests).
    pub fn with_backends(
        config: AppConfig,
        store: Option<Arc<HistoryStore>>,
        custom_backends: Vec<Arc<dyn TranslatorBackend>>,
    ) -> Self {
        let mut backends: HashMap<String, Arc<dyn TranslatorBackend>> = HashMap::new();
        let mut backend_order: Vec<String> = Vec::with_capacity(custom_backends.len());
        for backend in custom_backends {
            let name = backend.name().to_string();
            backend_order.push(name.clone());
            backends.insert(name, backend);
        }
        let cap = NonZeroUsize::new(MEMORY_CACHE_CAPACITY).expect("non-zero cache capacity");
        Self {
            config: RwLock::new(config),
            store,
            backends,
            backend_order,
            azure_backend: None,
            ollama_backend: None,
            free_dict: None,
            mem_cache: Mutex::new(LruCache::new(cap)),
        }
    }

    /// Updates runtime configuration atomically across the manager and configurable backends.
    pub fn update_config(&self, config: AppConfig) {
        if let Some(azure) = &self.azure_backend {
            azure.update_config(config.clone());
        }
        if let Some(ollama) = &self.ollama_backend {
            ollama.update_config(config.clone());
        }
        if let Ok(mut guard) = self.config.write() {
            *guard = config;
        }
    }

    /// Returns the currently available translation engine names in priority order.
    pub fn available_engines(&self) -> Vec<String> {
        let cfg = self
            .config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        self.build_candidate_order(&cfg, None)
            .into_iter()
            .filter(|name| {
                self.backends
                    .get(name)
                    .map(|b| b.is_available())
                    .unwrap_or(false)
            })
            .collect()
    }

    /// Tests Microsoft Azure Translator Free F0 credentials live (for SettingsDialog).
    pub async fn test_azure_connection(key: &str, region: &str, endpoint: &str) -> (bool, String) {
        AzureTranslator::test_connection(key, region, endpoint).await
    }

    /// Convenience helper for translating text directly with optional OCR cleanup,
    /// automatic bidirectional target resolution, and optional preferred engine.
    pub async fn translate_text(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: Option<&str>,
        preferred_engine: Option<&str>,
        clean_ocr: bool,
    ) -> TranslationResult {
        let cfg = self
            .config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let normalized_input = if clean_ocr {
            clean_ocr_text(text)
        } else {
            text.trim().to_string()
        };

        let (_, resolved_target) = resolve_target_lang(&normalized_input, &cfg, target_lang);
        let req = TranslationRequest {
            text: normalized_input,
            source_lang: if source_lang.trim().is_empty() {
                "auto".to_string()
            } else {
                source_lang.trim().to_ascii_lowercase()
            },
            target_lang: resolved_target,
            preferred_engine: preferred_engine
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            include_dictionary: true,
            clean_ocr: false, // already cleaned above when clean_ocr was true
        };
        self.translate(req).await
    }

    /// Executes the full translation pipeline: cleanup -> language resolution ->
    /// LRU + SQLite cache check -> prioritized engine failover -> dictionary enrichment -> cache save.
    pub async fn translate(&self, req: TranslationRequest) -> TranslationResult {
        let start = Instant::now();
        let cfg = self
            .config
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();

        let text = if req.clean_ocr {
            clean_ocr_text(&req.text)
        } else {
            req.text.trim().to_string()
        };

        if text.is_empty() {
            return TranslationResult {
                error: Some("Empty text to translate".to_string()),
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                ..TranslationResult::default()
            };
        }

        let is_code = is_code_like(&text);

        let explicit_target = {
            let t = req.target_lang.trim();
            if t.is_empty() || t.eq_ignore_ascii_case("auto") {
                None
            } else {
                Some(t)
            }
        };
        let (detected_src, resolved_target) = resolve_target_lang(&text, &cfg, explicit_target);

        let requested_src = {
            let s = req.source_lang.trim().to_ascii_lowercase();
            if s.is_empty() {
                "auto".to_string()
            } else {
                s
            }
        };

        let preferred = req
            .preferred_engine
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        // Short-circuit identical explicit source and target languages.
        if requested_src != "auto" && requested_src == resolved_target {
            return TranslationResult {
                source_text: text.clone(),
                translated_text: text.nfc().collect(),
                source_lang: requested_src,
                target_lang: resolved_target,
                engine: "identity".to_string(),
                transliteration: String::new(),
                dictionary: None,
                from_cache: false,
                is_code,
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                alternatives: Vec::new(),
                error: None,
            };
        }

        // 1. Check in-memory LRU cache, then persistent SQLite cache.
        if let Some(mut cached) =
            self.lookup_cache(&text, &requested_src, &detected_src, &resolved_target, preferred)
        {
            cached.from_cache = true;
            cached.is_code = is_code;
            cached.duration_ms = start.elapsed().as_secs_f64() * 1000.0;
            return cached;
        }

        // 2. Build ordered engine list (Azure F0 prioritized automatically when configured).
        let candidates = self.build_candidate_order(&cfg, preferred);
        let mut errors: Vec<String> = Vec::new();
        let mut translated_opt: Option<TranslationResult> = None;

        for engine_name in candidates {
            let Some(backend) = self.backends.get(&engine_name) else {
                continue;
            };
            if !backend.is_available() {
                debug!("Skipping unavailable translation backend '{engine_name}'");
                continue;
            }

            match backend
                .translate(&text, &requested_src, &resolved_target)
                .await
            {
                Ok(mut res) if !res.translated_text.trim().is_empty() => {
                    res.source_text = text.clone();
                    res.translated_text = res.translated_text.trim().nfc().collect();
                    if res.source_lang.trim().is_empty() || res.source_lang == "auto" {
                        res.source_lang = if requested_src != "auto" {
                            requested_src.clone()
                        } else {
                            detected_src.clone()
                        };
                    }
                    res.target_lang = resolved_target.clone();
                    res.is_code = is_code;
                    res.from_cache = false;
                    translated_opt = Some(res);
                    break;
                }
                Ok(_) => {
                    let msg = format!("{engine_name}: returned empty translation");
                    warn!("{msg}");
                    errors.push(msg);
                }
                Err(err) => {
                    warn!("Translator '{engine_name}' failed: {err}");
                    errors.push(format!("{engine_name}: {err}"));
                }
            }
        }

        let Some(mut result) = translated_opt else {
            return TranslationResult {
                source_text: text,
                translated_text: String::new(),
                source_lang: if requested_src != "auto" {
                    requested_src
                } else {
                    detected_src
                },
                target_lang: resolved_target,
                engine: String::new(),
                transliteration: String::new(),
                dictionary: None,
                from_cache: false,
                is_code,
                duration_ms: start.elapsed().as_secs_f64() * 1000.0,
                alternatives: Vec::new(),
                error: Some(if errors.is_empty() {
                    "No translation engines are available".to_string()
                } else {
                    format!("All translation engines failed: {}", errors.join("; "))
                }),
            };
        };

        // 3. Single-word dictionary enrichment (FreeDictionary + Azure bilingual merge).
        if req.include_dictionary && !is_code && is_single_word(&text) {
            let dict_src = if result.source_lang != "auto" && !result.source_lang.is_empty() {
                result.source_lang.as_str()
            } else {
                detect_language(&text)
            };

            let free_entry = if dict_src == "en" {
                if let Some(client) = &self.free_dict {
                    client.lookup(&text).await
                } else {
                    None
                }
            } else {
                None
            };

            let azure_entry = if let Some(azure) = &self.azure_backend {
                if azure.is_available() && dict_src != "auto" && dict_src != resolved_target {
                    azure
                        .lookup_dictionary(&text, dict_src, &resolved_target)
                        .await
                } else {
                    None
                }
            } else {
                None
            };

            result.dictionary = merge_dictionary_entries(free_entry, azure_entry);
        }

        result.duration_ms = start.elapsed().as_secs_f64() * 1000.0;

        // 4. Populate LRU and SQLite caches.
        self.store_cache(&text, &requested_src, &resolved_target, &result);

        result
    }

    fn build_candidate_order(&self, cfg: &AppConfig, preferred: Option<&str>) -> Vec<String> {
        let mut order: Vec<String> = Vec::new();
        let mut push_unique = |name: &str| {
            let trimmed = name.trim();
            if !trimmed.is_empty()
                && self.backends.contains_key(trimmed)
                && !order.iter().any(|existing| existing == trimmed)
            {
                order.push(trimmed.to_string());
            }
        };

        if let Some(pref) = preferred {
            push_unique(pref);
        }

        // Prioritize Microsoft Azure Translator automatically when configured.
        if let Some(azure) = self.backends.get("azure_translator") {
            if azure.is_available() {
                push_unique("azure_translator");
            }
        }

        for eng in &cfg.translation_engines {
            push_unique(eng);
        }

        if cfg.ollama_enabled {
            push_unique("ollama_local");
        }

        for eng in &self.backend_order {
            if eng == "ollama_local" && !cfg.ollama_enabled {
                continue;
            }
            push_unique(eng);
        }

        order
    }

    fn lookup_cache(
        &self,
        text: &str,
        requested_src: &str,
        detected_src: &str,
        target_lang: &str,
        preferred_engine: Option<&str>,
    ) -> Option<TranslationResult> {
        let engine_matches = |res: &TranslationResult| match preferred_engine {
            None => true,
            Some(pref) => res.engine.eq_ignore_ascii_case(pref),
        };

        // 1. In-memory LRU lookup.
        if let Ok(mut cache) = self.mem_cache.lock() {
            let exact_key = (
                text.to_string(),
                requested_src.to_string(),
                target_lang.to_string(),
            );
            if let Some(hit) = cache.get(&exact_key) {
                if engine_matches(hit) {
                    return Some(hit.clone());
                }
            }
            if requested_src == "auto" && detected_src != "auto" {
                let detected_key = (
                    text.to_string(),
                    detected_src.to_string(),
                    target_lang.to_string(),
                );
                if let Some(hit) = cache.get(&detected_key) {
                    if engine_matches(hit) {
                        return Some(hit.clone());
                    }
                }
            }
        }

        // 2. Persistent SQLite HistoryStore cache lookup.
        if let Some(store) = &self.store {
            if let Ok(Some(hit)) = store.get_cached_translation(text, requested_src, target_lang) {
                if engine_matches(&hit) {
                    if let Ok(mut cache) = self.mem_cache.lock() {
                        cache.put(
                            (
                                text.to_string(),
                                requested_src.to_string(),
                                target_lang.to_string(),
                            ),
                            hit.clone(),
                        );
                    }
                    return Some(hit);
                }
            }
        }

        None
    }

    fn store_cache(
        &self,
        text: &str,
        requested_src: &str,
        target_lang: &str,
        result: &TranslationResult,
    ) {
        if result.error.is_some() || result.translated_text.trim().is_empty() {
            return;
        }

        if let Ok(mut cache) = self.mem_cache.lock() {
            cache.put(
                (
                    text.to_string(),
                    result.source_lang.clone(),
                    target_lang.to_string(),
                ),
                result.clone(),
            );
            if requested_src != result.source_lang {
                cache.put(
                    (
                        text.to_string(),
                        requested_src.to_string(),
                        target_lang.to_string(),
                    ),
                    result.clone(),
                );
            }
        }

        if let Some(store) = &self.store {
            if let Err(err) = store.cache_translation(result) {
                warn!("Failed persisting translation cache: {err}");
            }
        }
    }
}

/// Splits long text into UTF-8 safe chunks each at most `max_chars` characters,
/// preferring paragraph, line, sentence, and whitespace boundaries.
pub fn split_text_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let max_chars = max_chars.max(1);
    if trimmed.chars().count() <= max_chars {
        return vec![trimmed.to_string()];
    }

    let mut chunks: Vec<String> = Vec::new();
    let mut remaining = trimmed;

    while !remaining.is_empty() {
        let total_chars = remaining.chars().count();
        if total_chars <= max_chars {
            let tail = remaining.trim();
            if !tail.is_empty() {
                chunks.push(tail.to_string());
            }
            break;
        }

        // Byte index corresponding to `max_chars` characters from start of `remaining`.
        let hard_byte = remaining
            .char_indices()
            .nth(max_chars)
            .map(|(idx, _)| idx)
            .unwrap_or(remaining.len());
        let window = &remaining[..hard_byte];
        let min_preferred = hard_byte / 2;

        let split_at = window
            .rfind("\n\n")
            .filter(|&i| i >= min_preferred)
            .map(|i| i + 2)
            .or_else(|| {
                window
                    .rfind('\n')
                    .filter(|&i| i >= min_preferred)
                    .map(|i| i + 1)
            })
            .or_else(|| {
                [". ", "! ", "? ", "。", "！", "？"]
                    .iter()
                    .filter_map(|delim| {
                        window
                            .rfind(delim)
                            .filter(|&i| i >= min_preferred)
                            .map(|i| i + delim.len())
                    })
                    .max()
            })
            .or_else(|| {
                window
                    .rfind(char::is_whitespace)
                    .filter(|&i| i >= min_preferred)
                    .map(|i| i + 1)
            })
            .unwrap_or(hard_byte);

        let piece = remaining[..split_at].trim();
        if !piece.is_empty() {
            chunks.push(piece.to_string());
        }
        remaining = remaining[split_at..].trim_start();
    }

    chunks
}

/// Merges a primary dictionary entry (typically FreeDictionary IPA/English)
/// with an optional secondary bilingual dictionary entry (e.g., Azure `/dictionary/lookup`).
pub fn merge_dictionary_entries(
    primary: Option<DictionaryEntry>,
    secondary: Option<DictionaryEntry>,
) -> Option<DictionaryEntry> {
    match (primary, secondary) {
        (None, None) => None,
        (Some(p), None) => Some(p),
        (None, Some(s)) => Some(s),
        (Some(mut p), Some(s)) => {
            if p.word.is_empty() {
                p.word = s.word;
            }
            if p.phonetic.is_empty() {
                p.phonetic = s.phonetic;
            }
            if p.audio_url.is_empty() {
                p.audio_url = s.audio_url;
            }

            for sec_m in s.meanings {
                if let Some(existing) = p
                    .meanings
                    .iter_mut()
                    .find(|m| m.part_of_speech.eq_ignore_ascii_case(&sec_m.part_of_speech))
                {
                    for def in sec_m.definitions {
                        if !existing
                            .definitions
                            .iter()
                            .any(|d| d.eq_ignore_ascii_case(&def))
                            && existing.definitions.len() < 8
                        {
                            existing.definitions.push(def);
                        }
                    }
                    for ex in sec_m.examples {
                        if !existing
                            .examples
                            .iter()
                            .any(|e| e.eq_ignore_ascii_case(&ex))
                            && existing.examples.len() < 4
                        {
                            existing.examples.push(ex);
                        }
                    }
                    for syn in sec_m.synonyms {
                        if !existing
                            .synonyms
                            .iter()
                            .any(|sy| sy.eq_ignore_ascii_case(&syn))
                            && existing.synonyms.len() < 8
                        {
                            existing.synonyms.push(syn);
                        }
                    }
                } else {
                    p.meanings.push(DictionaryMeaning {
                        part_of_speech: sec_m.part_of_speech,
                        definitions: sec_m.definitions,
                        examples: sec_m.examples,
                        synonyms: sec_m.synonyms,
                    });
                }
            }

            Some(p)
        }
    }
}
