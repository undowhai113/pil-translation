//! Free English Dictionary API client (`https://api.dictionaryapi.dev`).
//!
//! Fetches rich IPA phonetics, audio pronunciation URLs, parts of speech,
//! definitions, examples, and synonyms with an in-memory LRU cache.

use std::num::NonZeroUsize;
use std::sync::Mutex;
use std::time::Duration;

use lru::LruCache;
use reqwest::Client;
use serde_json::Value;

use crate::models::{DictionaryEntry, DictionaryMeaning};
use crate::smart_text::normalize_for_lookup;

const FREE_DICT_ENDPOINT: &str = "https://api.dictionaryapi.dev/api/v2/entries/en";
const DICT_CACHE_CAPACITY: usize = 256;

/// Client for `api.dictionaryapi.dev` with built-in LRU caching.
pub struct FreeDictionaryClient {
    client: Client,
    cache: Mutex<LruCache<String, Option<DictionaryEntry>>>,
}

impl Default for FreeDictionaryClient {
    fn default() -> Self {
        Self::new()
    }
}

impl FreeDictionaryClient {
    /// Creates a new `FreeDictionaryClient`.
    pub fn new() -> Self {
        let client = Client::builder()
            .timeout(Duration::from_secs(6))
            .connect_timeout(Duration::from_secs(3))
            .user_agent("PiliTranslator/0.2")
            .build()
            .unwrap_or_else(|_| Client::new());
        let cap = NonZeroUsize::new(DICT_CACHE_CAPACITY).expect("non-zero capacity");
        Self {
            client,
            cache: Mutex::new(LruCache::new(cap)),
        }
    }

    /// Looks up an English word, consulting the in-memory LRU cache first.
    pub async fn lookup(&self, word: &str) -> Option<DictionaryEntry> {
        let key = normalize_for_lookup(word);
        if key.is_empty() || key.contains(char::is_whitespace) {
            return None;
        }

        if let Ok(mut cache) = self.cache.lock() {
            if let Some(cached) = cache.get(&key) {
                return cached.clone();
            }
        }

        let url = format!("{FREE_DICT_ENDPOINT}/{}", urlencoding::encode(&key));
        let fetched = match self.client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() => resp
                .text()
                .await
                .ok()
                .and_then(|body| parse_dictionary_api_response(&body, &key)),
            Ok(resp) if resp.status().as_u16() == 404 => {
                // Cache confirmed 404 misses to avoid repeated lookups.
                if let Ok(mut cache) = self.cache.lock() {
                    cache.put(key, None);
                }
                return None;
            }
            _ => return None, // Do not cache transient network errors.
        };

        if let Ok(mut cache) = self.cache.lock() {
            cache.put(key, fetched.clone());
        }
        fetched
    }

    /// Inserts an entry directly into the in-memory cache (useful for testing/preloading).
    pub fn insert_cached(&self, word: &str, entry: Option<DictionaryEntry>) {
        let key = normalize_for_lookup(word);
        if !key.is_empty() {
            if let Ok(mut cache) = self.cache.lock() {
                cache.put(key, entry);
            }
        }
    }
}

/// Parses a `dictionaryapi.dev/api/v2/entries/en/<word>` JSON response into a [`DictionaryEntry`].
pub fn parse_dictionary_api_response(
    raw_body: &str,
    fallback_word: &str,
) -> Option<DictionaryEntry> {
    let parsed: Value = serde_json::from_str(raw_body).ok()?;
    let entries = parsed.as_array()?;
    let first = entries.first()?;

    let word = first
        .get("word")
        .and_then(Value::as_str)
        .unwrap_or(fallback_word)
        .trim()
        .to_string();

    let mut phonetic = first
        .get("phonetic")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .to_string();
    let mut audio_url = String::new();

    for entry in entries {
        if let Some(phonetics) = entry.get("phonetics").and_then(Value::as_array) {
            for item in phonetics {
                if phonetic.is_empty() {
                    if let Some(text) = item.get("text").and_then(Value::as_str) {
                        let clean = text.trim();
                        if !clean.is_empty() {
                            phonetic = clean.to_string();
                        }
                    }
                }
                if let Some(audio) = item.get("audio").and_then(Value::as_str) {
                    let clean_audio = normalize_audio_url(audio);
                    if !clean_audio.is_empty() {
                        // Prefer US pronunciation audio if available, otherwise take the first valid URL.
                        if audio_url.is_empty() || clean_audio.contains("-us.") {
                            audio_url = clean_audio;
                        }
                    }
                }
            }
        }
    }

    let mut meanings: Vec<DictionaryMeaning> = Vec::new();
    for entry in entries {
        let Some(raw_meanings) = entry.get("meanings").and_then(Value::as_array) else {
            continue;
        };
        for m in raw_meanings {
            let pos = m
                .get("partOfSpeech")
                .and_then(Value::as_str)
                .unwrap_or("other")
                .trim()
                .to_ascii_lowercase();

            let mut definitions: Vec<String> = Vec::new();
            let mut examples: Vec<String> = Vec::new();
            let mut synonyms: Vec<String> = Vec::new();

            if let Some(m_syns) = m.get("synonyms").and_then(Value::as_array) {
                for s in m_syns {
                    if let Some(sv) = s.as_str() {
                        push_unique_ci(&mut synonyms, sv, 6);
                    }
                }
            }

            if let Some(raw_defs) = m.get("definitions").and_then(Value::as_array) {
                for d in raw_defs {
                    if let Some(def) = d.get("definition").and_then(Value::as_str) {
                        push_unique_ci(&mut definitions, def, 4);
                    }
                    if let Some(ex) = d.get("example").and_then(Value::as_str) {
                        push_unique_ci(&mut examples, ex, 3);
                    }
                    if let Some(d_syns) = d.get("synonyms").and_then(Value::as_array) {
                        for s in d_syns {
                            if let Some(sv) = s.as_str() {
                                push_unique_ci(&mut synonyms, sv, 6);
                            }
                        }
                    }
                }
            }

            if definitions.is_empty() {
                continue;
            }

            if let Some(existing) = meanings
                .iter_mut()
                .find(|em| em.part_of_speech.eq_ignore_ascii_case(&pos))
            {
                for def in definitions {
                    push_unique_ci(&mut existing.definitions, &def, 4);
                }
                for ex in examples {
                    push_unique_ci(&mut existing.examples, &ex, 3);
                }
                for syn in synonyms {
                    push_unique_ci(&mut existing.synonyms, &syn, 6);
                }
            } else {
                meanings.push(DictionaryMeaning {
                    part_of_speech: pos,
                    definitions,
                    examples,
                    synonyms,
                });
            }
        }
    }

    if meanings.is_empty() && phonetic.is_empty() && audio_url.is_empty() {
        return None;
    }

    Some(DictionaryEntry {
        word,
        phonetic,
        audio_url,
        meanings,
    })
}

fn normalize_audio_url(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.starts_with("//") {
        format!("https:{trimmed}")
    } else {
        trimmed.to_string()
    }
}

fn push_unique_ci(target: &mut Vec<String>, candidate: &str, max_len: usize) {
    if target.len() >= max_len {
        return;
    }
    let trimmed = candidate.trim();
    if trimmed.is_empty() {
        return;
    }
    if !target.iter().any(|item| item.eq_ignore_ascii_case(trimmed)) {
        target.push(trimmed.to_string());
    }
}
