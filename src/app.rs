//! Main `eframe::App` orchestration (`PiliApp`) uniting native platform hooks,
//! async `tokio` OCR/translation/TTS workers, and 60fps multi-viewport `egui` UI.

use std::path::PathBuf;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use egui::{
    pos2, vec2, CentralPanel, Color32, Context, Frame, Pos2, Vec2, ViewportBuilder,
    ViewportCommand, ViewportId,
};
use image::DynamicImage;
use tracing::{debug, info, warn};

use crate::assets::SpriteManager;
use crate::config::{effective_azure_key, ConfigManager};
use crate::models::{
    AppConfig, HistoryItem, OcrResult, ScreenRect, TranslationResult, DEFAULT_GLASS_OPACITY,
    MAX_GLASS_OPACITY, MIN_GLASS_OPACITY,
};
use crate::ocr::{images_changed, OcrManager};
use crate::platform::{
    launch_native_win32_snip, read_clipboard_image, read_clipboard_text, scale_rect_to_logical,
    scale_rect_to_physical, supports_native_win32_snip, write_clipboard_text, GlobalHotkeyManager,
    HotkeyEvent, NativeSnipOutcome, ScreenCapture, TrayAction, TrayController,
};
use crate::storage::HistoryStore;
use crate::translators::TranslationManager;
use crate::tts::TtsEngine;
use crate::ui::{
    apply_theme_with_opacity, compute_docked_bubble_pos, configure_fonts, BubbleAction,
    HistoryAction, HistoryDialogState, InPlaceOverlayState, LiveBoxAction, LiveBoxState, PetAction,
    PetController, QuickInputAction, QuickInputState, ResultBubbleState, SettingsAction,
    SettingsDialogState, SnipEvent, SnipOverlayState, ThemePalette, UiThemeMode,
};

/// Default visual difference threshold for Live Subtitle Box deduplication.
pub const LIVE_BOX_DIFF_THRESHOLD: f32 = 4.5;

const FREE_FALLBACK_ENGINES: &[&str] = &["google_free", "lingva_free", "mymemory_free"];

/// Deferred flash-free region capture scheduled immediately after the transparent snip overlay hides.
#[derive(Debug, Clone, Copy)]
struct PendingSnipCapture {
    logical_rect: ScreenRect,
    scale: f32,
    ready_at: Instant,
}

/// Startup options passed from CLI flags to [`PiliApp`].
#[derive(Debug, Clone, Default)]
pub struct AppLaunchOptions {
    pub skin_override: Option<String>,
    pub no_hotkeys: bool,
    pub config_path: Option<PathBuf>,
    pub db_path: Option<PathBuf>,
    pub headless: bool,
}

/// Messages delivered from background `tokio` workers back to the `egui` UI thread.
#[derive(Debug)]
pub enum AppAsyncMsg {
    TranslationDone {
        request_id: u64,
        result: TranslationResult,
        history_id: Option<i64>,
        capture_rect: Option<ScreenRect>,
        auto_inplace: bool,
    },
    QuickLookupDone {
        request_id: u64,
        result: TranslationResult,
        history_id: Option<i64>,
    },
    OcrAndTranslateDone {
        request_id: u64,
        ocr: OcrResult,
        result: Option<TranslationResult>,
        history_id: Option<i64>,
        capture_rect: Option<ScreenRect>,
        auto_inplace: bool,
    },
    NativeSnipFinished {
        outcome: NativeSnipOutcome,
        scale: f32,
        ctx: Option<Context>,
    },
    LiveBoxTranslated {
        generation: u64,
        source: String,
        translated: String,
        engine: String,
        from_cache: bool,
        image: DynamicImage,
    },
    LiveBoxNoChange {
        generation: u64,
    },
    AzureTestDone {
        ok: bool,
        message: String,
    },
    ErrorToast(String),
}

/// Normalizes `config.translation_engines` so that:
/// 1. When a Microsoft Azure Translator Free F0 key is configured (via config or env),
///    `"azure_translator"` is prioritized first while preserving user order for the rest.
/// 2. All free fallback engines (`google_free`, `lingva_free`, `mymemory_free`) remain intact.
/// 3. Duplicates and blank entries are removed.
pub fn normalize_engine_priority(config: &mut AppConfig) {
    let mut normalized: Vec<String> = Vec::new();
    let has_azure = !effective_azure_key(config).is_empty();

    if has_azure {
        normalized.push("azure_translator".to_string());
    }

    for raw in &config.translation_engines {
        let name = raw.trim().to_ascii_lowercase();
        if name.is_empty() || normalized.iter().any(|e| e == &name) {
            continue;
        }
        normalized.push(name);
    }

    if !normalized.iter().any(|e| e == "azure_translator") {
        // Keep azure_translator in the default list (auto-skipped until configured).
        normalized.insert(0, "azure_translator".to_string());
    }

    for &fallback in FREE_FALLBACK_ENGINES {
        if !normalized.iter().any(|e| e == fallback) {
            normalized.push(fallback.to_string());
        }
    }

    if config.ollama_enabled && !normalized.iter().any(|e| e == "ollama_local") {
        normalized.push("ollama_local".to_string());
    }

    config.translation_engines = normalized;
}

/// Evaluates whether a newly captured Live Box frame differs meaningfully from the
/// previously translated frame (returns `true` if OCR + translation should run).
pub fn should_process_live_frame(
    previous: Option<&DynamicImage>,
    current: &DynamicImage,
    threshold: f32,
) -> bool {
    match previous {
        None => true,
        Some(prev) => images_changed(prev, current, threshold),
    }
}

/// Main Pure-Rust `eframe::App` desktop pet translator application.
pub struct PiliApp {
    config_manager: ConfigManager,
    config: AppConfig,
    store: Arc<HistoryStore>,
    translator: Arc<TranslationManager>,
    ocr: Arc<OcrManager>,
    tts: Arc<TtsEngine>,
    runtime: tokio::runtime::Runtime,
    async_tx: mpsc::Sender<AppAsyncMsg>,
    async_rx: mpsc::Receiver<AppAsyncMsg>,
    hotkeys: GlobalHotkeyManager,
    tray: TrayController,

    // UI widget states
    pub pet: PetController,
    pub snip: SnipOverlayState,
    pub bubble: ResultBubbleState,
    pub inplace: InPlaceOverlayState,
    pub live_box: LiveBoxState,
    pub settings: SettingsDialogState,
    pub history_dialog: HistoryDialogState,
    pub quick_input: QuickInputState,

    // Runtime visual & window bookkeeping
    palette: ThemePalette,
    fonts_configured: bool,
    initial_viewport_positioned: bool,
    pet_visible: bool,
    screen_bounds: ScreenRect,
    last_pet_window_pos: Option<(f32, f32)>,
    last_pet_window_size: Option<(f32, f32)>,
    history_cache: Vec<HistoryItem>,
    request_seq: u64,
    quick_lookup_seq: u64,
    live_box_gen: u64,
    live_box_in_flight: bool,
    live_box_last_img: Option<Arc<DynamicImage>>,
    live_box_window_pos: Pos2,
    live_box_window_size: Vec2,
    bubble_anchor_pos: Option<Pos2>,
    last_bubble_size: Option<Vec2>,
    bubble_needs_reposition: bool,
    bubble_needs_focus: bool,
    pending_snip_capture: Option<PendingSnipCapture>,
    quit_requested: bool,
}

impl PiliApp {
    /// Creates a live [`PiliApp`] initialized from config, SQLite storage, engines,
    /// platform hotkeys, and system tray.
    pub fn new(options: AppLaunchOptions) -> Result<Self, String> {
        let config_manager = ConfigManager::new(options.config_path);
        let mut config = config_manager.load();
        config.clamp_glass_opacity();
        if let Some(skin) = options.skin_override {
            let trimmed = skin.trim();
            if !trimmed.is_empty() {
                config.pet_skin = trimmed.to_string();
            }
        }
        normalize_engine_priority(&mut config);

        let store = match options.db_path {
            Some(path) => HistoryStore::new(Some(path)),
            None if options.headless => HistoryStore::in_memory(),
            None => HistoryStore::new(None),
        }
        .map_err(|e| format!("Failed to initialize HistoryStore: {e}"))?;
        let store = Arc::new(store);

        let translator = Arc::new(TranslationManager::new(
            config.clone(),
            Some(Arc::clone(&store)),
        ));
        let ocr = Arc::new(OcrManager::new(config.clone()));
        let tts = Arc::new(TtsEngine::new(config.clone()));

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("pili-async-worker")
            .build()
            .map_err(|e| format!("Failed to create tokio runtime: {e}"))?;

        let (async_tx, async_rx) = mpsc::channel();
        // Always use LOGICAL points for egui viewport bounds so HiDPI (125%/150%/200%) Windows
        // never spawns the pet off-screen!
        let screen_bounds = ScreenCapture::primary_screen_logical_rect();

        let mut pet = PetController::new(&config);
        pet.set_theme(&config.theme, config.glass_opacity);
        if pet.has_initialized_pos() {
            pet.clamp_to_bounds(screen_bounds);
        } else {
            pet.reset_to_visible_spot(screen_bounds);
        }

        let mut snip = SnipOverlayState::new();
        snip.set_theme(&config.theme);

        let mut bubble = ResultBubbleState::new();
        bubble.set_avatar_image(pet.sprites().get_mini_avatar_image(44));

        let tray_rgba = pet.sprites().get_tray_icon_rgba();
        let hotkeys = GlobalHotkeyManager::new(&config, options.no_hotkeys || options.headless);
        let tray = TrayController::new(&config, Some(tray_rgba), options.headless);

        let palette =
            ThemePalette::from_theme_name_and_opacity(&config.theme, config.glass_opacity);
        let settings = SettingsDialogState::new(&config);
        let history_dialog = HistoryDialogState::new();
        let quick_input = QuickInputState::new(&config.primary_lang);

        let live_box_window_pos = pos2(
            screen_bounds.x as f32 + (screen_bounds.width as f32 - 540.0).max(40.0) * 0.5,
            screen_bounds.y as f32 + (screen_bounds.height as f32 - 280.0).max(40.0) * 0.6,
        );

        let history_cache = store.list_items("", false, 200).unwrap_or_default();

        Ok(Self {
            config_manager,
            config,
            store,
            translator,
            ocr,
            tts,
            runtime,
            async_tx,
            async_rx,
            hotkeys,
            tray,
            pet,
            snip,
            bubble,
            inplace: InPlaceOverlayState::new(),
            live_box: LiveBoxState::new(),
            settings,
            history_dialog,
            quick_input,
            palette,
            fonts_configured: false,
            initial_viewport_positioned: false,
            pet_visible: true,
            screen_bounds,
            last_pet_window_pos: None,
            last_pet_window_size: None,
            history_cache,
            request_seq: 0,
            quick_lookup_seq: 0,
            live_box_gen: 0,
            live_box_in_flight: false,
            live_box_last_img: None,
            live_box_window_pos,
            live_box_window_size: vec2(540.0, 260.0),
            bubble_anchor_pos: None,
            last_bubble_size: None,
            bubble_needs_reposition: false,
            bubble_needs_focus: false,
            pending_snip_capture: None,
            quit_requested: false,
        })
    }

    /// Creates a `PiliApp` using custom injected dependencies (ideal for integration tests).
    pub fn with_components(
        config_manager: ConfigManager,
        mut config: AppConfig,
        store: Arc<HistoryStore>,
        translator: Arc<TranslationManager>,
        ocr: Arc<OcrManager>,
        tts: Arc<TtsEngine>,
    ) -> Result<Self, String> {
        config.clamp_glass_opacity();
        normalize_engine_priority(&mut config);
        translator.update_config(config.clone());
        ocr.update_config(config.clone());
        tts.update_config(config.clone());

        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("pili-test-worker")
            .build()
            .map_err(|e| format!("Failed to create tokio runtime: {e}"))?;

        let (async_tx, async_rx) = mpsc::channel();
        let mut pet = PetController::new(&config);
        pet.set_theme(&config.theme, config.glass_opacity);
        let mut snip = SnipOverlayState::new();
        snip.set_theme(&config.theme);
        let mut bubble = ResultBubbleState::new();
        bubble.set_avatar_image(pet.sprites().get_mini_avatar_image(44));
        let hotkeys = GlobalHotkeyManager::new(&config, true);
        let tray = TrayController::new(&config, None, true);
        let palette =
            ThemePalette::from_theme_name_and_opacity(&config.theme, config.glass_opacity);
        let settings = SettingsDialogState::new(&config);
        let history_dialog = HistoryDialogState::new();
        let quick_input = QuickInputState::new(&config.primary_lang);
        let history_cache = store.list_items("", false, 200).unwrap_or_default();

        Ok(Self {
            config_manager,
            config,
            store,
            translator,
            ocr,
            tts,
            runtime,
            async_tx,
            async_rx,
            hotkeys,
            tray,
            pet,
            snip,
            bubble,
            inplace: InPlaceOverlayState::new(),
            live_box: LiveBoxState::new(),
            settings,
            history_dialog,
            quick_input,
            palette,
            fonts_configured: false,
            initial_viewport_positioned: true,
            pet_visible: true,
            screen_bounds: ScreenCapture::primary_screen_logical_rect(),
            last_pet_window_pos: None,
            last_pet_window_size: None,
            history_cache,
            request_seq: 0,
            quick_lookup_seq: 0,
            live_box_gen: 0,
            live_box_in_flight: false,
            live_box_last_img: None,
            live_box_window_pos: pos2(200.0, 300.0),
            live_box_window_size: vec2(540.0, 260.0),
            bubble_anchor_pos: None,
            last_bubble_size: None,
            bubble_needs_reposition: false,
            bubble_needs_focus: false,
            pending_snip_capture: None,
            quit_requested: false,
        })
    }

    /// Returns the active [`AppConfig`].
    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Returns the [`HistoryStore`] handle.
    pub fn store(&self) -> &Arc<HistoryStore> {
        &self.store
    }

    /// Returns the [`TranslationManager`] handle.
    pub fn translator(&self) -> &Arc<TranslationManager> {
        &self.translator
    }

    /// Returns the [`OcrManager`] handle.
    pub fn ocr(&self) -> &Arc<OcrManager> {
        &self.ocr
    }

    /// Returns the [`TtsEngine`] handle.
    pub fn tts(&self) -> &Arc<TtsEngine> {
        &self.tts
    }

    /// Returns the initial outer position of the root Pet viewport.
    pub fn initial_pet_position(&self) -> Pos2 {
        pos2(self.pet.pos_x, self.pet.pos_y)
    }

    /// Returns the initial inner size of the root Pet viewport.
    pub fn initial_pet_size(&self) -> Vec2 {
        self.pet.window_size()
    }

    /// Configures bundled Vietnamese fonts & active 3-mode theme on an [`egui::Context`].
    pub fn setup_egui_context(&mut self, ctx: &Context) {
        if !self.fonts_configured {
            configure_fonts(ctx);
            self.apply_active_theme(&self.config.theme.clone(), self.config.glass_opacity, Some(ctx));
            self.fonts_configured = true;
        }
    }

    /// Applies `theme` + `glass_opacity` instantaneously across Pet, Snip overlay, and all open viewports.
    fn apply_active_theme(&mut self, theme: &str, glass_opacity: f32, ctx: Option<&Context>) {
        let clamped = if glass_opacity.is_finite() {
            glass_opacity.clamp(MIN_GLASS_OPACITY, MAX_GLASS_OPACITY)
        } else {
            DEFAULT_GLASS_OPACITY
        };
        self.pet.set_theme(theme, clamped);
        self.snip.set_theme(theme);
        if let Some(c) = ctx {
            self.palette = apply_theme_with_opacity(c, theme, clamped);
            c.request_repaint();
        } else {
            self.palette = ThemePalette::from_theme_name_and_opacity(theme, clamped);
        }
    }

    /// Switches the active theme immediately from Tray or Pet context menu and persists it.
    fn set_theme_live(&mut self, mode: &str, ctx: &Context) {
        let canonical = UiThemeMode::from_str_lossy(mode);
        let theme_key = canonical.as_str().to_string();
        self.config.theme = theme_key.clone();
        self.tray.set_theme(&theme_key);
        if self.settings.open {
            self.settings.draft.theme = theme_key.clone();
        }
        self.apply_active_theme(&theme_key, self.config.glass_opacity, Some(ctx));
        if let Err(err) = self.config_manager.save(&self.config) {
            warn!("Failed to persist theme switch: {err}");
        }
        self.pet
            .show_toast(format!("Giao diện: {}", canonical.display_name()), 2.0);
    }

    /// Records billed Azure Translator character usage (`!from_cache`) and persists asynchronously.
    fn record_azure_usage_if_applicable(
        &mut self,
        source_text: &str,
        engine: &str,
        from_cache: bool,
    ) {
        if from_cache || !engine.to_ascii_lowercase().contains("azure") {
            return;
        }
        let char_count = source_text.chars().count();
        if char_count == 0 {
            return;
        }
        let ym = chrono::Local::now().format("%Y-%m").to_string();
        self.config.record_azure_usage(char_count, &ym);
        if self.settings.open {
            self.settings.draft.azure_chars_month = self.config.azure_chars_month.clone();
            self.settings.draft.azure_chars_used = self.config.azure_chars_used;
        }
        let cfg_mgr = self.config_manager.clone();
        let cfg_snapshot = self.config.clone();
        self.runtime.spawn_blocking(move || {
            if let Err(err) = cfg_mgr.save(&cfg_snapshot) {
                warn!("Failed to persist Azure usage metrics: {err}");
            }
        });
    }

    /// Propagates a [`SettingsAction`] live across config storage, translation/OCR/TTS
    /// managers, pet appearance, hotkeys, tray, and Azure test worker.
    pub fn apply_settings_action(&mut self, action: SettingsAction, ctx: Option<&Context>) {
        match action {
            SettingsAction::Save(mut updated) => {
                updated.clamp_glass_opacity();
                normalize_engine_priority(&mut updated);

                // Preserve live Azure F0 usage accrued while the Settings dialog was open.
                if self.config.azure_chars_month == updated.azure_chars_month {
                    updated.azure_chars_used =
                        updated.azure_chars_used.max(self.config.azure_chars_used);
                } else if !self.config.azure_chars_month.is_empty()
                    && self.config.azure_chars_month > updated.azure_chars_month
                {
                    updated.azure_chars_month = self.config.azure_chars_month.clone();
                    updated.azure_chars_used = self.config.azure_chars_used;
                }

                self.config = updated.clone();
                if let Err(err) = self.config_manager.save(&self.config) {
                    warn!("Failed to persist config.json: {err}");
                    self.pet
                        .show_toast("Không thể lưu file cấu hình!", 3.0);
                } else {
                    self.pet.show_toast("Đã lưu cài đặt!", 2.2);
                }

                self.translator.update_config(self.config.clone());
                self.ocr.update_config(self.config.clone());
                self.tts.update_config(self.config.clone());
                self.pet.apply_config(&self.config);
                self.bubble
                    .set_avatar_image(self.pet.sprites().get_mini_avatar_image(44));
                self.hotkeys.update_config(&self.config);
                self.tray.update_from_config(&self.config);
                let (rgba, w, h) = self.pet.sprites().get_tray_icon_rgba();
                self.tray.update_icon(rgba, w, h);

                let theme = self.config.theme.clone();
                let opacity = self.config.glass_opacity;
                self.apply_active_theme(&theme, opacity, ctx);
            }
            SettingsAction::PreviewTheme(theme, opacity) => {
                self.apply_active_theme(&theme, opacity, ctx);
            }
            SettingsAction::TestAzure {
                key,
                region,
                endpoint,
            } => {
                self.settings.set_azure_testing();
                let tx = self.async_tx.clone();
                let ctx_clone = ctx.cloned();
                self.runtime.spawn(async move {
                    let (ok, message) =
                        TranslationManager::test_azure_connection(&key, &region, &endpoint).await;
                    let _ = tx.send(AppAsyncMsg::AzureTestDone { ok, message });
                    if let Some(c) = ctx_clone {
                        c.request_repaint();
                    }
                });
            }
            SettingsAction::Close => {
                self.settings.open = false;
                let theme = self.config.theme.clone();
                let opacity = self.config.glass_opacity;
                self.apply_active_theme(&theme, opacity, ctx);
            }
        }
    }

    /// Starts a flash-free, zero-black-screen Liquid Glass live-desktop Snip-to-Translate overlay.
    ///
    /// - **Windows**: launches a native Win32 `UpdateLayeredWindow(ULW_ALPHA)` per-pixel alpha
    ///   overlay (completely immune to OpenGL fullscreen DirectFlip black-screen driver bugs!).
    /// - **Linux / macOS**: launches the transparent `egui` live-desktop overlay.
    pub fn trigger_snip(&mut self, ctx: Option<&Context>) {
        self.bubble.dismiss_if_unpinned();
        self.inplace.hide();
        self.pending_snip_capture = None;
        self.snip.set_theme(&self.config.theme);

        let scale = ctx
            .map(|c| c.pixels_per_point())
            .filter(|s| *s > 0.5 && s.is_finite())
            .unwrap_or_else(ScreenCapture::primary_scale_factor);

        if supports_native_win32_snip() {
            let tx = self.async_tx.clone();
            let ctx_clone = ctx.cloned();
            let ctx_for_msg = ctx.cloned();
            let launched = launch_native_win32_snip(&self.config.theme, move |outcome| {
                let _ = tx.send(AppAsyncMsg::NativeSnipFinished {
                    outcome,
                    scale,
                    ctx: ctx_for_msg,
                });
                if let Some(c) = ctx_clone {
                    c.request_repaint();
                }
            });
            if launched {
                return;
            }
        }

        let phys_virtual = ScreenCapture::virtual_screen_rect();
        let logical_rect = if phys_virtual.width > 0 && phys_virtual.height > 0 {
            scale_rect_to_logical(phys_virtual, scale)
        } else {
            self.screen_bounds
        };

        self.snip.begin_live(logical_rect);
        if let Some(c) = ctx {
            c.request_repaint();
        }
    }

    /// Smart Clipboard Translate (`Alt+T` / Clip button): handles BOTH plain text AND screenshot images!
    pub fn trigger_clipboard_translate(&mut self, ctx: Option<&Context>) {
        if let Some(text) = read_clipboard_text() {
            self.translate_text_async(text, "auto".to_string(), None, None, false, None, ctx.cloned());
            return;
        }
        if let Some(img) = read_clipboard_image() {
            self.translate_image_async(img, None, ctx.cloned());
            return;
        }
        self.pet
            .show_toast("Clipboard trống — hãy copy chữ hoặc ảnh!", 2.4);
    }

    /// Text-only Clipboard Translate used exclusively by Double-`Ctrl+C` (`HotkeyEvent::DoubleCopy`).
    /// Never OCR-translates clipboard images so `Win + Shift + S` screenshots are always ignored!
    pub fn trigger_clipboard_text_translate(&mut self, ctx: Option<&Context>) {
        if let Some(text) = read_clipboard_text() {
            self.translate_text_async(
                text,
                "auto".to_string(),
                None,
                None,
                false,
                None,
                ctx.cloned(),
            );
        }
    }

    /// Spawns an async interactive lookup for the **Tra từ & Dịch nhanh (Việt ↔ Anh)** popup,
    /// delivering the result inline inside [`Self::quick_input`] without closing it.
    pub fn translate_quick_lookup_async(
        &mut self,
        text: String,
        source_lang: String,
        target_lang: Option<String>,
        ctx: Option<Context>,
    ) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }

        self.quick_lookup_seq = self.quick_lookup_seq.wrapping_add(1);
        let request_id = self.quick_lookup_seq;
        self.pet.set_thinking();
        self.quick_input.set_loading();

        let translator = Arc::clone(&self.translator);
        let store = Arc::clone(&self.store);
        let tx = self.async_tx.clone();

        self.runtime.spawn(async move {
            let result = translator
                .translate_text(&text, &source_lang, target_lang.as_deref(), None, false)
                .await;

            let history_id =
                if result.error.is_none() && !result.translated_text.trim().is_empty() {
                    store.add(&result).ok().and_then(|item| item.id)
                } else {
                    None
                };

            let _ = tx.send(AppAsyncMsg::QuickLookupDone {
                request_id,
                result,
                history_id,
            });
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    /// Spawns a non-blocking async translation job on the `tokio` runtime.
    #[allow(clippy::too_many_arguments)]
    pub fn translate_text_async(
        &mut self,
        text: String,
        source_lang: String,
        target_lang: Option<String>,
        preferred_engine: Option<String>,
        clean_ocr: bool,
        capture_rect: Option<ScreenRect>,
        ctx: Option<Context>,
    ) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            self.pet.show_toast("Không có văn bản để dịch!", 2.2);
            return;
        }

        self.request_seq = self.request_seq.wrapping_add(1);
        let request_id = self.request_seq;
        self.pet.set_thinking();
        self.position_bubble_near(capture_rect);
        self.bubble.show_loading(trimmed);

        let translator = Arc::clone(&self.translator);
        let store = Arc::clone(&self.store);
        let tx = self.async_tx.clone();
        let auto_inplace = self.config.show_inplace_overlay && capture_rect.is_some();

        self.runtime.spawn(async move {
            let result = translator
                .translate_text(
                    &text,
                    &source_lang,
                    target_lang.as_deref(),
                    preferred_engine.as_deref(),
                    clean_ocr,
                )
                .await;

            let history_id = if result.error.is_none() && !result.translated_text.trim().is_empty()
            {
                store.add(&result).ok().and_then(|item| item.id)
            } else {
                None
            };

            let _ = tx.send(AppAsyncMsg::TranslationDone {
                request_id,
                result,
                history_id,
                capture_rect,
                auto_inplace,
            });
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    /// Spawns a non-blocking OCR + Translation pipeline on the `tokio` runtime.
    pub fn translate_image_async(
        &mut self,
        image: DynamicImage,
        capture_rect: Option<ScreenRect>,
        ctx: Option<Context>,
    ) {
        self.request_seq = self.request_seq.wrapping_add(1);
        let request_id = self.request_seq;
        self.pet.set_thinking();
        self.position_bubble_near(capture_rect);
        self.bubble.show_loading("Đang quét chữ từ ảnh (OCR)...");

        let ocr = Arc::clone(&self.ocr);
        let translator = Arc::clone(&self.translator);
        let store = Arc::clone(&self.store);
        let tx = self.async_tx.clone();
        let auto_inplace = self.config.show_inplace_overlay && capture_rect.is_some();

        self.runtime.spawn(async move {
            let ocr_res = match tokio::task::spawn_blocking(move || ocr.recognize(&image)).await {
                Ok(res) => res,
                Err(err) => OcrResult {
                    error: Some(format!("OCR task panicked: {err}")),
                    ..OcrResult::default()
                },
            };

            if ocr_res.error.is_some() || ocr_res.text.trim().is_empty() {
                let _ = tx.send(AppAsyncMsg::OcrAndTranslateDone {
                    request_id,
                    ocr: ocr_res,
                    result: None,
                    history_id: None,
                    capture_rect,
                    auto_inplace: false,
                });
                if let Some(c) = ctx {
                    c.request_repaint();
                }
                return;
            }

            let trans_res = translator
                .translate_text(&ocr_res.text, "auto", None, None, true)
                .await;

            let history_id =
                if trans_res.error.is_none() && !trans_res.translated_text.trim().is_empty() {
                    store.add(&trans_res).ok().and_then(|item| item.id)
                } else {
                    None
                };

            let _ = tx.send(AppAsyncMsg::OcrAndTranslateDone {
                request_id,
                ocr: ocr_res,
                result: Some(trans_res),
                history_id,
                capture_rect,
                auto_inplace,
            });
            if let Some(c) = ctx {
                c.request_repaint();
            }
        });
    }

    /// Drains all pending messages from background `tokio` workers and applies them to UI state.
    pub fn drain_async_messages(&mut self) -> usize {
        let mut processed = 0;
        while let Ok(msg) = self.async_rx.try_recv() {
            processed += 1;
            match msg {
                AppAsyncMsg::TranslationDone {
                    request_id,
                    result,
                    history_id,
                    capture_rect,
                    auto_inplace,
                } => {
                    if request_id != self.request_seq {
                        continue;
                    }
                    self.apply_translation_result(result, history_id, capture_rect, auto_inplace);
                }
                AppAsyncMsg::QuickLookupDone {
                    request_id,
                    result,
                    history_id,
                } => {
                    if request_id != self.quick_lookup_seq {
                        continue;
                    }
                    if result.error.is_some() {
                        self.pet.set_idle();
                    } else {
                        self.record_azure_usage_if_applicable(
                            &result.source_text,
                            &result.engine,
                            result.from_cache,
                        );
                        self.pet.set_speaking(1.8);
                        if self.history_dialog.open {
                            self.refresh_history_cache();
                        }
                    }
                    self.quick_input.set_result(result, history_id);
                }
                AppAsyncMsg::OcrAndTranslateDone {
                    request_id,
                    ocr,
                    result,
                    history_id,
                    capture_rect,
                    auto_inplace,
                } => {
                    if request_id != self.request_seq {
                        continue;
                    }
                    if let Some(trans) = result {
                        self.apply_translation_result(trans, history_id, capture_rect, auto_inplace);
                    } else {
                        self.pet.set_idle();
                        let err_msg = ocr.error.unwrap_or_else(|| {
                            "Không tìm thấy chữ trong vùng ảnh đã chọn.".to_string()
                        });
                        self.bubble.show_error(err_msg, "");
                    }
                }
                AppAsyncMsg::NativeSnipFinished {
                    outcome,
                    scale,
                    ctx,
                } => match outcome {
                    NativeSnipOutcome::Captured { image, phys_rect } => {
                        let logical_rect = scale_rect_to_logical(phys_rect, scale);
                        self.translate_image_async(image, Some(logical_rect), ctx);
                    }
                    NativeSnipOutcome::Cancelled => {}
                    NativeSnipOutcome::Error(err) => {
                        self.pet.show_toast(err, 3.2);
                    }
                },
                AppAsyncMsg::LiveBoxTranslated {
                    generation,
                    source,
                    translated,
                    engine,
                    from_cache,
                    image,
                } => {
                    self.live_box_in_flight = false;
                    if generation == self.live_box_gen && self.live_box.visible {
                        self.record_azure_usage_if_applicable(&source, &engine, from_cache);
                        self.live_box_last_img = Some(Arc::new(image));
                        self.live_box.set_subtitle(translated, source, engine);
                    }
                }
                AppAsyncMsg::LiveBoxNoChange { generation } => {
                    if generation == self.live_box_gen {
                        self.live_box_in_flight = false;
                    }
                }
                AppAsyncMsg::AzureTestDone { ok, message } => {
                    self.settings.set_azure_test_result(ok, message);
                }
                AppAsyncMsg::ErrorToast(msg) => {
                    self.pet.set_idle();
                    self.pet.show_toast(msg, 3.0);
                }
            }
        }
        processed
    }

    /// Runs a complete headless `egui::Context::run` pass across all widgets to verify
    /// font loading, theming, layout, and rendering without panics (used by `--smoke-test`).
    pub fn run_headless_ui_frame(&mut self) {
        let ctx = Context::default();
        self.setup_egui_context(&ctx);

        let sample_result = TranslationResult {
            source_text: "serendipity".to_string(),
            translated_text: "sự tình cờ may mắn".to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            engine: "google_free".to_string(),
            ..TranslationResult::default()
        };

        self.bubble
            .show_result(sample_result.clone(), Some(1), true, None);
        self.inplace.show(
            &sample_result,
            ScreenRect {
                x: 40,
                y: 40,
                width: 260,
                height: 80,
            },
        );
        self.live_box.show();
        self.live_box.set_subtitle(
            "Phụ đề tiếng Việt thử nghiệm",
            "Sample live subtitle",
            "google_free",
        );
        self.settings.open_with(&self.config);
        self.history_dialog.open();
        self.quick_input.open_fresh();

        let raw_input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(1024.0, 768.0),
            )),
            ..Default::default()
        };

        let _output = ctx.run(raw_input, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = self.pet.render(ctx, ui, self.screen_bounds);
                let _ = self.bubble.render(ctx, ui, &self.palette);
                let _ = self.inplace.render(ctx, ui, &self.palette);
                let _ = self.live_box.render(ctx, ui, &self.palette);
                let _ = self.settings.render(ctx, ui, &self.palette);
                let _ = self
                    .history_dialog
                    .render(ctx, ui, &self.history_cache, &self.palette);
                let _ = self.quick_input.render(ctx, ui, &self.palette);
            });
        });

        self.bubble.hide();
        self.inplace.hide();
        self.live_box.hide();
        self.settings.open = false;
        self.history_dialog.open = false;
        self.quick_input.open = false;
    }

    fn apply_translation_result(
        &mut self,
        result: TranslationResult,
        history_id: Option<i64>,
        capture_rect: Option<ScreenRect>,
        auto_inplace: bool,
    ) {
        if let Some(err) = result.error.clone() {
            self.pet.set_idle();
            self.bubble.show_error(err, &result.source_text);
            self.position_bubble_near(capture_rect);
            return;
        }

        self.record_azure_usage_if_applicable(
            &result.source_text,
            &result.engine,
            result.from_cache,
        );
        self.pet.set_speaking(2.5);
        if self.history_dialog.open {
            self.refresh_history_cache();
        }

        if auto_inplace {
            if let Some(rect) = capture_rect {
                self.inplace.show(&result, rect);
            }
        }

        self.bubble
            .show_result(result, history_id, false, capture_rect);
        self.position_bubble_near(capture_rect);
    }

    fn position_bubble_near(&mut self, capture_rect: Option<ScreenRect>) {
        self.bubble.set_anchor_rect(capture_rect);
        let desired_size = self.bubble.preferred_size();
        let pos = compute_docked_bubble_pos(
            capture_rect,
            pos2(self.pet.pos_x, self.pet.pos_y),
            desired_size,
            self.screen_bounds,
        );
        self.bubble_anchor_pos = Some(pos);
        self.last_bubble_size = Some(desired_size);
        self.bubble_needs_reposition = true;
        self.bubble_needs_focus = true;
    }

    fn cycle_wlop_avatar(&mut self) {
        let (next_id, label, idx) = SpriteManager::next_wlop_skin(&self.config.pet_skin);
        self.config.pet_skin = next_id.to_string();
        self.pet
            .set_skin(next_id, &self.config.custom_skin_dir, self.config.pet_size);
        self.bubble
            .set_avatar_image(self.pet.sprites().get_mini_avatar_image(44));
        let (rgba, w, h) = self.pet.sprites().get_tray_icon_rgba();
        self.tray.update_icon(rgba, w, h);
        let _ = self.config_manager.save(&self.config);
        self.pet
            .show_toast(format!("✨ Avatar {idx}/8 • {label}"), 2.4);
    }

    fn poll_pending_snip_capture(&mut self, ctx: &Context) {
        let Some(pending) = self.pending_snip_capture else {
            return;
        };
        if Instant::now() < pending.ready_at {
            ctx.request_repaint_after(Duration::from_millis(16));
            return;
        }
        self.pending_snip_capture = None;
        let phys_rect = scale_rect_to_physical(pending.logical_rect, pending.scale);
        match ScreenCapture::capture_region(phys_rect) {
            Ok(img) => {
                self.translate_image_async(img, Some(pending.logical_rect), Some(ctx.clone()));
            }
            Err(err) => {
                warn!("Flash-free region capture failed: {err}");
                self.pet
                    .show_toast("Không thể chụp vùng màn hình này!", 3.0);
            }
        }
    }

    fn refresh_history_cache(&mut self) {
        self.history_cache = self.store.list_items("", false, 300).unwrap_or_default();
    }

    fn copy_to_clipboard(&mut self, text: &str, toast: &str) {
        self.hotkeys.mark_self_clipboard_write(text);
        match write_clipboard_text(text) {
            Ok(()) => self.pet.show_toast(toast, 1.8),
            Err(err) => {
                debug!("Clipboard write unavailable: {err}");
                self.pet.show_toast("Không thể ghi vào Clipboard!", 2.2);
            }
        }
    }

    fn toggle_ghost_mode(&mut self, enabled: bool) {
        self.config.ghost_mode = enabled;
        self.pet.set_ghost_mode(enabled);
        self.tray.set_ghost_checked(enabled);
        let _ = self.config_manager.save(&self.config);
        self.pet.show_toast(
            if enabled {
                "Chế độ Ghost: BẬT"
            } else {
                "Chế độ Ghost: TẮT"
            },
            1.8,
        );
    }

    fn toggle_live_box(&mut self) {
        self.live_box.toggle();
        if self.live_box.visible {
            self.live_box_gen = self.live_box_gen.wrapping_add(1);
            self.live_box_in_flight = false;
            self.live_box_last_img = None;
        }
    }

    fn open_history(&mut self) {
        self.refresh_history_cache();
        self.history_dialog.open();
    }

    fn open_settings(&mut self) {
        self.settings.open_with(&self.config);
    }

    fn poll_platform_events(&mut self, ctx: &Context) {
        for ev in self.hotkeys.poll_events() {
            match ev {
                HotkeyEvent::Snip => self.trigger_snip(Some(ctx)),
                HotkeyEvent::Clipboard => self.trigger_clipboard_translate(Some(ctx)),
                HotkeyEvent::DoubleCopy => self.trigger_clipboard_text_translate(Some(ctx)),
                HotkeyEvent::LiveBox => self.toggle_live_box(),
                HotkeyEvent::Ghost => self.toggle_ghost_mode(!self.config.ghost_mode),
                HotkeyEvent::QuickInput => self.quick_input.open_fresh(),
            }
        }

        for action in self.tray.poll_events() {
            match action {
                TrayAction::Snip => self.trigger_snip(Some(ctx)),
                TrayAction::Clipboard => self.trigger_clipboard_translate(Some(ctx)),
                TrayAction::LiveBox => self.toggle_live_box(),
                TrayAction::QuickInput => self.quick_input.open_fresh(),
                TrayAction::History => self.open_history(),
                TrayAction::CycleAvatar => self.cycle_wlop_avatar(),
                TrayAction::ToggleGhost => self.toggle_ghost_mode(!self.config.ghost_mode),
                TrayAction::SetTheme(mode) => self.set_theme_live(&mode, ctx),
                TrayAction::Settings => self.open_settings(),
                TrayAction::BringPetToFront => {
                    self.bring_pet_to_front(ctx);
                }
                TrayAction::TogglePetVisible => {
                    if self.pet_visible {
                        self.pet_visible = false;
                        self.tray.set_pet_visible(false);
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    } else {
                        self.bring_pet_to_front(ctx);
                    }
                }
                TrayAction::Quit => {
                    self.quit_requested = true;
                }
            }
        }
    }

    /// Ensures the Pet window is visible, unminimized, safely inside the active logical
    /// screen bounds, focused, and displaying its quick-action bar.
    fn bring_pet_to_front(&mut self, ctx: &Context) {
        self.pet_visible = true;
        self.tray.set_pet_visible(true);
        self.pet.reset_to_visible_spot(self.screen_bounds);
        self.pet.quick_bar_open = true;
        self.pet.show_toast("Pili đây nè!", 1.8);
        let desired_size = self.pet.window_size();
        self.last_pet_window_size = Some((desired_size.x, desired_size.y));
        self.last_pet_window_pos = Some((self.pet.pos_x, self.pet.pos_y));
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired_size));
        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
            self.pet.pos_x,
            self.pet.pos_y,
        )));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.request_repaint();
    }

    fn handle_pet_actions(&mut self, actions: Vec<PetAction>, ctx: &Context) {
        for action in actions {
            match action {
                PetAction::Snip => self.trigger_snip(Some(ctx)),
                PetAction::ClipboardTranslate => self.trigger_clipboard_translate(Some(ctx)),
                PetAction::ToggleLiveBox => self.toggle_live_box(),
                PetAction::QuickInput => self.quick_input.open_fresh(),
                PetAction::OpenHistory => self.open_history(),
                PetAction::OpenSettings => self.open_settings(),
                PetAction::OpenNativeMenu => self.tray.show_context_menu_at_cursor(),
                PetAction::ToggleGhost(enabled) => self.toggle_ghost_mode(enabled),
                PetAction::SetTheme(mode) => self.set_theme_live(&mode, ctx),
                PetAction::CycleWlopAvatar => self.cycle_wlop_avatar(),
                PetAction::SwitchSkin(skin) => {
                    self.config.pet_skin = skin.clone();
                    self.pet
                        .set_skin(&skin, &self.config.custom_skin_dir, self.config.pet_size);
                    self.bubble
                        .set_avatar_image(self.pet.sprites().get_mini_avatar_image(44));
                    let (rgba, w, h) = self.pet.sprites().get_tray_icon_rgba();
                    self.tray.update_icon(rgba, w, h);
                    let _ = self.config_manager.save(&self.config);
                }
                PetAction::HideToTray => {
                    self.pet_visible = false;
                    self.tray.set_pet_visible(false);
                    ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                }
                PetAction::Quit => {
                    self.quit_requested = true;
                }
                PetAction::StartNativeDrag => {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                PetAction::PositionSettled(x, y) => {
                    self.last_pet_window_pos = Some((x, y));
                    self.config.pet_pos_x = Some(x);
                    self.config.pet_pos_y = Some(y);
                    let _ = self.config_manager.save(&self.config);
                }
                PetAction::MoveWindow(x, y) => {
                    let should_move = self
                        .last_pet_window_pos
                        .map(|(lx, ly)| (lx - x).abs() >= 0.5 || (ly - y).abs() >= 0.5)
                        .unwrap_or(true);
                    if should_move {
                        self.last_pet_window_pos = Some((x, y));
                        ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(x, y)));
                    }
                }
            }
        }
    }

    fn handle_bubble_actions(&mut self, actions: Vec<BubbleAction>, ctx: &Context) {
        for action in actions {
            match action {
                BubbleAction::Speak {
                    text,
                    lang,
                    audio_url,
                } => {
                    self.pet.set_speaking(2.5);
                    self.tts.speak(&text, &lang, &audio_url);
                }
                BubbleAction::ToggleFavorite(id) => {
                    if let Ok(is_fav) = self.store.toggle_favorite(id) {
                        self.bubble.set_favorite(id, is_fav);
                        self.quick_input.set_favorite(id, is_fav);
                        if self.history_dialog.open {
                            self.refresh_history_cache();
                        }
                    }
                }
                BubbleAction::Retranslate { text, engine } => {
                    self.translate_text_async(
                        text,
                        "auto".to_string(),
                        None,
                        Some(engine),
                        false,
                        None,
                        Some(ctx.clone()),
                    );
                }
                BubbleAction::ShowInPlace { result, rect } => {
                    self.inplace.show(&result, rect);
                }
                BubbleAction::CopyText(text) => {
                    self.copy_to_clipboard(&text, "Đã copy vào Clipboard!");
                }
                BubbleAction::Close => {
                    self.bubble.hide();
                    ctx.request_repaint();
                }
            }
        }
    }

    fn handle_history_actions(&mut self, actions: Vec<HistoryAction>, ctx: &Context) {
        for action in actions {
            match action {
                HistoryAction::ToggleFavorite(id) => {
                    if let Ok(is_fav) = self.store.toggle_favorite(id) {
                        self.bubble.set_favorite(id, is_fav);
                        self.quick_input.set_favorite(id, is_fav);
                        self.refresh_history_cache();
                    }
                }
                HistoryAction::Delete(id) => {
                    if self.store.delete(id).is_ok() {
                        self.refresh_history_cache();
                    }
                }
                HistoryAction::ClearNonFavorites => {
                    if self.store.clear(true).is_ok() {
                        self.refresh_history_cache();
                        self.history_dialog
                            .set_status("Đã dọn lịch sử (giữ lại mục yêu thích ⭐).");
                    }
                }
                HistoryAction::Retranslate(text) => {
                    self.translate_text_async(
                        text,
                        "auto".to_string(),
                        None,
                        None,
                        false,
                        None,
                        Some(ctx.clone()),
                    );
                }
                HistoryAction::Copy(text) => {
                    self.copy_to_clipboard(&text, "Đã copy bản dịch!");
                }
                HistoryAction::ExportCsv(path, favorites_only) => {
                    match self.store.export_csv(&path, favorites_only) {
                        Ok(count) => self.history_dialog.set_status(format!(
                            "Đã xuất {count} mục ra CSV: {}",
                            path.display()
                        )),
                        Err(err) => self
                            .history_dialog
                            .set_status(format!("Lỗi xuất CSV: {err}")),
                    }
                }
                HistoryAction::ExportAnki(path, favorites_only) => {
                    match self.store.export_anki_tsv(&path, favorites_only) {
                        Ok(count) => self.history_dialog.set_status(format!(
                            "Đã xuất {count} thẻ Anki TSV: {}",
                            path.display()
                        )),
                        Err(err) => self
                            .history_dialog
                            .set_status(format!("Lỗi xuất Anki TSV: {err}")),
                    }
                }
                HistoryAction::Close => {
                    self.history_dialog.open = false;
                }
            }
        }
    }

    fn tick_live_box_worker(&mut self, ctx: &Context) {
        if !self.live_box.visible
            || self.live_box.paused
            || self.live_box_in_flight
            || !self.live_box.should_tick(self.config.live_box_interval_ms)
        {
            return;
        }

        let logical_rect = self
            .live_box
            .capture_rect_for_window(self.live_box_window_pos, self.live_box_window_size);
        if logical_rect.width < 12 || logical_rect.height < 12 {
            return;
        }
        let rect = scale_rect_to_physical(logical_rect, ctx.pixels_per_point());

        self.live_box.mark_captured();
        self.live_box_in_flight = true;
        let generation = self.live_box_gen;
        let prev_img = self.live_box_last_img.clone();
        let ocr = Arc::clone(&self.ocr);
        let translator = Arc::clone(&self.translator);
        let tx = self.async_tx.clone();
        let ctx_clone = ctx.clone();

        self.runtime.spawn(async move {
            let captured = match tokio::task::spawn_blocking(move || ScreenCapture::capture_region(rect)).await {
                Ok(Ok(img)) => img,
                Ok(Err(err)) => {
                    debug!("LiveBox capture skipped: {err}");
                    let _ = tx.send(AppAsyncMsg::LiveBoxNoChange { generation });
                    ctx_clone.request_repaint();
                    return;
                }
                Err(_) => {
                    let _ = tx.send(AppAsyncMsg::LiveBoxNoChange { generation });
                    ctx_clone.request_repaint();
                    return;
                }
            };

            if !should_process_live_frame(prev_img.as_deref(), &captured, LIVE_BOX_DIFF_THRESHOLD) {
                let _ = tx.send(AppAsyncMsg::LiveBoxNoChange { generation });
                return;
            }

            let ocr_img = captured.clone();
            let ocr_res = match tokio::task::spawn_blocking(move || ocr.recognize(&ocr_img)).await {
                Ok(res) => res,
                Err(_) => {
                    let _ = tx.send(AppAsyncMsg::LiveBoxNoChange { generation });
                    return;
                }
            };

            if ocr_res.error.is_some() || ocr_res.text.trim().is_empty() {
                let _ = tx.send(AppAsyncMsg::LiveBoxNoChange { generation });
                return;
            }

            let trans_res = translator
                .translate_text(&ocr_res.text, "auto", None, None, true)
                .await;

            if trans_res.error.is_none() && !trans_res.translated_text.trim().is_empty() {
                let _ = tx.send(AppAsyncMsg::LiveBoxTranslated {
                    generation,
                    source: trans_res.source_text,
                    translated: trans_res.translated_text,
                    engine: trans_res.engine,
                    from_cache: trans_res.from_cache,
                    image: captured,
                });
            } else {
                let _ = tx.send(AppAsyncMsg::LiveBoxNoChange { generation });
            }
            ctx_clone.request_repaint();
        });
    }

    fn render_secondary_viewports(&mut self, ctx: &Context) {
        // 1. Flash-free transparent Snip-to-Translate fullscreen borderless overlay
        if self.snip.is_active() {
            let srect = self.snip.screen_rect();
            let live_transparent = self.snip.is_live_mode();
            let mut snip_event: Option<SnipEvent> = None;
            let builder = ViewportBuilder::default()
                .with_title("Pili Snip")
                .with_decorations(false)
                .with_transparent(live_transparent)
                .with_always_on_top()
                .with_resizable(false)
                .with_taskbar(false)
                .with_position(pos2(srect.x as f32, srect.y as f32))
                .with_inner_size(vec2(
                    (srect.width as f32).max(64.0),
                    (srect.height as f32).max(64.0),
                ));

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_snip_overlay"),
                builder,
                |ctx, _class| {
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
                        .show(ctx, |ui| {
                            snip_event = self.snip.render(ctx, ui);
                        });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.snip.cancel();
                    }
                },
            );

            if let Some(ev) = snip_event {
                match ev {
                    SnipEvent::SelectedRegion { rect } => {
                        // Wait ~55ms after snip overlay closes so Windows DWM removes the tint
                        // completely before silently capturing only the selected rectangle!
                        self.pending_snip_capture = Some(PendingSnipCapture {
                            logical_rect: rect,
                            scale: ctx.pixels_per_point().max(1.0),
                            ready_at: Instant::now() + Duration::from_millis(55),
                        });
                        ctx.request_repaint_after(Duration::from_millis(20));
                    }
                    SnipEvent::Captured { image, rect } => {
                        self.translate_image_async(image, Some(rect), Some(ctx.clone()));
                    }
                    SnipEvent::Cancelled => {
                        self.snip.cancel();
                    }
                }
            }
        }

        // 2. Sleek compact Liquid Glass ResultBubble popover docked directly below captured text
        if self.bubble.is_visible() {
            let mut actions = Vec::new();
            let initial_size = self.bubble.preferred_size();
            let mut builder = ViewportBuilder::default()
                .with_title("Pili Translation")
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_inner_size(initial_size)
                .with_min_inner_size(vec2(380.0, 96.0))
                .with_resizable(true);
            let anchor_pos = self.bubble_anchor_pos.unwrap_or_else(|| {
                compute_docked_bubble_pos(
                    self.bubble.anchor_rect(),
                    pos2(self.pet.pos_x, self.pet.pos_y),
                    initial_size,
                    self.screen_bounds,
                )
            });
            builder = builder.with_position(anchor_pos);

            let mut needs_reposition = self.bubble_needs_reposition;
            let mut needs_focus = self.bubble_needs_focus;
            let mut last_size = self.last_bubble_size;
            let pet_pos = pos2(self.pet.pos_x, self.pet.pos_y);
            let screen_bounds = self.screen_bounds;

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_result_bubble"),
                builder,
                |ctx, _class| {
                    if needs_focus {
                        ctx.send_viewport_cmd(ViewportCommand::Focus);
                        needs_focus = false;
                    }

                    CentralPanel::default()
                        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
                        .show(ctx, |ui| {
                            actions = self.bubble.render(ctx, ui, &self.palette);
                        });

                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.bubble.hide();
                    }

                    // If closed during this frame (× click, ESC, click-outside, or OS close),
                    // hide immediately and wake the root viewport so eframe drops the OS window!
                    if !self.bubble.is_visible() {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        ctx.request_repaint_of(ViewportId::ROOT);
                        return;
                    }

                    // Smoothly keep viewport height snug to card content & anchored below selection
                    let target_size = self.bubble.preferred_size();
                    let size_changed = last_size
                        .map(|prev| {
                            (prev.x - target_size.x).abs() >= 3.0
                                || (prev.y - target_size.y).abs() >= 3.0
                        })
                        .unwrap_or(true);
                    if size_changed || needs_reposition {
                        last_size = Some(target_size);
                        ctx.send_viewport_cmd(ViewportCommand::InnerSize(target_size));
                        if needs_reposition
                            || (!self.bubble.pinned && self.bubble.anchor_rect().is_some())
                        {
                            let docked_pos = compute_docked_bubble_pos(
                                self.bubble.anchor_rect(),
                                pet_pos,
                                target_size,
                                screen_bounds,
                            );
                            self.bubble_anchor_pos = Some(docked_pos);
                            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(docked_pos));
                        }
                        needs_reposition = false;
                    }
                },
            );
            self.last_bubble_size = last_size;
            self.bubble_needs_reposition = needs_reposition;
            self.bubble_needs_focus = needs_focus;
            self.handle_bubble_actions(actions, ctx);
        }

        // 3. In-Place Overlay positioned directly over capture_rect
        if self.inplace.is_visible() {
            let rect = self.inplace.rect;
            let builder = ViewportBuilder::default()
                .with_title("Pili In-Place Overlay")
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_position(pos2(rect.x as f32, rect.y as f32))
                .with_inner_size(vec2(
                    (rect.width as f32).max(140.0),
                    (rect.height as f32).max(46.0),
                ));

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_inplace_overlay"),
                builder,
                |ctx, _class| {
                    CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            let _ = self.inplace.render(ctx, ui, &self.palette);
                        });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.inplace.hide();
                    }
                    if !self.inplace.is_visible() {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                },
            );
        }

        // 4. Live Subtitle Box (hollow translucent capture frame + subtitle bar)
        if self.live_box.visible {
            let mut actions = Vec::new();
            let builder = ViewportBuilder::default()
                .with_title("Pili Live Subtitle")
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_taskbar(false)
                .with_position(self.live_box_window_pos)
                .with_inner_size(self.live_box_window_size)
                .with_min_inner_size(vec2(320.0, 150.0))
                .with_resizable(true);

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_live_subtitle_box"),
                builder,
                |ctx, _class| {
                    if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
                        self.live_box_window_pos = outer.min;
                    }
                    if let Some(inner) = ctx.input(|i| i.viewport().inner_rect) {
                        self.live_box_window_size = inner.size();
                    }

                    CentralPanel::default()
                        .frame(Frame::NONE)
                        .show(ctx, |ui| {
                            // Dragging empty capture border area smoothly repositions the Live Box.
                            if ui.input(|i| i.pointer.primary_down() && i.pointer.delta().length_sq() > 4.0)
                                && !ctx.wants_pointer_input()
                            {
                                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                            actions = self.live_box.render(ctx, ui, &self.palette);
                        });

                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.live_box.hide();
                    }
                    if !self.live_box.visible {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                },
            );

            for action in actions {
                match action {
                    LiveBoxAction::CopySubtitle(text) => {
                        self.copy_to_clipboard(&text, "Đã copy phụ đề Live!");
                    }
                    LiveBoxAction::Close => {
                        self.live_box.hide();
                        ctx.request_repaint();
                    }
                }
            }
            self.tick_live_box_worker(ctx);
        }

        // 5. Flagship 2-Column Settings Studio (frameless frosted glass, 760 × 540 w/ shadow pad)
        if self.settings.open {
            let mut actions = Vec::new();
            let mut os_closed = false;
            let builder = ViewportBuilder::default()
                .with_title("Cài đặt Pili Translator")
                .with_decorations(false)
                .with_transparent(true)
                .with_inner_size(vec2(760.0, 540.0))
                .with_min_inner_size(vec2(640.0, 480.0))
                .with_resizable(true);

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_settings_dialog"),
                builder,
                |ctx, _class| {
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
                        .show(ctx, |ui| {
                            actions = self.settings.render(ctx, ui, &self.palette);
                        });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.settings.open = false;
                        os_closed = true;
                    }
                    if !self.settings.open {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                },
            );
            if os_closed && !actions.iter().any(|a| matches!(a, SettingsAction::Close)) {
                actions.push(SettingsAction::Close);
            }
            for action in actions {
                self.apply_settings_action(action, Some(ctx));
            }
        }

        // 6. History & Favorites Vocabulary Notebook (frameless frosted glass)
        if self.history_dialog.open {
            let mut actions = Vec::new();
            let builder = ViewportBuilder::default()
                .with_title("Lịch sử & Sổ từ Pili")
                .with_decorations(false)
                .with_transparent(true)
                .with_inner_size(vec2(740.0, 540.0))
                .with_min_inner_size(vec2(580.0, 400.0))
                .with_resizable(true);

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_history_dialog"),
                builder,
                |ctx, _class| {
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
                        .show(ctx, |ui| {
                            let drag_top = ui.input(|i| {
                                i.pointer.primary_down()
                                    && i.pointer.delta().length_sq() > 4.0
                                    && i.pointer
                                        .interact_pos()
                                        .is_some_and(|p| p.y < 64.0)
                            });
                            if drag_top && !ctx.wants_pointer_input() {
                                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                            actions = self.history_dialog.render(
                                ctx,
                                ui,
                                &self.history_cache,
                                &self.palette,
                            );
                        });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.history_dialog.open = false;
                    }
                    if !self.history_dialog.open {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                },
            );
            self.handle_history_actions(actions, ctx);
        }

        // 7. Interactive Quick Lookup & Translator Floating Sheet (Việt ↔ Anh, 550 × 475)
        if self.quick_input.open {
            let mut actions = Vec::new();
            let builder = ViewportBuilder::default()
                .with_title("Tra từ & Dịch nhanh — Pili")
                .with_decorations(false)
                .with_transparent(true)
                .with_always_on_top()
                .with_inner_size(vec2(550.0, 475.0))
                .with_min_inner_size(vec2(480.0, 380.0))
                .with_resizable(true);

            ctx.show_viewport_immediate(
                ViewportId::from_hash_of("pili_quick_input_dialog"),
                builder,
                |ctx, _class| {
                    CentralPanel::default()
                        .frame(Frame::NONE.fill(Color32::TRANSPARENT))
                        .show(ctx, |ui| {
                            let drag_top = ui.input(|i| {
                                i.pointer.primary_down()
                                    && i.pointer.delta().length_sq() > 4.0
                                    && i.pointer
                                        .interact_pos()
                                        .is_some_and(|p| p.y < 58.0)
                            });
                            if drag_top && !ctx.wants_pointer_input() {
                                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                            }
                            actions = self.quick_input.render(ctx, ui, &self.palette);
                        });
                    if ctx.input(|i| i.viewport().close_requested()) {
                        self.quick_input.open = false;
                    }
                    if !self.quick_input.open {
                        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                        ctx.request_repaint_of(ViewportId::ROOT);
                    }
                },
            );

            for action in actions {
                match action {
                    QuickInputAction::Translate {
                        text,
                        source_lang,
                        target_lang,
                    } => {
                        let target = if target_lang.trim().is_empty() || target_lang == "auto" {
                            None
                        } else {
                            Some(target_lang)
                        };
                        self.translate_quick_lookup_async(
                            text,
                            source_lang,
                            target,
                            Some(ctx.clone()),
                        );
                    }
                    QuickInputAction::CopyText(text) => {
                        self.copy_to_clipboard(&text, "Đã chép vào Clipboard!");
                    }
                    QuickInputAction::Speak {
                        text,
                        lang,
                        audio_url,
                    } => {
                        self.pet.set_speaking(2.2);
                        self.tts.speak(&text, &lang, &audio_url);
                    }
                    QuickInputAction::ToggleFavorite(id) => {
                        if let Ok(is_fav) = self.store.toggle_favorite(id) {
                            self.quick_input.set_favorite(id, is_fav);
                            self.bubble.set_favorite(id, is_fav);
                            if self.history_dialog.open {
                                self.refresh_history_cache();
                            }
                        }
                    }
                    QuickInputAction::Close => {
                        self.quick_input.open = false;
                        ctx.request_repaint();
                    }
                }
            }
        }
    }
    /// Synchronizes `self.screen_bounds` with the live logical monitor dimensions reported by
    /// `egui`/`winit` so DPI scaling changes or initial startup never leave the pet off-screen.
    fn sync_logical_screen_bounds(&mut self, ctx: &Context) {
        if let Some(mon_size) = ctx.input(|i| i.viewport().monitor_size) {
            let mon_w = mon_size.x.round().max(320.0) as u32;
            let mon_h = mon_size.y.round().max(240.0) as u32;
            // Respect real Windows taskbar allowance (~44 logical px) when using full monitor height.
            let usable_h = mon_h.saturating_sub(44).max(200);
            let bounds_stale = self.screen_bounds.width > mon_w
                || self.screen_bounds.height > mon_h
                || (self.screen_bounds.width as i32 - mon_w as i32).abs() > 80
                || (self.screen_bounds.height as i32 - usable_h as i32).abs() > 120;

            if bounds_stale {
                self.screen_bounds = ScreenRect {
                    x: 0,
                    y: 0,
                    width: mon_w,
                    height: usable_h,
                };
                if !self.initial_viewport_positioned && !self.pet.has_initialized_pos() {
                    self.pet.reset_to_visible_spot(self.screen_bounds);
                } else if self.pet.clamp_to_bounds(self.screen_bounds) {
                    self.last_pet_window_pos = Some((self.pet.pos_x, self.pet.pos_y));
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                        self.pet.pos_x,
                        self.pet.pos_y,
                    )));
                }
            }
        }

        if !self.initial_viewport_positioned {
            self.initial_viewport_positioned = true;
            self.pet.clamp_to_bounds(self.screen_bounds);
            let desired_size = self.pet.window_size();
            self.last_pet_window_size = Some((desired_size.x, desired_size.y));
            self.last_pet_window_pos = Some((self.pet.pos_x, self.pet.pos_y));
            info!(
                "Initial pet placement (logical): pos=({:.1}, {:.1}), size=({:.1}, {:.1}), bounds={:?}, ppp={:.2}",
                self.pet.pos_x,
                self.pet.pos_y,
                desired_size.x,
                desired_size.y,
                self.screen_bounds,
                ctx.pixels_per_point()
            );
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired_size));
            ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                self.pet.pos_x,
                self.pet.pos_y,
            )));
        }
    }
}

impl eframe::App for PiliApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        // Fully transparent root & floating viewport background!
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.setup_egui_context(ctx);
        self.sync_logical_screen_bounds(ctx);
        self.drain_async_messages();
        self.poll_platform_events(ctx);
        self.poll_pending_snip_capture(ctx);

        if self.quit_requested {
            info!("Shutting down PiliApp cleanly");
            self.tts.stop();
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        // Sync live OS outer position when user drags natively via Windows DWM / desktop compositor
        if let Some(outer) = ctx.input(|i| i.viewport().outer_rect) {
            if self.pet.is_native_drag_active() {
                self.pet.sync_external_position(outer.min.x, outer.min.y);
                self.last_pet_window_pos = Some((outer.min.x, outer.min.y));
                if !ctx.input(|i| i.pointer.primary_down()) {
                    if let Some(settled) = self.pet.finish_native_drag(self.screen_bounds) {
                        self.handle_pet_actions(vec![settled], ctx);
                    }
                }
            } else {
                let moved_externally = self
                    .last_pet_window_pos
                    .map(|(lx, ly)| (lx - outer.min.x).abs() >= 2.0 || (ly - outer.min.y).abs() >= 2.0)
                    .unwrap_or(false);
                if moved_externally {
                    self.pet.sync_external_position(outer.min.x, outer.min.y);
                    self.last_pet_window_pos = Some((outer.min.x, outer.min.y));
                }
            }
        }

        // Keep root pet window snug to the avatar + optional toast/quick-bar, compensating X
        // per active dock side so the circular portrait stays anchored in place when clicked!
        let desired_size = self.pet.window_size();
        let prev_size = self.last_pet_window_size;
        let size_changed = prev_size
            .map(|(w, h)| (w - desired_size.x).abs() >= 1.0 || (h - desired_size.y).abs() >= 1.0)
            .unwrap_or(true);
        if size_changed {
            if let Some((prev_w, _)) = prev_size {
                let dw = desired_size.x - prev_w;
                if dw.abs() >= 1.0 {
                    match self.pet.theme_mode() {
                        UiThemeMode::Obsidian | UiThemeMode::Porcelain => {
                            // Horizontal dock expands to the LEFT of the circular avatar
                            self.pet.pos_x -= dw;
                        }
                        UiThemeMode::Sakura => {
                            // Vertical dock expands to the RIGHT of the circular avatar
                        }
                    }
                    self.pet.clamp_to_bounds(self.screen_bounds);
                    self.last_pet_window_pos = Some((self.pet.pos_x, self.pet.pos_y));
                    ctx.send_viewport_cmd(ViewportCommand::OuterPosition(pos2(
                        self.pet.pos_x,
                        self.pet.pos_y,
                    )));
                }
            }
            self.last_pet_window_size = Some((desired_size.x, desired_size.y));
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(desired_size));
        }

        // Render root Pet viewport
        let mut pet_actions = Vec::new();
        CentralPanel::default()
            .frame(Frame::NONE.fill(Color32::TRANSPARENT))
            .show(ctx, |ui| {
                pet_actions = self.pet.render(ctx, ui, self.screen_bounds);
            });
        self.handle_pet_actions(pet_actions, ctx);

        // Render active secondary viewports
        self.render_secondary_viewports(ctx);

        // Poll OS hotkeys/tray/live-box timers periodically even while idle
        ctx.request_repaint_after(Duration::from_millis(60));
    }
}
