//! End-to-end integration tests for Pili (`pili-translator`):
//! - Synthetic image OCR -> TranslationManager -> HistoryStore -> ResultBubbleState
//! - Async PiliApp::translate_image_async pipeline through tokio workers
//! - DoubleCopyDetector 450ms timing window, cooldown & sequence tracking
//! - LiveBox `images_changed` deduplication (`should_process_live_frame`)
//! - SettingsAction::Save live config propagation & Azure Free F0 prioritization
//! - Multi-monitor negative-coordinate compositing & HiDPI crop clamping
//! - Compiled binary execution with `--smoke-test --no-hotkeys`

use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use ab_glyph::{FontRef, PxScale};
use async_trait::async_trait;
use image::{DynamicImage, Rgb, RgbImage, Rgba, RgbaImage};
use imageproc::drawing::draw_text_mut;
use tempfile::TempDir;

use pili_translator::app::{normalize_engine_priority, should_process_live_frame, PiliApp};
use pili_translator::config::ConfigManager;
use pili_translator::models::{AppConfig, ScreenRect, TranslationResult};
use pili_translator::ocr::OcrManager;
use pili_translator::platform::capture::{composite_monitors, crop_from_virtual, MonitorSnapshot};
use pili_translator::platform::hotkeys::DoubleCopyDetector;
use pili_translator::storage::HistoryStore;
use pili_translator::translators::{TranslationManager, TranslatorBackend};
use pili_translator::tts::TtsEngine;
use pili_translator::ui::{BubbleMode, ResultBubbleState, SettingsAction, ThemePalette};

const BUNDLED_FONT: &[u8] = include_bytes!("../assets/fonts/NotoSans-Regular.ttf");

struct DeterministicMockBackend;

#[async_trait]
impl TranslatorBackend for DeterministicMockBackend {
    fn name(&self) -> &'static str {
        "mock_free"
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
        Ok(TranslationResult {
            source_text: text.to_string(),
            translated_text: format!("Bản dịch tiếng Việt: {}", text.trim()),
            source_lang: if source_lang == "auto" {
                "en".to_string()
            } else {
                source_lang.to_string()
            },
            target_lang: target_lang.to_string(),
            engine: self.name().to_string(),
            duration_ms: 2.5,
            ..TranslationResult::default()
        })
    }
}

fn render_synthetic_text_image(text: &str, dark_mode: bool) -> DynamicImage {
    let (bg, fg) = if dark_mode {
        (Rgb([20u8, 22, 30]), Rgb([245u8, 247, 252]))
    } else {
        (Rgb([255u8, 255, 255]), Rgb([18u8, 20, 26]))
    };

    let mut img = RgbImage::from_pixel(640, 120, bg);
    let font = FontRef::try_from_slice(BUNDLED_FONT).expect("valid bundled NotoSans font");
    draw_text_mut(&mut img, fg, 28, 30, PxScale::from(48.0), &font, text);
    DynamicImage::ImageRgb8(img)
}

#[test]
fn synthetic_image_ocr_to_translation_history_and_bubble() {
    let cfg = AppConfig::default();
    let ocr = OcrManager::new(cfg.clone());
    assert!(
        !ocr.available_engines().is_empty(),
        "Expected at least one OCR engine (Tesseract or Windows OCR) in test environment"
    );

    let synth_img = render_synthetic_text_image("Hello Pili World", false);
    let ocr_res = ocr.recognize(&synth_img);
    assert!(
        ocr_res.error.is_none(),
        "OCR failed unexpectedly: {:?}",
        ocr_res.error
    );
    let lower_ocr = ocr_res.text.to_ascii_lowercase();
    assert!(
        lower_ocr.contains("hello") && lower_ocr.contains("world"),
        "Expected OCR to read 'Hello ... World', got: {:?}",
        ocr_res.text
    );

    let store = Arc::new(HistoryStore::in_memory().expect("in-memory sqlite"));
    let manager = TranslationManager::with_backends(
        cfg,
        Some(Arc::clone(&store)),
        vec![Arc::new(DeterministicMockBackend)],
    );

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let trans_res = rt.block_on(manager.translate_text(&ocr_res.text, "auto", Some("vi"), None, true));
    assert!(trans_res.error.is_none());
    assert!(trans_res.translated_text.contains("Bản dịch tiếng Việt:"));

    let saved = store.add(&trans_res).expect("persist history item");
    assert!(saved.id.is_some());

    let stored_items = store.list_items("hello", false, 10).expect("query history");
    assert_eq!(stored_items.len(), 1);
    assert_eq!(stored_items[0].translated_text, trans_res.translated_text);

    // Feed result into ResultBubbleState and execute a real headless egui pass
    let mut bubble = ResultBubbleState::new();
    let rect = ScreenRect {
        x: 50,
        y: 60,
        width: 320,
        height: 80,
    };
    bubble.show_result(trans_res.clone(), saved.id, false, Some(rect));
    assert!(bubble.is_visible());
    match &bubble.mode {
        BubbleMode::Result {
            result,
            history_id,
            capture_rect,
            ..
        } => {
            assert_eq!(result.translated_text, trans_res.translated_text);
            assert_eq!(*history_id, saved.id);
            assert_eq!(*capture_rect, Some(rect));
        }
        other => panic!("Expected BubbleMode::Result, got {other:?}"),
    }

    let ctx = egui::Context::default();
    pili_translator::ui::configure_fonts(&ctx);
    let palette = ThemePalette::for_theme("dark");
    let _ = ctx.run(egui::RawInput::default(), |ctx| {
        egui::CentralPanel::default().show(ctx, |ui| {
            let actions = bubble.render(ctx, ui, &palette);
            assert!(actions.is_empty());
        });
    });
}

#[test]
fn async_pili_app_image_pipeline_updates_bubble_and_history() {
    let tmp = TempDir::new().expect("temp dir");
    let cfg_path = tmp.path().join("config.json");
    let cfg_mgr = ConfigManager::new(Some(cfg_path));
    let cfg = AppConfig::default();

    let store = Arc::new(HistoryStore::in_memory().expect("in-memory store"));
    let translator = Arc::new(TranslationManager::with_backends(
        cfg.clone(),
        Some(Arc::clone(&store)),
        vec![Arc::new(DeterministicMockBackend)],
    ));
    let ocr = Arc::new(OcrManager::new(cfg.clone()));
    let tts = Arc::new(TtsEngine::new(cfg.clone()));

    let mut app = PiliApp::with_components(
        cfg_mgr,
        cfg,
        Arc::clone(&store),
        translator,
        ocr,
        tts,
    )
    .expect("create PiliApp");

    // Use a dark-mode synthetic image to exercise dark-mode OCR inversion end-to-end
    let dark_img = render_synthetic_text_image("Rust Desktop Pet", true);
    app.translate_image_async(
        dark_img,
        Some(ScreenRect {
            x: 10,
            y: 20,
            width: 300,
            height: 70,
        }),
        None,
    );
    assert!(matches!(app.bubble.mode, BubbleMode::Loading { .. }));

    // Poll async worker channel with bounded timeout
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        app.drain_async_messages();
        if matches!(app.bubble.mode, BubbleMode::Result { .. }) {
            break;
        }
        thread::sleep(Duration::from_millis(25));
    }

    match &app.bubble.mode {
        BubbleMode::Result {
            result, history_id, ..
        } => {
            assert!(
                result.source_text.to_ascii_lowercase().contains("rust"),
                "Expected OCR source to include 'rust', got {:?}",
                result.source_text
            );
            assert!(result.translated_text.contains("Bản dịch tiếng Việt:"));
            assert!(history_id.is_some());
        }
        other => panic!("Expected async pipeline to populate BubbleMode::Result, got {other:?}"),
    }

    let items = store.list_items("", false, 10).expect("list history");
    assert_eq!(items.len(), 1);
}

#[test]
fn double_copy_detector_timing_window_and_sequence_rules() {
    let mut detector = DoubleCopyDetector::with_default_window();
    assert_eq!(detector.window(), Duration::from_millis(450));

    let t0 = Instant::now();
    // First Ctrl+C never triggers
    assert!(!detector.record_copy_at(t0));
    // Second Ctrl+C at 440ms (<= 450ms) triggers!
    assert!(detector.record_copy_at(t0 + Duration::from_millis(440)));
    // Third rapid Ctrl+C inside cooldown (150ms later) must NOT double-trigger
    assert!(!detector.record_copy_at(t0 + Duration::from_millis(590)));

    // After cooldown expires, two copies spaced 520ms apart (> 450ms) must NOT trigger
    let t_slow = t0 + Duration::from_secs(3);
    assert!(!detector.record_copy_at(t_slow));
    assert!(!detector.record_copy_at(t_slow + Duration::from_millis(520)));

    // Sequence-counter mode (Windows GetClipboardSequenceNumber)
    let mut seq_detector = DoubleCopyDetector::with_default_window();
    let s0 = Instant::now();
    // Initial seed sequence does not count as a copy press
    assert!(!seq_detector.record_sequence_at(100, s0));
    // Unchanged sequence does nothing
    assert!(!seq_detector.record_sequence_at(100, s0 + Duration::from_millis(50)));
    // First increment -> press #1
    assert!(!seq_detector.record_sequence_at(101, s0 + Duration::from_millis(100)));
    // Second increment within 450ms (even if identical text!) -> triggers DoubleCopy!
    assert!(seq_detector.record_sequence_at(102, s0 + Duration::from_millis(320)));
}

#[test]
fn live_box_images_changed_deduplication_skips_unchanged_frames() {
    let frame_a = render_synthetic_text_image("Subtitle Line One", true);
    let frame_a_copy = frame_a.clone();
    let frame_b = render_synthetic_text_image("Completely Different Text 999", true);

    // First frame (no previous) must always be processed
    assert!(should_process_live_frame(None, &frame_a, 4.5));
    // Identical subsequent frame must be skipped (saves OCR + HTTP calls!)
    assert!(!should_process_live_frame(Some(&frame_a), &frame_a_copy, 4.5));
    // Visually distinct frame must be processed
    assert!(should_process_live_frame(Some(&frame_a), &frame_b, 4.5));
}

#[test]
fn settings_save_propagates_live_and_prioritizes_azure_with_free_fallbacks() {
    let tmp = TempDir::new().expect("temp dir");
    let cfg_path = tmp.path().join("config.json");
    let cfg_mgr = ConfigManager::new(Some(cfg_path.clone()));
    let initial_cfg = AppConfig::default();

    let store = Arc::new(HistoryStore::in_memory().expect("in-memory store"));
    let translator = Arc::new(TranslationManager::new(
        initial_cfg.clone(),
        Some(Arc::clone(&store)),
    ));
    let ocr = Arc::new(OcrManager::new(initial_cfg.clone()));
    let tts = Arc::new(TtsEngine::new(initial_cfg.clone()));

    let mut app = PiliApp::with_components(
        cfg_mgr.clone(),
        initial_cfg,
        store,
        Arc::clone(&translator),
        ocr,
        tts,
    )
    .expect("create PiliApp");

    // Before configuring Azure key (and assuming no env override in test process):
    let mut updated = app.config().clone();
    updated.translation_engines = vec!["google_free".to_string()]; // intentionally missing azure & others
    updated.azure_translator_key = "test-azure-f0-secret-key".to_string();
    updated.azure_translator_region = "southeastasia".to_string();
    updated.pet_skin = "shiba_pup".to_string();
    updated.pet_size = 112;
    updated.ghost_mode = true;
    updated.theme = "light".to_string();

    app.apply_settings_action(SettingsAction::Save(updated), None);

    // 1. Azure prioritized first AND all free fallbacks restored!
    assert_eq!(
        app.config().translation_engines.first().map(String::as_str),
        Some("azure_translator")
    );
    assert!(app.config().translation_engines.contains(&"google_free".to_string()));
    assert!(app.config().translation_engines.contains(&"lingva_free".to_string()));
    assert!(app.config().translation_engines.contains(&"mymemory_free".to_string()));

    // 2. TranslationManager live engine list immediately puts azure_translator first!
    let engines = translator.available_engines();
    assert_eq!(engines.first().map(String::as_str), Some("azure_translator"));
    assert!(engines.contains(&"google_free".to_string()));

    // 3. PetController live updated
    assert_eq!(app.pet.sprites().skin_name(), "shiba_pup");
    assert_eq!(app.pet.pet_size, 112);
    assert!(app.pet.ghost_mode);

    // 4. Persisted to disk cleanly
    let reloaded = cfg_mgr.load();
    assert_eq!(reloaded.azure_translator_key, "test-azure-f0-secret-key");
    assert_eq!(reloaded.pet_skin, "shiba_pup");
    assert_eq!(reloaded.pet_size, 112);

    // Also verify standalone helper deduplicates cleanly
    let mut dup_cfg = AppConfig {
        translation_engines: vec!["lingva_free".into(), "lingva_free".into(), "".into()],
        azure_translator_key: "key-xyz".into(),
        ..Default::default()
    };
    normalize_engine_priority(&mut dup_cfg);
    assert_eq!(dup_cfg.translation_engines[0], "azure_translator");
    assert_eq!(
        dup_cfg
            .translation_engines
            .iter()
            .filter(|e| e.as_str() == "lingva_free")
            .count(),
        1
    );
}

#[test]
fn multi_monitor_negative_coordinates_and_bounds_clamping() {
    let left_img = RgbaImage::from_pixel(120, 80, Rgba([200, 40, 40, 255]));
    let right_img = RgbaImage::from_pixel(160, 100, Rgba([40, 200, 40, 255]));

    let (composited, vrect) = composite_monitors(&[
        MonitorSnapshot {
            rect: ScreenRect {
                x: -120,
                y: -20,
                width: 120,
                height: 80,
            },
            image: left_img,
        },
        MonitorSnapshot {
            rect: ScreenRect {
                x: 0,
                y: 0,
                width: 160,
                height: 100,
            },
            image: right_img,
        },
    ])
    .expect("composite multi-monitor");

    assert_eq!(
        vrect,
        ScreenRect {
            x: -120,
            y: -20,
            width: 280,
            height: 120
        }
    );

    // Crop spanning across both monitors and extending slightly past right boundary
    let cropped = crop_from_virtual(
        &composited,
        vrect,
        ScreenRect {
            x: -20,
            y: 10,
            width: 220,
            height: 50,
        },
    )
    .expect("clamped span crop");
    assert_eq!(cropped.width(), 180); // clamped from -20..160
    assert_eq!(cropped.height(), 50);
}

#[test]
fn compiled_binary_smoke_test_exits_zero() {
    let bin = env!("CARGO_BIN_EXE_pili-translator");
    let tmp = TempDir::new().expect("temp dir");
    let cfg_path = tmp.path().join("smoke_config.json");

    let output = Command::new(bin)
        .arg("--smoke-test")
        .arg("--no-hotkeys")
        .arg("--config")
        .arg(&cfg_path)
        .output()
        .expect("failed to execute pili-translator --smoke-test");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "Expected --smoke-test exit 0, got {:?}\nstdout:\n{stdout}\nstderr:\n{stderr}",
        output.status
    );

    let parsed: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|e| panic!("Expected valid JSON from --smoke-test ({e}):\n{stdout}"));
    assert_eq!(parsed["status"], "ok");
    assert_eq!(parsed["headless_egui_frame"], "passed");
}
