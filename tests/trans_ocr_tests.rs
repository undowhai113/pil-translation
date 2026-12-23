//! Comprehensive unit, real-OCR, TTS, and live-network tests for Pili
//! translation engines, OCR preprocessing/recognition, and TTS playback.

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ab_glyph::{FontRef, PxScale};
use async_trait::async_trait;
use image::{DynamicImage, Rgb, RgbImage};
use imageproc::drawing::draw_text_mut;

use pili_translator::models::{
    AppConfig, DictionaryEntry, DictionaryMeaning, TranslationRequest, TranslationResult,
    DEFAULT_AZURE_ENDPOINT,
};
use pili_translator::ocr::preprocess::{
    compute_image_hash, images_changed, preprocess_for_ocr, PreprocessMeta,
};
use pili_translator::ocr::tesseract::{parse_tesseract_tsv, resolve_tesseract_langs};
use pili_translator::ocr::OcrManager;
use pili_translator::storage::HistoryStore;
use pili_translator::translators::azure::{
    build_dictionary_url, build_request_body, build_translate_url, extract_azure_error_message,
    parse_dictionary_response, parse_translate_response, AzureTranslator,
};
use pili_translator::translators::dictionary_free::{
    parse_dictionary_api_response, FreeDictionaryClient,
};
use pili_translator::translators::google_free::{parse_google_response, GoogleFreeTranslator};
use pili_translator::translators::lingva_free::parse_lingva_response;
use pili_translator::translators::mymemory_free::parse_mymemory_response;
use pili_translator::translators::ollama_local::OllamaLocalTranslator;
use pili_translator::translators::{
    merge_dictionary_entries, split_text_chunks, TranslationManager, TranslatorBackend,
};
use pili_translator::tts::TtsEngine;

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

struct MockBackend {
    name: &'static str,
    available: AtomicBool,
    fail: AtomicBool,
    calls: AtomicUsize,
    prefix: String,
}

impl MockBackend {
    fn new(name: &'static str, available: bool, fail: bool, prefix: &str) -> Arc<Self> {
        Arc::new(Self {
            name,
            available: AtomicBool::new(available),
            fail: AtomicBool::new(fail),
            calls: AtomicUsize::new(0),
            prefix: prefix.to_string(),
        })
    }

    fn call_count(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl TranslatorBackend for MockBackend {
    fn name(&self) -> &'static str {
        self.name
    }

    fn is_available(&self) -> bool {
        self.available.load(Ordering::SeqCst)
    }

    async fn translate(
        &self,
        text: &str,
        source_lang: &str,
        target_lang: &str,
    ) -> Result<TranslationResult, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            return Err(format!("simulated failure from {}", self.name));
        }
        Ok(TranslationResult {
            source_text: text.to_string(),
            translated_text: format!("{}:{text}", self.prefix),
            source_lang: if source_lang == "auto" {
                "en".to_string()
            } else {
                source_lang.to_string()
            },
            target_lang: target_lang.to_string(),
            engine: self.name.to_string(),
            ..TranslationResult::default()
        })
    }
}

fn render_text_image(
    width: u32,
    height: u32,
    bg: Rgb<u8>,
    fg: Rgb<u8>,
    lines: &[&str],
    font_size: f32,
) -> DynamicImage {
    let font_path = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/NotoSans-Regular.ttf");
    let bytes = fs::read(&font_path).expect("bundled NotoSans-Regular.ttf should exist");
    let font = FontRef::try_from_slice(&bytes).expect("valid bundled font");

    let mut img = RgbImage::from_pixel(width, height, bg);
    let scale = PxScale::from(font_size);
    let line_step = (font_size * 1.35) as i32;
    let start_y = 26;

    for (idx, line) in lines.iter().enumerate() {
        draw_text_mut(
            &mut img,
            fg,
            24,
            start_y + (idx as i32) * line_step,
            scale,
            &font,
            line,
        );
    }

    DynamicImage::ImageRgb8(img)
}

// ============================================================================
// Azure Translator v3 JSON, URL, Env Fallback & Bilingual Dictionary Tests
// ============================================================================

#[test]
fn test_azure_v3_url_request_and_response_parsing() {
    let url_auto = build_translate_url("https://api.cognitive.microsofttranslator.com/", "auto", "vi");
    assert_eq!(
        url_auto,
        "https://api.cognitive.microsofttranslator.com/translate?api-version=3.0&to=vi"
    );

    let url_explicit = build_translate_url("", "en", "zh-cn");
    assert_eq!(
        url_explicit,
        format!("{DEFAULT_AZURE_ENDPOINT}/translate?api-version=3.0&from=en&to=zh-Hans")
    );

    let dict_url = build_dictionary_url(DEFAULT_AZURE_ENDPOINT, "en", "vi");
    assert_eq!(
        dict_url,
        format!("{DEFAULT_AZURE_ENDPOINT}/dictionary/lookup?api-version=3.0&from=en&to=vi")
    );

    let req_body = build_request_body(&["Hello", "World"]);
    assert_eq!(
        req_body,
        serde_json::json!([{"Text": "Hello"}, {"Text": "World"}])
    );

    // Response with NFD Vietnamese diacritics should be normalized to NFC.
    let raw_ok = r#"[
        {
            "detectedLanguage": {"language": "en", "score": 1.0},
            "translations": [
                {
                    "text": "Xin cha\u0300o the\u0302\u0301 gio\u031b\u0301i",
                    "to": "vi",
                    "transliteration": {"text": "Sin chao", "script": "Latn"}
                }
            ]
        }
    ]"#;
    let parsed = parse_translate_response(raw_ok, "Hello world", "auto", "vi").unwrap();
    assert_eq!(parsed.engine, "azure_translator");
    assert_eq!(parsed.source_lang, "en");
    assert_eq!(parsed.target_lang, "vi");
    assert_eq!(parsed.translated_text, "Xin chào thế giới");
    assert_eq!(parsed.transliteration, "Sin chao");

    // Error JSON parsing.
    let raw_err = r#"{"error":{"code":401000,"message":"The request is not authorized because credentials are missing or invalid."}}"#;
    assert!(extract_azure_error_message(raw_err).contains("401000"));
    assert!(parse_translate_response(raw_err, "Hello", "en", "vi").is_err());
}

#[test]
fn test_azure_bilingual_dictionary_parsing_and_merge() {
    let azure_dict_json = r#"[
        {
            "normalizedSource": "fly",
            "displaySource": "fly",
            "translations": [
                {
                    "normalizedTarget": "bay",
                    "displayTarget": "bay",
                    "posTag": "VERB",
                    "confidence": 0.65,
                    "backTranslations": [
                        {"normalizedText": "fly", "displayText": "fly"},
                        {"normalizedText": "soar", "displayText": "soar"}
                    ]
                },
                {
                    "normalizedTarget": "con ruồi",
                    "displayTarget": "con ruồi",
                    "posTag": "NOUN",
                    "confidence": 0.35,
                    "backTranslations": [
                        {"normalizedText": "housefly", "displayText": "housefly"}
                    ]
                }
            ]
        }
    ]"#;

    let azure_entry = parse_dictionary_response(azure_dict_json, "fly").expect("azure dict entry");
    assert_eq!(azure_entry.word, "fly");
    assert_eq!(azure_entry.meanings.len(), 2);
    assert!(azure_entry
        .meanings
        .iter()
        .any(|m| m.part_of_speech == "verb" && m.definitions.contains(&"bay".to_string())));
    assert!(azure_entry
        .meanings
        .iter()
        .any(|m| m.part_of_speech == "noun" && m.definitions.contains(&"con ruồi".to_string())));

    // Merge with FreeDictionary entry (preserving IPA + audio + combining POS meanings).
    let free_entry = DictionaryEntry {
        word: "fly".to_string(),
        phonetic: "/flaɪ/".to_string(),
        audio_url: "https://api.dictionaryapi.dev/media/pronunciations/en/fly-us.mp3".to_string(),
        meanings: vec![DictionaryMeaning {
            part_of_speech: "verb".to_string(),
            definitions: vec!["To travel through the air.".to_string()],
            examples: vec!["Birds fly south in winter.".to_string()],
            synonyms: vec!["glide".to_string()],
        }],
    };

    let merged = merge_dictionary_entries(Some(free_entry), Some(azure_entry)).unwrap();
    assert_eq!(merged.phonetic, "/flaɪ/");
    assert!(merged.audio_url.ends_with("fly-us.mp3"));
    assert_eq!(merged.meanings.len(), 2);
    let verb = merged
        .meanings
        .iter()
        .find(|m| m.part_of_speech == "verb")
        .unwrap();
    assert!(verb.definitions.contains(&"To travel through the air.".to_string()));
    assert!(verb.definitions.contains(&"bay".to_string()));
    assert!(verb.synonyms.contains(&"soar".to_string()));
}

#[test]
fn test_azure_env_fallback_and_availability() {
    let _lock = ENV_MUTEX.lock().unwrap();
    let env = EnvGuard::new(&[
        "AZURE_TRANSLATOR_KEY",
        "AZURE_TRANSLATOR_REGION",
        "AZURE_TRANSLATOR_ENDPOINT",
    ]);

    let cfg = AppConfig::default();
    let azure = AzureTranslator::new(cfg.clone());
    assert!(!azure.is_available());

    let mgr = TranslationManager::new(cfg, None);
    let engines_without_key = mgr.available_engines();
    assert!(!engines_without_key.contains(&"azure_translator".to_string()));
    assert_eq!(engines_without_key[0], "google_free");

    // Set env vars -> Azure becomes immediately available and prioritized first!
    env.set("AZURE_TRANSLATOR_KEY", "test-f0-env-key");
    env.set("AZURE_TRANSLATOR_REGION", "eastasia");
    env.set(
        "AZURE_TRANSLATOR_ENDPOINT",
        "https://env-custom.translator.local",
    );

    assert!(azure.is_available());
    let (k, r, e) = azure.effective_credentials();
    assert_eq!(k, "test-f0-env-key");
    assert_eq!(r, "eastasia");
    assert_eq!(e, "https://env-custom.translator.local");

    // Settings test_connection resolves blank/default inputs through env fallbacks too!
    let (tk, tr, te) = AzureTranslator::resolve_test_credentials("", "southeastasia", "");
    assert_eq!(tk, "test-f0-env-key");
    assert_eq!(tr, "eastasia");
    assert_eq!(te, "https://env-custom.translator.local");

    let engines_with_env = mgr.available_engines();
    assert_eq!(engines_with_env[0], "azure_translator");

    // Global resource with explicit key and blank region + no env region preserves empty region.
    drop(env);
    let _env_clean = EnvGuard::new(&[
        "AZURE_TRANSLATOR_KEY",
        "AZURE_TRANSLATOR_REGION",
        "AZURE_TRANSLATOR_ENDPOINT",
    ]);
    let (gk, gr, ge) = AzureTranslator::resolve_test_credentials("global-key", "", "");
    assert_eq!(gk, "global-key");
    assert_eq!(gr, "");
    assert_eq!(ge, DEFAULT_AZURE_ENDPOINT);

    // Region header must be omitted for empty or "global" regions per Azure v3 Global docs.
    assert!(!pili_translator::translators::azure::should_send_region_header(""));
    assert!(!pili_translator::translators::azure::should_send_region_header("   "));
    assert!(!pili_translator::translators::azure::should_send_region_header("global"));
    assert!(!pili_translator::translators::azure::should_send_region_header("Global"));
    assert!(pili_translator::translators::azure::should_send_region_header("southeastasia"));

    // Updating config directly also activates Azure with explicit credentials.
    let updated_cfg = AppConfig {
        azure_translator_key: "explicit-key".to_string(),
        azure_translator_region: "southeastasia".to_string(),
        ..AppConfig::default()
    };
    mgr.update_config(updated_cfg);
    assert_eq!(mgr.available_engines()[0], "azure_translator");
}

#[tokio::test]
async fn test_direct_backends_reject_whitespace_input() {
    let azure = AzureTranslator::new(AppConfig {
        azure_translator_key: "dummy-key".to_string(),
        ..AppConfig::default()
    });
    assert!(azure.translate("   \n\t ", "en", "vi").await.is_err());

    let google = GoogleFreeTranslator::new();
    assert!(google.translate("   ", "en", "vi").await.is_err());

    let lingva = pili_translator::translators::LingvaFreeTranslator::new();
    assert!(lingva.translate("   ", "en", "vi").await.is_err());

    let mymemory = pili_translator::translators::MyMemoryFreeTranslator::new();
    assert!(mymemory.translate("   ", "en", "vi").await.is_err());

    let ollama = OllamaLocalTranslator::new(AppConfig {
        ollama_enabled: true,
        ..AppConfig::default()
    });
    assert!(ollama.translate("   ", "en", "vi").await.is_err());
}

// ============================================================================
// Free Translators Parsing, Chunking & Dictionary Parsing Tests
// ============================================================================

#[test]
fn test_google_lingva_mymemory_and_dictionary_parsers() {
    // Google GTX response with NFD Vietnamese, transliteration, detected lang & alternatives.
    let google_json = r#"[
        [
            ["Xin cha\u0300o ", "Hello ", null, null, 10],
            ["ba\u0323n", "friend", null, null, 10],
            [null, null, "Sin chao ban", "Hello friend"]
        ],
        [
            ["interjection", ["chào", "xin chào", "a lô"]]
        ],
        "en"
    ]"#;
    let g_res = parse_google_response(google_json, "Hello friend", "auto", "vi").unwrap();
    assert_eq!(g_res.translated_text, "Xin chào bạn");
    assert_eq!(g_res.source_lang, "en");
    assert_eq!(g_res.transliteration, "Sin chao ban");
    assert!(g_res.alternatives.contains(&"chào".to_string()));

    // Google clients5 fallback parser (both explicit and auto-detected JSON shapes + NFC).
    let c5_explicit = pili_translator::translators::google_free::parse_google_clients5_response(
        r#"["Cha\u0300o buo\u0302\u0309i sa\u0301ng"]"#,
        "Good morning",
        "en",
        "vi",
    )
    .unwrap();
    assert_eq!(c5_explicit.translated_text, "Chào buổi sáng");
    assert_eq!(c5_explicit.source_lang, "en");

    let c5_auto = pili_translator::translators::google_free::parse_google_clients5_response(
        r#"[["Good morning","vi"]]"#,
        "Chào buổi sáng",
        "auto",
        "en",
    )
    .unwrap();
    assert_eq!(c5_auto.translated_text, "Good morning");
    assert_eq!(c5_auto.source_lang, "vi");

    // Chunking > 1800 chars preserves UTF-8 Vietnamese boundaries safely.
    let long_vi = "Tiếng Việt rất giàu đẹp và phong phú. ".repeat(70);
    assert!(long_vi.chars().count() > 2000);
    let chunks = split_text_chunks(&long_vi, 1800);
    assert!(chunks.len() >= 2);
    for c in &chunks {
        assert!(c.chars().count() <= 1800);
    }

    // Lingva parser
    let (l_tr, l_det) =
        parse_lingva_response(r#"{"translation":"Xin chào","info":{"detectedSource":"en"}}"#)
            .unwrap();
    assert_eq!(l_tr, "Xin chào");
    assert_eq!(l_det.as_deref(), Some("en"));

    // MyMemory parser + warning rejection
    let (m_tr, m_alts) = parse_mymemory_response(
        r#"{"responseStatus":200,"responseData":{"translatedText":"Xin chào"},"matches":[{"translation":"Chào bạn"}]}"#,
    )
    .unwrap();
    assert_eq!(m_tr, "Xin chào");
    assert_eq!(m_alts, vec!["Chào bạn".to_string()]);

    let mm_warn = r#"{"responseStatus":200,"responseData":{"translatedText":"MYMEMORY WARNING: YOU USED ALL AVAILABLE FREE TRANSLATIONS"}}"#;
    assert!(parse_mymemory_response(mm_warn).is_err());

    // FreeDictionary parser
    let dict_json = r#"[{
        "word": "serendipity",
        "phonetic": "/ˌsɛrənˈdɪpɪti/",
        "phonetics": [{"text": "/ˌsɛrənˈdɪpɪti/", "audio": "//api.dictionaryapi.dev/media/pronunciations/en/serendipity-us.mp3"}],
        "meanings": [{
            "partOfSpeech": "noun",
            "definitions": [{
                "definition": "The occurrence of finding valuable things by chance.",
                "example": "A fortunate stroke of serendipity.",
                "synonyms": ["chance", "luck"]
            }],
            "synonyms": ["fortuity"]
        }]
    }]"#;
    let entry = parse_dictionary_api_response(dict_json, "serendipity").unwrap();
    assert_eq!(entry.word, "serendipity");
    assert_eq!(entry.phonetic, "/ˌsɛrənˈdɪpɪti/");
    assert!(entry.audio_url.starts_with("https://"));
    assert_eq!(entry.meanings[0].part_of_speech, "noun");
    assert!(entry.meanings[0].synonyms.contains(&"fortuity".to_string()));
}

// ============================================================================
// TranslationManager Fallback Chain, Prioritization, Cache Hit & Ollama Tests
// ============================================================================

#[tokio::test]
async fn test_manager_fallback_chain_and_azure_priority() {
    let azure_unavail = MockBackend::new("azure_translator", false, false, "az");
    let google_fail = MockBackend::new("google_free", true, true, "gg");
    let lingva_ok = MockBackend::new("lingva_free", true, false, "lv");

    let cfg = AppConfig::default();
    let mgr = TranslationManager::with_backends(
        cfg,
        None,
        vec![
            azure_unavail.clone(),
            google_fail.clone(),
            lingva_ok.clone(),
        ],
    );

    // Azure unavailable -> skipped with zero calls; google fails -> falls back to lingva!
    let res = mgr
        .translate(TranslationRequest {
            text: "Hello world".to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            preferred_engine: None,
            include_dictionary: false,
            clean_ocr: false,
        })
        .await;
    assert!(res.error.is_none());
    assert_eq!(res.engine, "lingva_free");
    assert_eq!(res.translated_text, "lv:Hello world");
    assert_eq!(azure_unavail.call_count(), 0);
    assert_eq!(google_fail.call_count(), 1);
    assert_eq!(lingva_ok.call_count(), 1);

    // Now mark Azure available -> it gets prioritized FIRST automatically!
    azure_unavail.available.store(true, Ordering::SeqCst);
    let res2 = mgr
        .translate(TranslationRequest {
            text: "Good morning".to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            preferred_engine: None,
            include_dictionary: false,
            clean_ocr: false,
        })
        .await;
    assert!(res2.error.is_none());
    assert_eq!(res2.engine, "azure_translator");
    assert_eq!(res2.translated_text, "az:Good morning");
    assert_eq!(azure_unavail.call_count(), 1);
}

#[tokio::test]
async fn test_manager_lru_and_sqlite_cache_hits() {
    let store = Arc::new(HistoryStore::in_memory().unwrap());
    let backend = MockBackend::new("google_free", true, false, "cached");
    let cfg = AppConfig::default();

    let mgr1 = TranslationManager::with_backends(cfg.clone(), Some(Arc::clone(&store)), vec![backend.clone()]);
    let first = mgr1
        .translate_text("Cache me please", "en", Some("vi"), None, false)
        .await;
    assert!(first.error.is_none());
    assert!(!first.from_cache);
    assert_eq!(backend.call_count(), 1);

    // Second call on same manager hits in-memory LRU cache -> zero extra backend calls!
    let second = mgr1
        .translate_text("Cache me please", "en", Some("vi"), None, false)
        .await;
    assert!(second.from_cache);
    assert_eq!(second.translated_text, first.translated_text);
    assert_eq!(backend.call_count(), 1);

    // Fresh manager sharing the same SQLite HistoryStore hits persistent SQLite cache!
    let backend2 = MockBackend::new("google_free", true, false, "should_not_run");
    let mgr2 = TranslationManager::with_backends(cfg, Some(store), vec![backend2.clone()]);
    let third = mgr2
        .translate_text("Cache me please", "auto", Some("vi"), None, false)
        .await;
    assert!(third.from_cache);
    assert_eq!(third.translated_text, first.translated_text);
    assert_eq!(backend2.call_count(), 0);
}

#[tokio::test]
async fn test_ollama_disabled_and_offline_handling() {
    // 1. Disabled by default -> unavailable and returns Err without network call.
    let disabled_cfg = AppConfig {
        ollama_enabled: false,
        ..AppConfig::default()
    };
    let ollama = OllamaLocalTranslator::new(disabled_cfg);
    assert!(!ollama.is_available());
    let err = ollama.translate("Hello", "en", "vi").await.unwrap_err();
    assert!(err.to_lowercase().contains("disabled"));

    // 2. Enabled but pointing at a closed localhost port -> fails fast cleanly without panicking.
    let offline_cfg = AppConfig {
        ollama_enabled: true,
        ollama_url: "http://127.0.0.1:1".to_string(),
        ollama_model: "qwen2.5:3b".to_string(),
        ..AppConfig::default()
    };
    ollama.update_config(offline_cfg);
    assert!(ollama.is_available());
    let offline_err = ollama.translate("Hello", "en", "vi").await.unwrap_err();
    assert!(!offline_err.is_empty());
}

// ============================================================================
// OCR Preprocessing, Image Hash, Frame Diff, TSV & Real OCR Tests
// ============================================================================

#[test]
fn test_preprocess_dark_mode_light_mode_upscale_and_box_mapping() {
    // Light-mode small crop (height = 50 < 120 -> Lanczos3 upscaled, NOT inverted).
    let light_img = DynamicImage::ImageRgb8(RgbImage::from_pixel(200, 50, Rgb([245, 245, 245])));
    let (light_pre, light_meta) = preprocess_for_ocr(&light_img);
    assert!(!light_meta.inverted);
    assert!(light_meta.mean_luminance > 200.0);
    assert!(light_meta.scale >= 2.0);
    assert!(light_pre.height() > light_img.height());

    // Dark-mode image (dark slate background #1E1E2E -> mean_luminance < 110 -> inverted to white bg!).
    let dark_img = DynamicImage::ImageRgb8(RgbImage::from_pixel(320, 160, Rgb([30, 30, 46])));
    let (dark_pre, dark_meta) = preprocess_for_ocr(&dark_img);
    assert!(dark_meta.inverted);
    assert!(dark_meta.mean_luminance < 110.0);
    assert!((dark_meta.scale - 1.0).abs() < 0.01);
    // Center pixel of inverted dark background must now be bright (> 200).
    let center_luma = dark_pre.to_luma8().get_pixel(dark_pre.width() / 2, dark_pre.height() / 2)[0];
    assert!(center_luma > 200);

    // Exact box coordinate back-mapping round-trip.
    let meta = PreprocessMeta {
        orig_width: 200,
        orig_height: 80,
        scale: 2.0,
        pad_x: 16,
        pad_y: 16,
        inverted: false,
        mean_luminance: 240.0,
    };
    let (ox, oy, ow, oh) = meta.map_box_to_original(56, 36, 100, 40);
    assert_eq!((ox, oy, ow, oh), (20, 10, 50, 20));
}

#[test]
fn test_image_hash_and_images_changed_detection() {
    let img_a = render_text_image(
        360,
        100,
        Rgb([255, 255, 255]),
        Rgb([15, 15, 15]),
        &["Subtitle line one"],
        36.0,
    );
    let img_a_clone = img_a.clone();
    let img_b = render_text_image(
        360,
        100,
        Rgb([255, 255, 255]),
        Rgb([15, 15, 15]),
        &["Completely different text"],
        36.0,
    );
    let img_small = DynamicImage::ImageRgb8(RgbImage::from_pixel(120, 40, Rgb([255, 255, 255])));

    let h1 = compute_image_hash(&img_a);
    let h2 = compute_image_hash(&img_a_clone);
    let h3 = compute_image_hash(&img_b);
    assert_eq!(h1.len(), 32);
    assert_eq!(h1, h2);
    assert_ne!(h1, h3);

    assert!(!images_changed(&img_a, &img_a_clone, 0.02));
    assert!(images_changed(&img_a, &img_b, 0.02));
    assert!(images_changed(&img_a, &img_small, 0.02));
}

#[test]
fn test_tesseract_tsv_parser_and_lang_intersection() {
    let installed = vec!["eng".to_string(), "osd".to_string(), "vie".to_string()];
    assert_eq!(
        resolve_tesseract_langs(&["en".into(), "vi".into(), "ja".into()], &installed),
        "vie+eng"
    );
    assert_eq!(
        resolve_tesseract_langs(&["ja".into()], &installed),
        "eng"
    );

    let tsv = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
1\t1\t0\t0\t0\t0\t0\t0\t200\t100\t-1\t
5\t1\t1\t1\t1\t1\t36\t36\t80\t30\t96.5\tHello
5\t1\t1\t1\t1\t2\t126\t36\t90\t30\t94.0\tWorld
5\t1\t1\t2\t1\t1\t36\t86\t100\t30\t91.5\tRust
";
    let meta = PreprocessMeta {
        orig_width: 200,
        orig_height: 100,
        scale: 2.0,
        pad_x: 16,
        pad_y: 16,
        inverted: false,
        mean_luminance: 250.0,
    };
    let (text, boxes, avg_conf) = parse_tesseract_tsv(tsv, &meta);
    assert_eq!(text, "Hello World\n\nRust");
    assert_eq!(boxes.len(), 3);
    assert_eq!((boxes[0].x, boxes[0].y, boxes[0].width, boxes[0].height), (10, 10, 40, 15));
    assert!(avg_conf > 0.90);
}

#[test]
fn test_real_ocr_light_mode_and_dark_mode_images() {
    let cfg = AppConfig {
        ocr_langs: vec!["en".to_string(), "vi".to_string()],
        ..AppConfig::default()
    };
    let ocr = OcrManager::new(cfg);
    let engines = ocr.available_engines();
    assert!(
        !engines.is_empty(),
        "Expected at least one OCR engine (Tesseract or Windows OCR) to be available"
    );

    // 1. Light-mode English text image (dark text on white background).
    let light_en = render_text_image(
        520,
        110,
        Rgb([255, 255, 255]),
        Rgb([12, 12, 12]),
        &["Hello Pili Translator"],
        46.0,
    );
    let res_light = ocr.recognize(&light_en);
    assert!(res_light.error.is_none(), "OCR error: {:?}", res_light.error);
    assert!(!res_light.image_hash.is_empty());
    assert!(!res_light.boxes.is_empty());
    let light_lower = res_light.text.to_lowercase();
    assert!(
        light_lower.contains("hello") && light_lower.contains("translator"),
        "Expected light-mode OCR to extract 'Hello ... Translator', got: {:?}",
        res_light.text
    );
    for b in &res_light.boxes {
        assert!(b.x >= 0 && (b.x as u32) < light_en.width());
        assert!(b.y >= 0 && (b.y as u32) < light_en.height());
    }

    // 2. Dark-mode English text image (crisp light text on dark #1E1E2E Catppuccin background).
    let dark_en = render_text_image(
        520,
        110,
        Rgb([30, 30, 46]),
        Rgb([240, 244, 252]),
        &["Dark Mode Screen OCR"],
        46.0,
    );
    let res_dark = ocr.recognize(&dark_en);
    assert!(res_dark.error.is_none(), "OCR error: {:?}", res_dark.error);
    let dark_lower = res_dark.text.to_lowercase();
    assert!(
        dark_lower.contains("dark") && dark_lower.contains("mode") && dark_lower.contains("ocr"),
        "Expected dark-mode OCR to extract 'Dark Mode ... OCR', got: {:?}",
        res_dark.text
    );

    // 3. Vietnamese diacritics image (verifies NFC Vietnamese OCR output).
    // On hosts without a Vietnamese OCR pack (e.g., Windows CI with only `en-US` WinRT OCR),
    // always assert clean extraction of `"xin"` and enforce diacritics whenever a `vi`/`vie`
    // recognizer pack is installed for the active engine.
    let vi_img = render_text_image(
        560,
        115,
        Rgb([255, 255, 255]),
        Rgb([10, 10, 10]),
        &["Xin chào tiếng Việt"],
        48.0,
    );
    let res_vi = ocr.recognize(&vi_img);
    assert!(res_vi.error.is_none(), "OCR error: {:?}", res_vi.error);
    let vi_lower = res_vi.text.to_lowercase();
    assert!(
        vi_lower.contains("xin"),
        "Expected Vietnamese OCR image to extract at least 'xin', got: {:?}",
        res_vi.text
    );

    let has_vi_pack = match res_vi.engine.as_str() {
        "tesseract" => pili_translator::ocr::TesseractOcr::new()
            .installed_languages()
            .iter()
            .any(|l| l == "vie"),
        "windows_ocr" => pili_translator::ocr::WindowsOcr::new()
            .available_languages()
            .iter()
            .any(|l| l.to_ascii_lowercase().starts_with("vi")),
        _ => false,
    };
    if has_vi_pack {
        assert!(
            vi_lower.contains("chào") || vi_lower.contains("việt"),
            "Expected Vietnamese OCR with installed VI pack to extract diacritics, got: {:?}",
            res_vi.text
        );
    }
}

// ============================================================================
// TTS Headless Safety & Windows WPF Script Audit Tests
// ============================================================================

#[test]
fn test_tts_headless_safety_and_windows_wpf_has_timespan_order() {
    // Verify Windows WPF script checks NaturalDuration.HasTimeSpan strictly BEFORE reading .TimeSpan!
    let wpf = TtsEngine::windows_wpf_script();
    let has_idx = wpf
        .find("NaturalDuration.HasTimeSpan")
        .expect("WPF script must check NaturalDuration.HasTimeSpan");
    let ts_idx = wpf
        .find("NaturalDuration.TimeSpan")
        .expect("WPF script reads NaturalDuration.TimeSpan after checking HasTimeSpan");
    assert!(
        has_idx < ts_idx,
        "HasTimeSpan check (at {has_idx}) MUST precede .TimeSpan read (at {ts_idx})"
    );
    assert!(TtsEngine::windows_sapi_script().contains("SpeechSynthesizer"));

    // Disabled TTS must safely no-op without panicking in headless CI.
    let disabled_cfg = AppConfig {
        tts_enabled: false,
        ..AppConfig::default()
    };
    let tts = TtsEngine::new(disabled_cfg);
    tts.speak("Hello world", "en", "");
    tts.stop();

    // Re-enable and call speak/stop rapidly to ensure non-blocking thread safety.
    tts.update_config(AppConfig::default());
    let _ = tts.is_available();
    tts.speak("", "en", "");
    tts.stop();
}

// ============================================================================
// Live Network Integration Tests (gracefully skipping only on network timeout)
// ============================================================================

#[tokio::test]
async fn test_live_google_free_and_dictionary_api() {
    let google = GoogleFreeTranslator::new();
    match google.translate("Good morning", "en", "vi").await {
        Ok(res) => {
            assert_eq!(res.engine, "google_free");
            assert!(!res.translated_text.trim().is_empty());
            assert_ne!(res.translated_text.to_lowercase(), "good morning");
        }
        Err(err) if is_transient_network_error(&err) => {
            eprintln!("[skip] Live GoogleFreeTranslator test skipped due to network: {err}");
            return;
        }
        Err(err) => panic!("Unexpected GoogleFreeTranslator error: {err}"),
    }

    // Auto-bidirectional Vietnamese -> English via TranslationManager.
    let cfg = AppConfig::default();
    let mgr = TranslationManager::new(cfg, None);
    let vi_to_en = mgr
        .translate_text("Xin chào buổi sáng", "auto", None, Some("google_free"), false)
        .await;
    if let Some(err) = &vi_to_en.error {
        if is_transient_network_error(err) {
            eprintln!("[skip] Live VI->EN test skipped due to network: {err}");
            return;
        }
        panic!("Unexpected VI->EN translation error: {err}");
    }
    assert_eq!(vi_to_en.target_lang, "en");
    assert!(
        vi_to_en.translated_text.to_lowercase().contains("morning")
            || vi_to_en.translated_text.to_lowercase().contains("hello"),
        "Expected English translation for 'Xin chào buổi sáng', got: {:?}",
        vi_to_en.translated_text
    );

    // Live FreeDictionaryClient lookup ("serendipity").
    let dict = FreeDictionaryClient::new();
    if let Some(entry) = dict.lookup("serendipity").await {
        assert_eq!(entry.word.to_lowercase(), "serendipity");
        assert!(!entry.meanings.is_empty());
        // Second call hits in-memory LRU cache instantly.
        let cached = dict.lookup("serendipity").await.expect("cached dict entry");
        assert_eq!(cached.word, entry.word);
    } else {
        eprintln!("[skip] Live FreeDictionaryClient returned None (network unreachable/rate-limited)");
    }
}

fn is_transient_network_error(err: &str) -> bool {
    let lower = err.to_lowercase();
    lower.contains("timeout")
        || lower.contains("timed out")
        || lower.contains("dns")
        || lower.contains("connect")
        || lower.contains("network")
        || lower.contains("error sending request")
        || lower.contains("429")
        || lower.contains("too many requests")
}
