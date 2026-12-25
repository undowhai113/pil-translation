//! Core data models and shared contracts for Pili (`pili-translator`).

use serde::{Deserialize, Serialize};

/// Default Microsoft Azure Translator global endpoint.
pub const DEFAULT_AZURE_ENDPOINT: &str = "https://api.cognitive.microsofttranslator.com";

/// Default Microsoft Azure Translator region.
pub const DEFAULT_AZURE_REGION: &str = "southeastasia";

/// Animation and behavioral states for the desktop pet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PetState {
    #[default]
    Idle,
    Walking,
    Sleeping,
    Dragged,
    Falling,
    Thinking,
    Speaking,
    Ghost,
}

impl PetState {
    /// Returns all 8 pet states in canonical order.
    pub const fn all() -> &'static [PetState] {
        &[
            PetState::Idle,
            PetState::Walking,
            PetState::Sleeping,
            PetState::Dragged,
            PetState::Falling,
            PetState::Thinking,
            PetState::Speaking,
            PetState::Ghost,
        ]
    }

    /// Returns the lowercase snake_case name of this state.
    pub const fn as_str(&self) -> &'static str {
        match self {
            PetState::Idle => "idle",
            PetState::Walking => "walking",
            PetState::Sleeping => "sleeping",
            PetState::Dragged => "dragged",
            PetState::Falling => "falling",
            PetState::Thinking => "thinking",
            PetState::Speaking => "speaking",
            PetState::Ghost => "ghost",
        }
    }
}

/// A single recognized text bounding box from OCR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrBox {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub confidence: f32,
}

/// Output of an OCR engine invocation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct OcrResult {
    pub text: String,
    pub boxes: Vec<OcrBox>,
    pub engine: String,
    pub confidence: f32,
    pub duration_ms: f64,
    pub image_hash: String,
    pub error: Option<String>,
}

/// A part-of-speech grouping of definitions, examples, and synonyms.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryMeaning {
    pub part_of_speech: String,
    pub definitions: Vec<String>,
    pub examples: Vec<String>,
    pub synonyms: Vec<String>,
}

/// Rich dictionary lookup data for a word or short phrase.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub word: String,
    pub phonetic: String,
    pub audio_url: String,
    pub meanings: Vec<DictionaryMeaning>,
}

/// Input request passed to the translation pipeline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationRequest {
    pub text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub preferred_engine: Option<String>,
    pub include_dictionary: bool,
    pub clean_ocr: bool,
}

impl Default for TranslationRequest {
    fn default() -> Self {
        Self {
            text: String::new(),
            source_lang: "auto".to_string(),
            target_lang: "vi".to_string(),
            preferred_engine: None,
            include_dictionary: true,
            clean_ocr: false,
        }
    }
}

/// Result returned by a translation backend or cache.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TranslationResult {
    pub source_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub engine: String,
    pub transliteration: String,
    pub dictionary: Option<DictionaryEntry>,
    pub from_cache: bool,
    pub is_code: bool,
    pub duration_ms: f64,
    pub alternatives: Vec<String>,
    pub error: Option<String>,
}

/// A persisted translation record in the local history database.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryItem {
    pub id: Option<i64>,
    pub source_text: String,
    pub translated_text: String,
    pub source_lang: String,
    pub target_lang: String,
    pub engine: String,
    pub phonetic: String,
    pub favorite: bool,
    pub created_at: String,
}

/// Screen rectangle in virtual desktop coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// Current schema version for [`AppConfig`] smooth upgrades.
pub const CURRENT_CONFIG_VERSION: u32 = 3;

const fn legacy_config_version() -> u32 {
    1
}

/// Default frosted glass opacity for Pili panels (`0.55..=1.0`).
pub const DEFAULT_GLASS_OPACITY: f32 = 0.88;

/// Minimum allowed frosted glass opacity.
pub const MIN_GLASS_OPACITY: f32 = 0.55;

/// Maximum allowed frosted glass opacity.
pub const MAX_GLASS_OPACITY: f32 = 1.0;

/// Microsoft Azure Translator F0 free tier monthly character allowance (2M chars).
pub const AZURE_F0_MONTHLY_CHAR_LIMIT: u64 = 2_000_000;

/// User-configurable settings for Pili.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    #[serde(default = "legacy_config_version")]
    pub config_version: u32,
    pub primary_lang: String,
    pub secondary_lang: String,
    pub auto_bidirectional: bool,
    pub translation_engines: Vec<String>,
    pub azure_translator_key: String,
    pub azure_translator_region: String,
    pub azure_translator_endpoint: String,
    pub ollama_enabled: bool,
    pub ollama_url: String,
    pub ollama_model: String,
    pub ocr_engine: String,
    pub ocr_langs: Vec<String>,
    pub show_inplace_overlay: bool,
    pub pet_skin: String,
    pub custom_skin_dir: String,
    pub pet_size: u32,
    pub pet_wander: bool,
    pub pet_gravity: bool,
    pub pet_pos_x: Option<f32>,
    pub pet_pos_y: Option<f32>,
    pub ghost_mode: bool,
    pub ghost_opacity: f32,
    pub break_reminder_minutes: u32,
    pub enable_break_reminder: bool,
    pub enable_double_copy_translate: bool,
    pub hotkey_snip: String,
    pub hotkey_clipboard: String,
    pub hotkey_live_box: String,
    pub hotkey_ghost: String,
    pub hotkey_quick_input: String,
    pub live_box_interval_ms: u64,
    pub theme: String,
    pub glass_opacity: f32,
    pub azure_chars_month: String,
    pub azure_chars_used: u64,
    pub tts_enabled: bool,
    pub tts_voice_en: String,
    pub tts_voice_vi: String,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            config_version: CURRENT_CONFIG_VERSION,
            primary_lang: "vi".to_string(),
            secondary_lang: "en".to_string(),
            auto_bidirectional: true,
            translation_engines: vec![
                "azure_translator".to_string(),
                "google_free".to_string(),
                "lingva_free".to_string(),
                "mymemory_free".to_string(),
            ],
            azure_translator_key: String::new(),
            azure_translator_region: DEFAULT_AZURE_REGION.to_string(),
            azure_translator_endpoint: DEFAULT_AZURE_ENDPOINT.to_string(),
            ollama_enabled: false,
            ollama_url: "http://localhost:11434".to_string(),
            ollama_model: "qwen2.5:3b".to_string(),
            ocr_engine: "auto".to_string(),
            ocr_langs: vec!["en".to_string(), "vi".to_string()],
            show_inplace_overlay: false,
            pet_skin: "wlop_1".to_string(),
            custom_skin_dir: String::new(),
            pet_size: 74,
            pet_wander: false,
            pet_gravity: false,
            pet_pos_x: None,
            pet_pos_y: None,
            ghost_mode: false,
            ghost_opacity: 0.35,
            break_reminder_minutes: 45,
            enable_break_reminder: false,
            enable_double_copy_translate: true,
            hotkey_snip: "Alt+Q".to_string(),
            hotkey_clipboard: "Alt+T".to_string(),
            hotkey_live_box: "Alt+L".to_string(),
            hotkey_ghost: "Alt+G".to_string(),
            hotkey_quick_input: "Alt+I".to_string(),
            live_box_interval_ms: 800,
            theme: "obsidian".to_string(),
            glass_opacity: DEFAULT_GLASS_OPACITY,
            azure_chars_month: String::new(),
            azure_chars_used: 0,
            tts_enabled: true,
            tts_voice_en: "en-US-AriaNeural".to_string(),
            tts_voice_vi: "vi-VN-HoaiMyNeural".to_string(),
        }
    }
}

impl AppConfig {
    /// Clamps `glass_opacity` into `[0.55, 1.0]`, replacing non-finite values with the default.
    pub fn clamp_glass_opacity(&mut self) {
        if !self.glass_opacity.is_finite() {
            self.glass_opacity = DEFAULT_GLASS_OPACITY;
        } else {
            self.glass_opacity = self
                .glass_opacity
                .clamp(MIN_GLASS_OPACITY, MAX_GLASS_OPACITY);
        }
    }

    /// Records Azure Translator character usage for billing month `ym` (`"YYYY-MM"`).
    /// Resets `azure_chars_used` automatically when entering a new month.
    pub fn record_azure_usage(&mut self, char_count: usize, ym: &str) {
        let month = ym.trim();
        if month.is_empty() {
            return;
        }
        if self.azure_chars_month != month {
            self.azure_chars_month = month.to_string();
            self.azure_chars_used = 0;
        }
        self.azure_chars_used = self.azure_chars_used.saturating_add(char_count as u64);
    }
}
