//! Comprehensive unit tests for Pili core modules:
//! `models`, `config`, `storage`, `smart_text`, and bundled Vietnamese font coverage.

use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::thread;

use ab_glyph::{Font, FontRef};
use tempfile::TempDir;

use pili_translator::config::{
    effective_azure_endpoint, effective_azure_key, effective_azure_region, ConfigManager,
};
use pili_translator::models::{
    AppConfig, DictionaryEntry, DictionaryMeaning, HistoryItem, OcrBox, OcrResult, PetState,
    ScreenRect, TranslationRequest, TranslationResult, AZURE_F0_MONTHLY_CHAR_LIMIT,
    DEFAULT_AZURE_ENDPOINT, DEFAULT_AZURE_REGION, DEFAULT_GLASS_OPACITY, MAX_GLASS_OPACITY,
    MIN_GLASS_OPACITY,
};
use pili_translator::smart_text::{
    clean_ocr_text, detect_language, is_code_like, is_single_word, normalize_for_lookup,
    resolve_target_lang,
};
use pili_translator::storage::HistoryStore;

static ENV_MUTEX: Mutex<()> = Mutex::new(());

struct EnvGuard {
    saved: Vec<(&'static str, Option<String>)>,
}

impl EnvGuard {
    fn new(keys: &[&'static str]) -> Self {
        let saved = keys
            .iter()
            .map(|&k| (k, std::env::var(k).ok()))
            .collect();
        for &k in keys {
            // SAFETY: serialized by ENV_MUTEX across all env-mutating tests.
            unsafe { std::env::remove_var(k) };
        }
        Self { saved }
    }

    fn set(&self, key: &str, value: &str) {
        // SAFETY: serialized by ENV_MUTEX across all env-mutating tests.
        unsafe { std::env::set_var(key, value) };
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (k, val) in &self.saved {
            match val {
                Some(v) => unsafe { std::env::set_var(k, v) },
                None => unsafe { std::env::remove_var(k) },
            }
        }
    }
}

fn sample_result(source: &str, translated: &str) -> TranslationResult {
    TranslationResult {
        source_text: source.to_string(),
        translated_text: translated.to_string(),
        source_lang: "en".to_string(),
        target_lang: "vi".to_string(),
        engine: "google_free".to_string(),
        transliteration: String::new(),
        dictionary: None,
        from_cache: false,
        is_code: false,
        duration_ms: 42.5,
        alternatives: vec!["chào".to_string()],
        error: None,
    }
}

// ============================================================================
// Models tests
// ============================================================================

#[test]
fn test_app_config_defaults_and_serde_roundtrip() {
    let cfg = AppConfig::default();
    assert_eq!(cfg.primary_lang, "vi");
    assert_eq!(cfg.secondary_lang, "en");
    assert!(cfg.auto_bidirectional);
    assert_eq!(
        cfg.translation_engines,
        vec![
            "azure_translator",
            "google_free",
            "lingva_free",
            "mymemory_free"
        ]
    );
    assert_eq!(cfg.azure_translator_key, "");
    assert_eq!(cfg.azure_translator_region, DEFAULT_AZURE_REGION);
    assert_eq!(cfg.azure_translator_endpoint, DEFAULT_AZURE_ENDPOINT);
    assert!(!cfg.ollama_enabled);
    assert_eq!(cfg.ollama_url, "http://localhost:11434");
    assert_eq!(cfg.ollama_model, "qwen2.5:3b");
    assert_eq!(cfg.ocr_engine, "auto");
    assert_eq!(cfg.ocr_langs, vec!["en", "vi"]);
    assert!(!cfg.show_inplace_overlay);
    assert_eq!(cfg.pet_skin, "wlop_1");
    assert_eq!(cfg.pet_size, 74);
    assert!(!cfg.pet_wander);
    assert!(!cfg.pet_gravity);
    assert!(cfg.pet_pos_x.is_none());
    assert!(cfg.pet_pos_y.is_none());
    assert!(!cfg.ghost_mode);
    assert!((cfg.ghost_opacity - 0.35).abs() < f32::EPSILON);
    assert_eq!(cfg.break_reminder_minutes, 45);
    assert!(!cfg.enable_break_reminder);
    assert!(cfg.enable_double_copy_translate);
    assert_eq!(cfg.hotkey_snip, "Alt+Q");
    assert_eq!(cfg.hotkey_clipboard, "Alt+T");
    assert_eq!(cfg.hotkey_live_box, "Alt+L");
    assert_eq!(cfg.hotkey_ghost, "Alt+G");
    assert_eq!(cfg.hotkey_quick_input, "Alt+I");
    assert_eq!(cfg.live_box_interval_ms, 800);
    assert_eq!(cfg.theme, "obsidian");
    assert!((cfg.glass_opacity - DEFAULT_GLASS_OPACITY).abs() < f32::EPSILON);
    assert_eq!(cfg.azure_chars_month, "");
    assert_eq!(cfg.azure_chars_used, 0);
    assert_eq!(AZURE_F0_MONTHLY_CHAR_LIMIT, 2_000_000);
    assert!(cfg.tts_enabled);
    assert_eq!(cfg.tts_voice_en, "en-US-AriaNeural");
    assert_eq!(cfg.tts_voice_vi, "vi-VN-HoaiMyNeural");

    let json = serde_json::to_string(&cfg).unwrap();
    let parsed: AppConfig = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, cfg);

    // Partial JSON with legacy theme & unknown extra field still deserializes cleanly via #[serde(default)]
    let partial: AppConfig =
        serde_json::from_str(r#"{"theme":"light","unknown_future_field":123}"#).unwrap();
    assert_eq!(partial.theme, "light");
    assert!((partial.glass_opacity - DEFAULT_GLASS_OPACITY).abs() < f32::EPSILON);
    assert_eq!(partial.azure_chars_used, 0);
    assert_eq!(partial.pet_skin, "wlop_1");
    assert_eq!(partial.hotkey_snip, "Alt+Q");
}

#[test]
fn test_app_config_glass_opacity_clamping_and_azure_usage_rollover() {
    // 1. Direct clamp_glass_opacity behavior across bounds & non-finite values
    let mut cfg = AppConfig {
        glass_opacity: 0.12,
        ..AppConfig::default()
    };
    cfg.clamp_glass_opacity();
    assert!((cfg.glass_opacity - MIN_GLASS_OPACITY).abs() < f32::EPSILON);

    cfg.glass_opacity = 1.75;
    cfg.clamp_glass_opacity();
    assert!((cfg.glass_opacity - MAX_GLASS_OPACITY).abs() < f32::EPSILON);

    cfg.glass_opacity = f32::NAN;
    cfg.clamp_glass_opacity();
    assert!((cfg.glass_opacity - DEFAULT_GLASS_OPACITY).abs() < f32::EPSILON);

    cfg.glass_opacity = f32::INFINITY;
    cfg.clamp_glass_opacity();
    assert!((cfg.glass_opacity - DEFAULT_GLASS_OPACITY).abs() < f32::EPSILON);

    // 2. ConfigManager::save & load clamp out-of-range glass_opacity cleanly
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("clamped_config.json");
    let mgr = ConfigManager::new(Some(cfg_path.clone()));

    let low = AppConfig {
        theme: "sakura".to_string(),
        glass_opacity: 0.10,
        ..AppConfig::default()
    };
    mgr.save(&low).unwrap();
    let loaded_low = mgr.load();
    assert_eq!(loaded_low.theme, "sakura");
    assert!((loaded_low.glass_opacity - MIN_GLASS_OPACITY).abs() < f32::EPSILON);

    fs::write(&cfg_path, r#"{"theme":"porcelain","glass_opacity":2.5}"#).unwrap();
    let loaded_high = mgr.load();
    assert_eq!(loaded_high.theme, "porcelain");
    assert!((loaded_high.glass_opacity - MAX_GLASS_OPACITY).abs() < f32::EPSILON);

    // 3. AppConfig::record_azure_usage monthly accumulation + month-rollover reset
    let mut usage_cfg = AppConfig::default();
    usage_cfg.record_azure_usage(125_000, "2026-12");
    assert_eq!(usage_cfg.azure_chars_month, "2026-12");
    assert_eq!(usage_cfg.azure_chars_used, 125_000);

    usage_cfg.record_azure_usage(17_500, "2026-12");
    assert_eq!(usage_cfg.azure_chars_month, "2026-12");
    assert_eq!(usage_cfg.azure_chars_used, 142_500);

    // Empty / whitespace month string is safely ignored
    usage_cfg.record_azure_usage(999, "   ");
    assert_eq!(usage_cfg.azure_chars_month, "2026-12");
    assert_eq!(usage_cfg.azure_chars_used, 142_500);

    // Entering a new billing month resets usage cleanly to the new month's count
    usage_cfg.record_azure_usage(4_200, "2027-01");
    assert_eq!(usage_cfg.azure_chars_month, "2027-01");
    assert_eq!(usage_cfg.azure_chars_used, 4_200);

    // Persists through ConfigManager roundtrip
    mgr.save(&usage_cfg).unwrap();
    let persisted = mgr.load();
    assert_eq!(persisted.azure_chars_month, "2027-01");
    assert_eq!(persisted.azure_chars_used, 4_200);
}

#[test]
fn test_pet_state_and_contracts_serde() {
    assert_eq!(PetState::all().len(), 8);
    for &state in PetState::all() {
        let json = serde_json::to_string(&state).unwrap();
        assert_eq!(json, format!("\"{}\"", state.as_str()));
        let back: PetState = serde_json::from_str(&json).unwrap();
        assert_eq!(back, state);
    }

    let ocr = OcrResult {
        text: "Xin chào".to_string(),
        boxes: vec![OcrBox {
            text: "Xin chào".to_string(),
            x: 10,
            y: 20,
            width: 100,
            height: 24,
            confidence: 0.98,
        }],
        engine: "tesseract".to_string(),
        confidence: 0.98,
        duration_ms: 15.2,
        image_hash: "abc123".to_string(),
        error: None,
    };
    let ocr_back: OcrResult = serde_json::from_str(&serde_json::to_string(&ocr).unwrap()).unwrap();
    assert_eq!(ocr_back, ocr);

    let req = TranslationRequest::default();
    assert_eq!(req.source_lang, "auto");
    assert_eq!(req.target_lang, "vi");
    assert!(req.include_dictionary);

    let rect = ScreenRect {
        x: -1920,
        y: 0,
        width: 3840,
        height: 1080,
    };
    let rect_back: ScreenRect =
        serde_json::from_str(&serde_json::to_string(&rect).unwrap()).unwrap();
    assert_eq!(rect_back, rect);

    let item = HistoryItem {
        id: Some(7),
        source_text: "cat".to_string(),
        translated_text: "con mèo".to_string(),
        source_lang: "en".to_string(),
        target_lang: "vi".to_string(),
        engine: "azure_translator".to_string(),
        phonetic: "/kæt/".to_string(),
        favorite: true,
        created_at: "2026-12-22T00:00:00Z".to_string(),
    };
    let item_back: HistoryItem =
        serde_json::from_str(&serde_json::to_string(&item).unwrap()).unwrap();
    assert_eq!(item_back, item);
}

// ============================================================================
// ConfigManager & Azure env fallback tests
// ============================================================================

#[test]
fn test_config_manager_save_load_and_resilience() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("nested").join("config.json");
    let mgr = ConfigManager::new(Some(cfg_path.clone()));

    // Missing file -> defaults
    assert_eq!(mgr.load(), AppConfig::default());

    // Save custom config with Vietnamese text and Azure F0 fields
    let custom = AppConfig {
        theme: "light".to_string(),
        pet_skin: "shiba_pup".to_string(),
        pet_size: 128,
        azure_translator_key: "secret-f0-key".to_string(),
        azure_translator_region: "eastasia".to_string(),
        custom_skin_dir: "/tmp/mèo_skin".to_string(),
        ..AppConfig::default()
    };
    mgr.save(&custom).unwrap();
    assert!(cfg_path.exists());
    assert_eq!(mgr.load(), custom);

    // Corrupt JSON -> defaults
    fs::write(&cfg_path, "{ not valid json").unwrap();
    assert_eq!(mgr.load(), AppConfig::default());

    // Partially corrupt JSON (wrong type on pet_size, valid theme & pet_skin)
    fs::write(
        &cfg_path,
        r#"{"theme":"light","pet_skin":"pixel_slime","pet_size":"oops","ghost_mode":"true"}"#,
    )
    .unwrap();
    let recovered = mgr.load();
    assert_eq!(recovered.theme, "light");
    assert_eq!(recovered.pet_skin, "pixel_slime");
    assert_eq!(recovered.pet_size, 74); // fell back to compact default
    assert!(recovered.ghost_mode); // coerced "true" -> true
}

#[test]
fn test_legacy_v1_config_migrates_to_wlop_and_free_float() {
    let dir = TempDir::new().unwrap();
    let cfg_path = dir.path().join("legacy_v1.json");
    let mgr = ConfigManager::new(Some(cfg_path.clone()));

    // Simulate a config.json saved by an earlier Pili build (no config_version field)
    fs::write(
        &cfg_path,
        r#"{
            "pet_skin": "mochi_cat",
            "pet_size": 96,
            "pet_wander": true,
            "pet_gravity": true,
            "azure_translator_key": "keep-my-azure-key",
            "theme": "dark"
        }"#,
    )
    .unwrap();

    let migrated = mgr.load();
    assert_eq!(migrated.config_version, 3);
    assert_eq!(migrated.pet_skin, "wlop_1");
    assert_eq!(migrated.pet_size, 74);
    assert!(!migrated.pet_wander);
    assert!(!migrated.pet_gravity);
    assert_eq!(migrated.azure_translator_key, "keep-my-azure-key");

    // Once at current schema version, explicitly choosing mochi_cat + custom size + gravity is preserved
    let mut custom_v3 = migrated;
    custom_v3.pet_skin = "mochi_cat".to_string();
    custom_v3.pet_size = 104;
    custom_v3.pet_gravity = true;
    mgr.save(&custom_v3).unwrap();
    let reloaded = mgr.load();
    assert_eq!(reloaded.pet_skin, "mochi_cat");
    assert_eq!(reloaded.pet_size, 104);
    assert!(reloaded.pet_gravity);
}

#[test]
fn test_effective_azure_env_fallbacks() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let env = EnvGuard::new(&[
        "AZURE_TRANSLATOR_KEY",
        "AZURE_TRANSLATOR_REGION",
        "AZURE_TRANSLATOR_ENDPOINT",
    ]);

    // 1. Default config, no env vars
    let default_cfg = AppConfig::default();
    assert_eq!(effective_azure_key(&default_cfg), "");
    assert_eq!(effective_azure_region(&default_cfg), "southeastasia");
    assert_eq!(effective_azure_endpoint(&default_cfg), DEFAULT_AZURE_ENDPOINT);

    // 2. Default config + env vars set -> env vars take effect!
    env.set("AZURE_TRANSLATOR_KEY", "  env-key-123  ");
    env.set("AZURE_TRANSLATOR_REGION", "  eastus  ");
    env.set(
        "AZURE_TRANSLATOR_ENDPOINT",
        "  https://custom-env.translator.example  ",
    );
    assert_eq!(effective_azure_key(&default_cfg), "env-key-123");
    assert_eq!(ConfigManager::effective_azure_key(&default_cfg), "env-key-123");
    assert_eq!(effective_azure_region(&default_cfg), "eastus");
    assert_eq!(ConfigManager::effective_azure_region(&default_cfg), "eastus");
    assert_eq!(
        effective_azure_endpoint(&default_cfg),
        "https://custom-env.translator.example"
    );
    assert_eq!(
        ConfigManager::effective_azure_endpoint(&default_cfg),
        "https://custom-env.translator.example"
    );

    // 3. Explicit config values take priority over env vars
    let explicit_cfg = AppConfig {
        azure_translator_key: "cfg-key-999".to_string(),
        azure_translator_region: "southeastasia".to_string(),
        azure_translator_endpoint: "https://cfg.translator.example".to_string(),
        ..AppConfig::default()
    };
    assert_eq!(effective_azure_key(&explicit_cfg), "cfg-key-999");
    assert_eq!(effective_azure_region(&explicit_cfg), "southeastasia");
    assert_eq!(
        effective_azure_endpoint(&explicit_cfg),
        "https://cfg.translator.example"
    );

    // 4. Empty endpoint/region in config fall back to env vars
    let empty_cfg = AppConfig {
        azure_translator_key: "cfg-key".to_string(),
        azure_translator_region: "".to_string(),
        azure_translator_endpoint: "   ".to_string(),
        ..AppConfig::default()
    };
    assert_eq!(effective_azure_region(&empty_cfg), "eastus");
    assert_eq!(
        effective_azure_endpoint(&empty_cfg),
        "https://custom-env.translator.example"
    );
}

// ============================================================================
// HistoryStore tests (CRUD, Unicode search, cache, concurrency, exports)
// ============================================================================

#[test]
fn test_history_store_crud_and_unicode_search() {
    let store = HistoryStore::in_memory().unwrap();

    let mut r1 = sample_result("Serendipity", "Sự tình cờ may mắn");
    r1.dictionary = Some(DictionaryEntry {
        word: "serendipity".to_string(),
        phonetic: "/ˌsɛrənˈdɪpɪti/".to_string(),
        audio_url: "https://example.com/audio.mp3".to_string(),
        meanings: vec![DictionaryMeaning {
            part_of_speech: "noun".to_string(),
            definitions: vec!["Finding good things by chance".to_string()],
            examples: vec!["A fortunate stroke of serendipity.".to_string()],
            synonyms: vec!["chance".to_string()],
        }],
    });
    let item1 = store.add(&r1).unwrap();
    assert!(item1.id.is_some());
    assert_eq!(item1.phonetic, "/ˌsɛrənˈdɪpɪti/");
    assert!(!item1.favorite);

    let mut r2 = sample_result("Xin chào thế giới", "Hello world");
    r2.source_lang = "vi".to_string();
    r2.target_lang = "en".to_string();
    r2.engine = "azure_translator".to_string();
    r2.transliteration = "sin chao".to_string();
    let item2 = store.add(&r2).unwrap();
    assert_eq!(item2.phonetic, "sin chao");

    // Newest first
    let all = store.list_items("", false, 100).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[0].id, item2.id);
    assert_eq!(all[1].id, item1.id);

    // Limit works
    assert_eq!(store.list_items("", false, 1).unwrap().len(), 1);
    // Limit 0 returns all
    assert_eq!(store.list_items("", false, 0).unwrap().len(), 2);

    // Unicode case-insensitive search (including Vietnamese diacritics)
    let vi_hits = store.list_items("TÌNH CỜ", false, 10).unwrap();
    assert_eq!(vi_hits.len(), 1);
    assert_eq!(vi_hits[0].source_text, "Serendipity");

    let vi_src_hits = store.list_items("THẾ GIỚI", false, 10).unwrap();
    assert_eq!(vi_src_hits.len(), 1);
    assert_eq!(vi_src_hits[0].engine, "azure_translator");

    let engine_hits = store.list_items("AZURE", false, 10).unwrap();
    assert_eq!(engine_hits.len(), 1);

    let phonetic_hits = store.list_items("sɛrən", false, 10).unwrap();
    assert_eq!(phonetic_hits.len(), 1);

    // Favorite toggle
    let id1 = item1.id.unwrap();
    assert!(store.toggle_favorite(id1).unwrap());
    assert_eq!(store.list_items("", true, 10).unwrap().len(), 1);
    assert!(!store.toggle_favorite(999_999).unwrap());

    // Clear keeping favorites
    store.clear(true).unwrap();
    let remaining = store.list_items("", false, 10).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, Some(id1));

    // Delete & clear all
    store.delete(id1).unwrap();
    assert!(store.list_items("", false, 10).unwrap().is_empty());

    store.add(&r1).unwrap();
    store.toggle_favorite(store.list_items("", false, 10).unwrap()[0].id.unwrap()).unwrap();
    store.clear(false).unwrap();
    assert!(store.list_items("", false, 10).unwrap().is_empty());
}

#[test]
fn test_translation_cache_and_auto_fallback() {
    let store = HistoryStore::in_memory().unwrap();

    // Errored or empty results must NOT be cached
    let mut err_res = sample_result("fail", "bad");
    err_res.error = Some("network timeout".to_string());
    store.cache_translation(&err_res).unwrap();
    assert!(store.get_cached_translation("fail", "en", "vi").unwrap().is_none());

    let empty_res = sample_result("empty", "   ");
    store.cache_translation(&empty_res).unwrap();
    assert!(store.get_cached_translation("empty", "en", "vi").unwrap().is_none());

    // Valid result with dictionary cached and retrieved
    let mut ok_res = sample_result("  ephemeral  ", "phù du");
    ok_res.dictionary = Some(DictionaryEntry {
        word: "ephemeral".to_string(),
        phonetic: "/ɪˈfɛm.ə.rəl/".to_string(),
        audio_url: String::new(),
        meanings: vec![DictionaryMeaning {
            part_of_speech: "adjective".to_string(),
            definitions: vec!["Lasting for a very short time.".to_string()],
            examples: vec![],
            synonyms: vec!["fleeting".to_string()],
        }],
    });
    store.cache_translation(&ok_res).unwrap();

    let hit = store
        .get_cached_translation("ephemeral", "en", "vi")
        .unwrap()
        .expect("cache hit");
    assert!(hit.from_cache);
    assert_eq!(hit.translated_text, "phù du");
    assert_eq!(hit.dictionary.as_ref().unwrap().phonetic, "/ɪˈfɛm.ə.rəl/");

    // "auto" source lookup falls back to stored concrete source lang
    let auto_hit = store
        .get_cached_translation("ephemeral", "auto", "vi")
        .unwrap()
        .expect("auto cache hit");
    assert!(auto_hit.from_cache);
    assert_eq!(auto_hit.translated_text, "phù du");

    // Upsert overwrites existing entry
    let updated = sample_result("ephemeral", "ngắn ngủi, phù du");
    store.cache_translation(&updated).unwrap();
    let hit2 = store
        .get_cached_translation("ephemeral", "en", "vi")
        .unwrap()
        .unwrap();
    assert_eq!(hit2.translated_text, "ngắn ngủi, phù du");
}

#[test]
fn test_history_store_file_wal_persistence_and_exports() {
    let dir = TempDir::new().unwrap();
    let db_path = dir.path().join("sub").join("history.db");

    {
        let store = HistoryStore::new(Some(db_path.clone())).unwrap();
        let mut r1 = sample_result("Hello,\n\"world\"", "Xin chào,\tthế giới");
        r1.transliteration = "/həˈloʊ/".to_string();
        let item1 = store.add(&r1).unwrap();
        store.toggle_favorite(item1.id.unwrap()).unwrap();

        let r2 = sample_result("Book", "Quyển sách");
        store.add(&r2).unwrap();
    }

    // Reopen and verify persistence
    let store = HistoryStore::new(Some(db_path)).unwrap();
    assert_eq!(store.list_items("", false, 0).unwrap().len(), 2);

    // Export CSV (all)
    let csv_path = dir.path().join("exports").join("history.csv");
    let csv_count = store.export_csv(&csv_path, false).unwrap();
    assert_eq!(csv_count, 2);
    let mut rdr = csv::Reader::from_path(&csv_path).unwrap();
    let headers: Vec<String> = rdr.headers().unwrap().iter().map(str::to_string).collect();
    assert_eq!(
        headers,
        vec![
            "id",
            "source_text",
            "translated_text",
            "source_lang",
            "target_lang",
            "engine",
            "phonetic",
            "favorite",
            "created_at"
        ]
    );
    let records: Vec<csv::StringRecord> = rdr.records().map(Result::unwrap).collect();
    assert_eq!(records.len(), 2);
    assert_eq!(&records[0][1], "Book");
    assert_eq!(&records[1][1], "Hello,\n\"world\"");
    assert_eq!(&records[1][7], "1");

    // Export Anki TSV (favorites only)
    let tsv_path = dir.path().join("exports").join("anki.tsv");
    let tsv_count = store.export_anki_tsv(&tsv_path, true).unwrap();
    assert_eq!(tsv_count, 1);
    let tsv_text = fs::read_to_string(&tsv_path).unwrap();
    let lines: Vec<&str> = tsv_text.lines().collect();
    assert_eq!(lines.len(), 1);
    let cols: Vec<&str> = lines[0].split('\t').collect();
    assert_eq!(cols.len(), 3);
    assert_eq!(cols[0], "Hello,<br>\"world\"");
    assert_eq!(cols[1], "Xin chào, thế giới<br>/həˈloʊ/");
    assert_eq!(cols[2], "pili en-vi favorite");
}

#[test]
fn test_history_store_multithreaded_access() {
    let store = Arc::new(HistoryStore::in_memory().unwrap());
    let mut handles = Vec::new();
    for t in 0..4 {
        let s = Arc::clone(&store);
        handles.push(thread::spawn(move || {
            for i in 0..15 {
                let res = sample_result(&format!("src-{t}-{i}"), &format!("dst-{t}-{i}"));
                s.add(&res).unwrap();
                s.cache_translation(&res).unwrap();
                let cached = s
                    .get_cached_translation(&format!("src-{t}-{i}"), "en", "vi")
                    .unwrap();
                assert!(cached.is_some());
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    assert_eq!(store.list_items("", false, 0).unwrap().len(), 60);
}

// ============================================================================
// smart_text tests
// ============================================================================

#[test]
fn test_clean_ocr_text() {
    // Hyphenated wrap + curly quotes + NBSP + intentional short line breaks preserved!
    let raw = "\u{FEFF}This is a transla-\ntion\u{00A0}of “smart”\nSecond line stays separate.\n\n- First item\n- Second item";
    let cleaned = clean_ocr_text(raw);
    assert_eq!(
        cleaned,
        "This is a translation of \"smart\"\nSecond line stays separate.\n\n- First item\n- Second item"
    );

    // Multi-line chat / notes / labels must NOT glue together!
    let multiline_chat = "Hello there!\nHow are you today?\nSee you tomorrow";
    assert_eq!(
        clean_ocr_text(multiline_chat),
        "Hello there!\nHow are you today?\nSee you tomorrow"
    );

    // Vietnamese casual lowercase multi-line text must preserve line breaks!
    let vi_lines = "hôm nay trời đẹp\nđi uống cafe không\nhẹn gặp lại nhé";
    assert_eq!(
        clean_ocr_text(vi_lines),
        "hôm nay trời đẹp\nđi uống cafe không\nhẹn gặp lại nhé"
    );

    // Genuine long mid-sentence prose column wrap (>= 52 chars, no terminal punct, lowercase next) unwraps cleanly
    let wrapped_prose = "This is a genuinely long prose paragraph line that clearly wraps\nonto the next line mid-sentence.";
    assert_eq!(
        clean_ocr_text(wrapped_prose),
        "This is a genuinely long prose paragraph line that clearly wraps onto the next line mid-sentence."
    );

    // Code block preserves indentation and line breaks
    let code = "def greet(name):\n    return f'Hello {name}'\n";
    assert_eq!(
        clean_ocr_text(code),
        "def greet(name):\n    return f'Hello {name}'"
    );
}

#[test]
fn test_detect_language_and_resolve_target() {
    assert_eq!(detect_language(""), "auto");
    assert_eq!(detect_language("   12345 !@# "), "auto");
    assert_eq!(detect_language("Xin chào, tiếng Việt tuyệt vời!"), "vi");
    // NFD decomposed Vietnamese ("tiếng Việt")
    assert_eq!(detect_language("tie\u{0302}\u{0301}ng Vie\u{0323}\u{0302}t"), "vi");
    assert_eq!(detect_language("xin chào"), "vi");
    assert_eq!(detect_language("khong duoc roi"), "vi");
    assert_eq!(detect_language("Hello world, how are you?"), "en");
    assert_eq!(detect_language("こんにちは世界"), "ja");
    assert_eq!(detect_language("안녕하세요 반갑습니다"), "ko");
    assert_eq!(detect_language("你好世界"), "zh");
    assert_eq!(detect_language("Привет мир"), "ru");

    let cfg = AppConfig::default();
    assert_eq!(
        resolve_target_lang("Hello world", &cfg, None),
        ("en".to_string(), "vi".to_string())
    );
    assert_eq!(
        resolve_target_lang("Xin chào bạn", &cfg, None),
        ("vi".to_string(), "en".to_string())
    );
    assert_eq!(
        resolve_target_lang("こんにちは", &cfg, None),
        ("ja".to_string(), "vi".to_string())
    );
    assert_eq!(
        resolve_target_lang("Hello world", &cfg, Some("fr")),
        ("en".to_string(), "fr".to_string())
    );
    assert_eq!(
        resolve_target_lang("Hello world", &cfg, Some("auto")),
        ("en".to_string(), "vi".to_string())
    );

    let uni_cfg = AppConfig {
        auto_bidirectional: false,
        ..AppConfig::default()
    };
    assert_eq!(
        resolve_target_lang("Xin chào bạn", &uni_cfg, None),
        ("vi".to_string(), "vi".to_string())
    );
}

#[test]
fn test_is_code_like_single_word_and_lookup_normalization() {
    // Code detection
    assert!(is_code_like("pub fn main() { println!(\"hi\"); }"));
    assert!(is_code_like("def foo(x):\n    return x + 1"));
    assert!(is_code_like(r#"{"name": "pili", "fps": 60}"#));
    assert!(is_code_like("SELECT id, name FROM users WHERE active = 1"));
    assert!(is_code_like("cargo test --all-targets"));
    assert!(is_code_like("Traceback (most recent call last):\n  File \"a.py\", line 1"));
    assert!(!is_code_like("Xin chào, hôm nay trời rất đẹp!"));
    assert!(!is_code_like("Please translate this friendly sentence for me."));

    // normalize_for_lookup
    assert_eq!(normalize_for_lookup("  “Serendipity!”  "), "serendipity");
    assert_eq!(normalize_for_lookup("  Xin   Chào! "), "xin chào");

    // is_single_word
    assert!(is_single_word("Serendipity"));
    assert!(is_single_word("don't"));
    assert!(is_single_word("well-known"));
    assert!(is_single_word("“Chào!”"));
    assert!(!is_single_word(""));
    assert!(!is_single_word("hello world"));
    assert!(!is_single_word("https://example.com"));
    assert!(!is_single_word("snake_case"));
    assert!(!is_single_word("12345"));
    assert!(!is_single_word("a".repeat(46).as_str()));
}

// ============================================================================
// Embedded Vietnamese Font Verification
// ============================================================================

#[test]
fn test_bundled_noto_sans_font_covers_vietnamese_and_ipa() {
    for filename in [
        "NotoSans-Regular.ttf",
        "NotoSans-Bold.ttf",
        "NotoSans-Italic.ttf",
    ] {
        let font_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/fonts")
            .join(filename);
        assert!(
            font_path.exists(),
            "Expected bundled font at {}",
            font_path.display()
        );

        let bytes = fs::read(&font_path).unwrap();
        assert!(
            bytes.len() < 750_000,
            "Bundled font {filename} should stay compact (<750KB), got {} bytes",
            bytes.len()
        );

        let font = FontRef::try_from_slice(&bytes).expect("valid TTF font");
        for ch in [
            'ă', 'â', 'đ', 'ê', 'ô', 'ơ', 'ư', 'ắ', 'ằ', 'ẳ', 'ẵ', 'ặ', 'ệ', 'ự', 'ở', 'Đ', 'Ư',
            'Ơ', 'ə', 'ʃ', 'ŋ', 'ˈ',
        ] {
            let gid = font.glyph_id(ch);
            assert_ne!(
                gid.0, 0,
                "{filename} is missing glyph for U+{:04X} ('{}')",
                ch as u32, ch
            );
        }
    }
}
