//! Native Pure-Rust binary entrypoint for Pili (`pili-translator`).
//!
//! Uses `windows_subsystem = "windows"` on Windows release builds so launching
//! `PiliTranslator.exe` opens the desktop pet cleanly without a black console window.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use egui::{
    vec2, Align2, CentralPanel, Color32, ColorImage, Context, CornerRadius, Event, FontId, Frame,
    Image, Margin, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, UserData, Vec2,
    ViewportBuilder, ViewportCommand,
};
use image::{DynamicImage, RgbaImage};
use serde_json::json;
use tracing::{error, info, warn};
use tracing_subscriber::EnvFilter;

use pili_translator::app::{AppLaunchOptions, PiliApp};
use pili_translator::assets::SpriteManager;
use pili_translator::config::ConfigManager;
use pili_translator::models::{
    AppConfig, DictionaryEntry, DictionaryMeaning, PetState, ScreenRect, TranslationResult,
    DEFAULT_GLASS_OPACITY,
};
use pili_translator::ocr::OcrManager;
use pili_translator::platform::win32_snip::{render_liquid_snip_frame, LiquidSnipTheme};
use pili_translator::platform::{
    acquire_single_instance_guard, enable_windows_dpi_awareness, ScreenCapture,
};
use pili_translator::storage::HistoryStore;
use pili_translator::translators::TranslationManager;
use pili_translator::tts::TtsEngine;
use pili_translator::ui::{
    apply_theme_with_opacity, configure_fonts, font_bold, font_regular, LiveBoxState,
    PetController, QuickInputState, ResultBubbleState, SettingsDialogState, SettingsTab,
    ThemePalette, UiThemeMode,
};

#[derive(Debug, Default)]
struct CliArgs {
    skin: Option<String>,
    no_hotkeys: bool,
    config: Option<PathBuf>,
    debug: bool,
    smoke_test: bool,
    render_previews: Option<PathBuf>,
    help: bool,
}

fn parse_cli_args() -> Result<CliArgs, String> {
    let mut args = CliArgs::default();
    let mut iter = std::env::args().skip(1);

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                args.help = true;
            }
            "--no-hotkeys" => {
                args.no_hotkeys = true;
            }
            "--debug" => {
                args.debug = true;
            }
            "--smoke-test" => {
                args.smoke_test = true;
            }
            "--skin" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--skin requires a skin name (e.g. wlop_1)".to_string())?;
                args.skin = Some(val);
            }
            "--config" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--config requires a path to config.json".to_string())?;
                args.config = Some(PathBuf::from(val));
            }
            "--render-previews" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--render-previews requires an output directory".to_string())?;
                args.render_previews = Some(PathBuf::from(val));
            }
            other if other.starts_with("--skin=") => {
                args.skin = Some(other["--skin=".len()..].to_string());
            }
            other if other.starts_with("--config=") => {
                args.config = Some(PathBuf::from(&other["--config=".len()..]));
            }
            other if other.starts_with("--render-previews=") => {
                args.render_previews = Some(PathBuf::from(&other["--render-previews=".len()..]));
            }
            unknown => {
                return Err(format!(
                    "Unknown argument '{unknown}'. Run with --help to see supported flags."
                ));
            }
        }
    }

    Ok(args)
}

fn print_help() {
    println!(
        "\
Pili Translator (Pure Rust 60fps Desktop Companion Translator)

USAGE:
    pili-translator [OPTIONS]

OPTIONS:
    --skin <name>             Override avatar/skin (wlop_1..wlop_8 | mochi_cat | shiba_pup | pixel_slime)
    --config <path>           Path to custom config.json
    --no-hotkeys              Disable global OS hotkey & double-copy registration
    --debug                   Enable verbose debug logging
    --smoke-test              Run headless self-check across core, engines & egui UI
    --render-previews <dir>   Export high-DPI sprite sheets & 3-mode flagship egui UI PNGs
    -h, --help                Print this help message"
    );
}

fn pili_log_path() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".pil_translation").join("pili.log"))
}

fn init_logging(debug: bool, gui_mode: bool) {
    let default_level = if debug { "debug" } else { "info" };
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("pili_translator={default_level},warn")));

    if cfg!(target_os = "windows") && gui_mode {
        if let Some(log_path) = pili_log_path() {
            if let Some(parent) = log_path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            if let Ok(file) = fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&log_path)
            {
                let _ = tracing_subscriber::fmt()
                    .with_env_filter(filter)
                    .with_ansi(false)
                    .with_target(false)
                    .with_writer(std::sync::Mutex::new(file))
                    .try_init();
                return;
            }
        }
    }

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

/// Executes `--smoke-test`: initializes every subsystem (`ConfigManager`, `HistoryStore`,
/// `TranslationManager`, `OcrManager`, `TtsEngine`, `SpriteManager`, `PiliApp`), renders
/// a complete headless `egui::Context` frame across all widgets, prints JSON summary, exits 0.
fn run_smoke_test(args: &CliArgs) -> Result<(), String> {
    let config_manager = ConfigManager::new(args.config.clone());
    let mut config = config_manager.load();
    if let Some(skin) = &args.skin {
        config.pet_skin = skin.clone();
    }

    let store = Arc::new(
        HistoryStore::in_memory().map_err(|e| format!("HistoryStore init failed: {e}"))?,
    );
    let translator = Arc::new(TranslationManager::new(
        config.clone(),
        Some(Arc::clone(&store)),
    ));
    let ocr = Arc::new(OcrManager::new(config.clone()));
    let tts = Arc::new(TtsEngine::new(config.clone()));
    let sprites = SpriteManager::new(&config.pet_skin, &config.custom_skin_dir, config.pet_size);

    // Exercise all 8 WLOP portrait avatars + 3 procedural chibi skins + tray RGBA generation
    let wlop_skins = SpriteManager::list_wlop_skins();
    let builtin_skins = SpriteManager::list_builtin_skins();
    for skin_name in wlop_skins.iter().chain(builtin_skins.iter()) {
        let sm = SpriteManager::new(skin_name, "", 96);
        for &state in PetState::all() {
            let _ = sm.get_frame_rgba(state, 0, false);
        }
    }
    let (tray_bytes, tray_w, tray_h) = sprites.get_tray_icon_rgba();
    if tray_bytes.len() != (tray_w * tray_h * 4) as usize {
        return Err("Invalid tray icon RGBA dimensions".to_string());
    }

    // Exercise PiliApp + full headless egui::Context frame across all widgets
    let mut app = PiliApp::with_components(
        config_manager,
        config.clone(),
        Arc::clone(&store),
        Arc::clone(&translator),
        Arc::clone(&ocr),
        Arc::clone(&tts),
    )?;
    app.run_headless_ui_frame();

    let summary = json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "platform": std::env::consts::OS,
        "theme": config.theme,
        "glass_opacity": config.glass_opacity,
        "skin": config.pet_skin,
        "wlop_avatars": wlop_skins,
        "builtin_skins": builtin_skins,
        "translation_engines": translator.available_engines(),
        "ocr_engines": ocr.available_engines(),
        "tts_available": tts.is_available(),
        "virtual_screen": ScreenCapture::virtual_screen_rect(),
        "headless_egui_frame": "passed",
    });

    println!(
        "{}",
        serde_json::to_string_pretty(&summary).unwrap_or_else(|_| summary.to_string())
    );
    Ok(())
}

/// Saves high-DPI sprite sheets + key individual state PNGs for all 3 skins, then
/// renders all 9 real `egui` 3-mode flagship UI screenshots (when a graphical / Xvfb display is present).
fn run_render_previews(out_dir: &Path) -> Result<(), String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed to create preview dir {}: {e}", out_dir.display()))?;

    let mut generated_files: Vec<String> = Vec::new();
    let key_states = [
        PetState::Idle,
        PetState::Sleeping,
        PetState::Thinking,
        PetState::Dragged,
    ];

    // 1. Export high-DPI sprite sheets & close-up state PNGs for all 3 built-in skins
    for skin in SpriteManager::list_builtin_skins() {
        let manager = SpriteManager::new(&skin, "", 160);
        let sheet_name = format!("sprites_{skin}_sheet.png");
        let sheet_path = out_dir.join(&sheet_name);
        manager
            .save_sprite_sheet_png(&sheet_path)
            .map_err(|e| format!("Failed to save sprite sheet {sheet_name}: {e}"))?;
        generated_files.push(sheet_path.display().to_string());

        for state in key_states {
            let frame_name = format!("sprite_{skin}_{}.png", state.as_str());
            let frame_path = out_dir.join(&frame_name);
            manager
                .save_state_png(state, 0, &frame_path)
                .map_err(|e| format!("Failed to save state sprite {frame_name}: {e}"))?;
            generated_files.push(frame_path.display().to_string());
        }
    }

    // 2. Render all 9 real 3-mode egui UI screenshots if a graphical display (or Xvfb) is available
    if has_graphical_display() {
        info!(
            "Graphical display detected; rendering 9 real 3-mode egui UI PNGs to {}",
            out_dir.display()
        );
        match render_egui_ui_previews(out_dir) {
            Ok(panel_files) => generated_files.extend(panel_files),
            Err(err) => {
                warn!("Could not render GUI panel previews via eframe/glow: {err}");
            }
        }
    } else {
        info!(
            "No graphical display detected (set DISPLAY via xvfb-run for egui UI panel PNGs); \
             sprite previews saved successfully."
        );
    }

    let report = json!({
        "status": "ok",
        "output_dir": out_dir.display().to_string(),
        "files": generated_files,
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&report).unwrap_or_else(|_| report.to_string())
    );
    Ok(())
}

fn has_graphical_display() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewSceneKind {
    ObsidianPetPopover,
    ObsidianLookup,
    ObsidianSettings,
    PorcelainPetPopover,
    PorcelainLookup,
    PorcelainSettings,
    SakuraPetPopover,
    SakuraLookup,
    SakuraSnipLive,
}

struct PreviewSceneSpec {
    kind: PreviewSceneKind,
    theme: &'static str,
    filename: &'static str,
    width: f32,
    height: f32,
}

const PREVIEW_SCENES: &[PreviewSceneSpec] = &[
    PreviewSceneSpec {
        kind: PreviewSceneKind::ObsidianPetPopover,
        theme: "obsidian",
        filename: "real_a_obsidian_pet_popover.png",
        width: 860.0,
        height: 490.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::ObsidianLookup,
        theme: "obsidian",
        filename: "real_a_obsidian_lookup.png",
        width: 700.0,
        height: 540.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::ObsidianSettings,
        theme: "obsidian",
        filename: "real_a_obsidian_settings.png",
        width: 840.0,
        height: 610.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::PorcelainPetPopover,
        theme: "porcelain",
        filename: "real_b_porcelain_pet_popover.png",
        width: 860.0,
        height: 490.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::PorcelainLookup,
        theme: "porcelain",
        filename: "real_b_porcelain_lookup.png",
        width: 700.0,
        height: 540.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::PorcelainSettings,
        theme: "porcelain",
        filename: "real_b_porcelain_settings.png",
        width: 840.0,
        height: 610.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::SakuraPetPopover,
        theme: "sakura",
        filename: "real_c_sakura_pet_popover.png",
        width: 860.0,
        height: 500.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::SakuraLookup,
        theme: "sakura",
        filename: "real_c_sakura_lookup.png",
        width: 700.0,
        height: 540.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::SakuraSnipLive,
        theme: "sakura",
        filename: "real_c_sakura_snip_live.png",
        width: 880.0,
        height: 530.0,
    },
];

struct PreviewRendererApp {
    out_dir: PathBuf,
    scene_idx: usize,
    frame_in_scene: u32,
    screenshot_requested: bool,
    fonts_configured: bool,
    applied_theme: Option<&'static str>,
    palette: ThemePalette,
    sakura_snip_texture: Option<TextureHandle>,

    // Real themed widget instances for all 3 flagship modes
    pet_obsidian: PetController,
    pet_porcelain: PetController,
    pet_sakura: PetController,
    popover: ResultBubbleState,
    quick_lookup: QuickInputState,
    settings_obsidian: SettingsDialogState,
    settings_porcelain: SettingsDialogState,
    live_box_sakura: LiveBoxState,

    saved_paths: Vec<String>,
}

impl PreviewRendererApp {
    fn new(out_dir: PathBuf) -> Self {
        let fake_screen = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };

        let make_pet = |theme: &str, skin: &str| {
            let cfg = AppConfig {
                theme: theme.to_string(),
                glass_opacity: DEFAULT_GLASS_OPACITY,
                pet_skin: skin.to_string(),
                pet_size: 74,
                ..Default::default()
            };
            let mut pet = PetController::new(&cfg);
            pet.set_theme(theme, DEFAULT_GLASS_OPACITY);
            pet.quick_bar_open = true;
            for _ in 0..40 {
                pet.tick(0.016, fake_screen);
            }
            pet
        };

        let pet_obsidian = make_pet("obsidian", "wlop_1");
        let pet_porcelain = make_pet("porcelain", "wlop_2");
        let pet_sakura = make_pet("sakura", "wlop_3");

        // Shared docked multi-line popover showcasing preserved line breaks across all 3 modes
        let popover_result = TranslationResult {
            source_text: "Fluid desktop companion.\nKeeps every line break clean and readable."
                .to_string(),
            translated_text:
                "Trợ lý màn hình gọn gàng, dễ thương.\nGiữ nguyên từng dòng xuống hàng rõ ràng."
                    .to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            engine: "azure_translator".to_string(),
            transliteration: String::new(),
            dictionary: None,
            from_cache: false,
            is_code: false,
            duration_ms: 52.0,
            alternatives: vec![],
            error: None,
        };
        let mut popover = ResultBubbleState::new();
        popover.show_result(
            popover_result,
            Some(1),
            false,
            Some(ScreenRect {
                x: 24,
                y: 20,
                width: 440,
                height: 60,
            }),
        );

        // Quick Lookup (Việt → Anh) with rich dictionary + bilingual quote for all 3 modes
        let mut quick_lookup = QuickInputState::new("vi");
        quick_lookup.open_fresh();
        quick_lookup.set_direction("vi", "en");
        quick_lookup.text = "tận tâm".to_string();
        quick_lookup.set_result(
            TranslationResult {
                source_text: "tận tâm".to_string(),
                translated_text: "dedicated".to_string(),
                source_lang: "vi".to_string(),
                target_lang: "en".to_string(),
                engine: "azure_translator".to_string(),
                transliteration: "/ˈded.ɪ.keɪ.tɪd/".to_string(),
                dictionary: Some(DictionaryEntry {
                    word: "dedicated".to_string(),
                    phonetic: "/ˈded.ɪ.keɪ.tɪd/".to_string(),
                    audio_url: String::new(),
                    meanings: vec![DictionaryMeaning {
                        part_of_speech: "adj.".to_string(),
                        definitions: vec![
                            "Hết lòng, tận tụy với công việc hoặc lý tưởng.".to_string(),
                            "Chuyên dụng, dành riêng cho một mục đích.".to_string(),
                        ],
                        examples: vec![
                            "She is deeply dedicated to her craft.".to_string(),
                            "Cô ấy vô cùng tận tâm với nghề của mình.".to_string(),
                        ],
                        synonyms: vec![
                            "devoted".to_string(),
                            "wholehearted".to_string(),
                            "committed".to_string(),
                        ],
                    }],
                }),
                from_cache: false,
                is_code: false,
                duration_ms: 48.0,
                alternatives: vec![
                    "devoted".to_string(),
                    "wholehearted".to_string(),
                    "committed".to_string(),
                ],
                error: None,
            },
            Some(9),
        );

        // Settings Studio — Obsidian Frost (WLOP Gallery + Azure F0 Connected)
        let cfg_obsidian = AppConfig {
            theme: "obsidian".to_string(),
            glass_opacity: DEFAULT_GLASS_OPACITY,
            azure_translator_key: "demo-azure-f0-key-2m-chars".to_string(),
            azure_translator_region: "southeastasia".to_string(),
            azure_chars_month: "2026-12".to_string(),
            azure_chars_used: 142_500,
            pet_skin: "wlop_1".to_string(),
            pet_size: 74,
            ..Default::default()
        };
        let mut settings_obsidian = SettingsDialogState::new(&cfg_obsidian);
        settings_obsidian.open_with(&cfg_obsidian);
        settings_obsidian.active_tab = SettingsTab::Pet;
        settings_obsidian.set_azure_test_result(
            true,
            "Azure F0 · Sẵn sàng (southeastasia)",
        );

        // Settings Studio — Porcelain Milk (2-Column Settings + Azure F0 Quota Meter)
        let cfg_porcelain = AppConfig {
            theme: "porcelain".to_string(),
            glass_opacity: 0.85,
            azure_translator_key: "demo-azure-f0-key-2m-chars".to_string(),
            azure_translator_region: "southeastasia".to_string(),
            azure_chars_month: "2026-12".to_string(),
            azure_chars_used: 142_500,
            pet_skin: "wlop_2".to_string(),
            pet_size: 64,
            ..Default::default()
        };
        let mut settings_porcelain = SettingsDialogState::new(&cfg_porcelain);
        settings_porcelain.open_with(&cfg_porcelain);
        settings_porcelain.active_tab = SettingsTab::Pet;
        settings_porcelain.set_azure_test_result(
            true,
            "Azure F0 · Sẵn sàng (southeastasia)",
        );

        // Live Subtitle Bar — Sakura Atelier (`concept_c_snip_and_live.png`)
        let mut live_box_sakura = LiveBoxState::new();
        live_box_sakura.show();
        live_box_sakura.set_subtitle(
            "Thiết kế trở nên nhẹ nhàng khi từng chi tiết nhỏ đều nâng niu sự tập trung của bạn.",
            "Design feels effortless when every quiet detail serves your daily focus and clarity.",
            "azure_translator",
        );

        Self {
            out_dir,
            scene_idx: 0,
            frame_in_scene: 0,
            screenshot_requested: false,
            fonts_configured: false,
            applied_theme: None,
            palette: ThemePalette::obsidian(),
            sakura_snip_texture: None,
            pet_obsidian,
            pet_porcelain,
            pet_sakura,
            popover,
            quick_lookup,
            settings_obsidian,
            settings_porcelain,
            live_box_sakura,
            saved_paths: Vec::new(),
        }
    }

    fn ensure_sakura_snip_texture(
        &mut self,
        ctx: &Context,
        w: usize,
        h: usize,
        selection: (i32, i32, i32, i32),
    ) -> TextureHandle {
        if let Some(tex) = &self.sakura_snip_texture {
            return tex.clone();
        }
        let mut bgra = vec![0u32; w * h];
        render_liquid_snip_frame(
            &mut bgra,
            w,
            h,
            Some(selection),
            (w / 2) as i32,
            -1,
            1.0,
            &LiquidSnipTheme::sakura(),
        );
        let mut premul_rgba = Vec::with_capacity(w * h * 4);
        for px in bgra {
            let [b, g, r, a] = px.to_le_bytes();
            premul_rgba.extend_from_slice(&[r, g, b, a]);
        }
        let img = ColorImage::from_rgba_premultiplied([w, h], &premul_rgba);
        let tex = ctx.load_texture("pili_preview_sakura_snip", img, TextureOptions::LINEAR);
        self.sakura_snip_texture = Some(tex.clone());
        tex
    }

    fn save_color_image_cropped(
        &self,
        image: &egui::ColorImage,
        scene: &PreviewSceneSpec,
        pixels_per_point: f32,
    ) -> Result<PathBuf, String> {
        let [w, h] = image.size;
        let mut rgba_bytes = Vec::with_capacity(w * h * 4);
        for px in &image.pixels {
            rgba_bytes.extend_from_slice(&px.to_array());
        }
        let full = RgbaImage::from_raw(w as u32, h as u32, rgba_bytes)
            .ok_or_else(|| "Failed to convert egui ColorImage to RgbaImage".to_string())?;

        let crop_x = (12.0 * pixels_per_point).round() as u32;
        let crop_y = (12.0 * pixels_per_point).round() as u32;
        let target_w = ((scene.width * pixels_per_point).round() as u32)
            .max(1)
            .min(full.width().saturating_sub(crop_x));
        let target_h = ((scene.height * pixels_per_point).round() as u32)
            .max(1)
            .min(full.height().saturating_sub(crop_y));

        let cropped = DynamicImage::ImageRgba8(full).crop_imm(crop_x, crop_y, target_w, target_h);
        let path = self.out_dir.join(scene.filename);
        cropped
            .save(&path)
            .map_err(|e| format!("Failed to save {}: {e}", path.display()))?;
        Ok(path)
    }
}

impl eframe::App for PreviewRendererApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [16.0 / 255.0, 20.0 / 255.0, 30.0 / 255.0, 1.0]
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.fonts_configured {
            configure_fonts(ctx);
            self.fonts_configured = true;
        }

        if self.scene_idx >= PREVIEW_SCENES.len() {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }

        let captured_img: Option<Arc<egui::ColorImage>> = ctx.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                Event::Screenshot { image, .. } => Some(Arc::clone(image)),
                _ => None,
            })
        });

        if let Some(img) = captured_img {
            let scene = &PREVIEW_SCENES[self.scene_idx];
            let ppp = ctx.pixels_per_point();
            match self.save_color_image_cropped(&img, scene, ppp) {
                Ok(path) => {
                    info!("Saved UI preview {}", path.display());
                    self.saved_paths.push(path.display().to_string());
                }
                Err(err) => warn!("{err}"),
            }
            self.scene_idx += 1;
            self.frame_in_scene = 0;
            self.screenshot_requested = false;
            if self.scene_idx >= PREVIEW_SCENES.len() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
                return;
            }
        }

        let scene = &PREVIEW_SCENES[self.scene_idx];
        if self.applied_theme != Some(scene.theme) {
            self.palette = apply_theme_with_opacity(ctx, scene.theme, DEFAULT_GLASS_OPACITY);
            self.applied_theme = Some(scene.theme);
        }

        let fake_screen = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };

        let outer_bg = match UiThemeMode::from_str_lossy(scene.theme) {
            UiThemeMode::Obsidian => Color32::from_rgb(15, 20, 32),
            UiThemeMode::Porcelain => Color32::from_rgb(238, 243, 248),
            UiThemeMode::Sakura => Color32::from_rgb(214, 198, 218),
        };

        CentralPanel::default()
            .frame(Frame::NONE.fill(outer_bg).inner_margin(Margin::same(12)))
            .show(ctx, |ui| {
                let target_rect = Rect::from_min_size(
                    Pos2::new(12.0, 12.0),
                    Vec2::new(scene.width, scene.height),
                );
                let mut child = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(target_rect)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                child.set_clip_rect(target_rect);

                match scene.kind {
                    PreviewSceneKind::ObsidianPetPopover => {
                        paint_obsidian_wallpaper(child.painter(), target_rect);

                        // Top-right: real Obsidian Pet + horizontal 5-icon capsule
                        let pet_size = self.pet_obsidian.window_size();
                        let pet_rect = Rect::from_min_size(
                            Pos2::new(
                                target_rect.right() - pet_size.x - 18.0,
                                target_rect.top() + 14.0,
                            ),
                            pet_size,
                        );
                        let mut pet_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(pet_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.pet_obsidian.render(ctx, &mut pet_ui, fake_screen);

                        // Center: softly highlighted source lines + docked Obsidian popover below
                        let painter = child.painter();
                        let line1_rect = Rect::from_min_size(
                            Pos2::new(target_rect.left() + 216.0, target_rect.top() + 144.0),
                            Vec2::new(206.0, 28.0),
                        );
                        let line2_rect = Rect::from_min_size(
                            Pos2::new(target_rect.left() + 216.0, target_rect.top() + 174.0),
                            Vec2::new(346.0, 28.0),
                        );
                        let hl = Color32::from_rgba_premultiplied(54, 64, 82, 108);
                        painter.rect_filled(line1_rect, CornerRadius::same(5), hl);
                        painter.rect_filled(line2_rect, CornerRadius::same(5), hl);
                        painter.text(
                            Pos2::new(line1_rect.left() + 8.0, line1_rect.center().y),
                            Align2::LEFT_CENTER,
                            "Fluid desktop companion.",
                            font_regular(16.0),
                            Color32::from_rgb(240, 245, 252),
                        );
                        painter.text(
                            Pos2::new(line2_rect.left() + 8.0, line2_rect.center().y),
                            Align2::LEFT_CENTER,
                            "Keeps every line break clean and readable.",
                            font_regular(16.0),
                            Color32::from_rgb(240, 245, 252),
                        );

                        let pop_rect = Rect::from_min_size(
                            Pos2::new(target_rect.left() + 198.0, line2_rect.bottom() + 8.0),
                            Vec2::new(452.0, 240.0),
                        );
                        let mut pop_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(pop_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.popover.render(ctx, &mut pop_ui, &self.palette);
                    }
                    PreviewSceneKind::ObsidianLookup => {
                        paint_obsidian_wallpaper(child.painter(), target_rect);
                        let sheet = Rect::from_center_size(
                            target_rect.center(),
                            Vec2::new(550.0, 475.0),
                        );
                        let mut q_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(sheet)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.quick_lookup.render(ctx, &mut q_ui, &self.palette);
                    }
                    PreviewSceneKind::ObsidianSettings => {
                        paint_obsidian_wallpaper(child.painter(), target_rect);
                        let sheet = Rect::from_center_size(
                            target_rect.center(),
                            Vec2::new(760.0, 540.0),
                        );
                        let mut s_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(sheet)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.settings_obsidian.render(ctx, &mut s_ui, &self.palette);
                    }
                    PreviewSceneKind::PorcelainPetPopover => {
                        paint_porcelain_wallpaper(child.painter(), target_rect);

                        // Top-right: real Porcelain Pet + horizontal white 5-icon capsule
                        let pet_size = self.pet_porcelain.window_size();
                        let pet_rect = Rect::from_min_size(
                            Pos2::new(
                                target_rect.right() - pet_size.x - 18.0,
                                target_rect.top() + 14.0,
                            ),
                            pet_size,
                        );
                        let mut pet_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(pet_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.pet_porcelain.render(ctx, &mut pet_ui, fake_screen);

                        // Center: crisp pure-white simulated document card with Apple sky-blue selection
                        let painter = child.painter();
                        let doc_rect = Rect::from_min_size(
                            Pos2::new(target_rect.left() + 190.0, target_rect.top() + 128.0),
                            Vec2::new(470.0, 128.0),
                        );
                        painter.rect_filled(
                            doc_rect.translate(Vec2::new(0.0, 6.0)).expand(2.0),
                            CornerRadius::same(14),
                            Color32::from_rgba_unmultiplied(24, 38, 60, 18),
                        );
                        painter.rect_filled(doc_rect, CornerRadius::same(14), Color32::WHITE);
                        painter.rect_stroke(
                            doc_rect,
                            CornerRadius::same(14),
                            Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(190, 206, 224, 140)),
                            StrokeKind::Inside,
                        );

                        let l1 = Rect::from_min_size(
                            Pos2::new(doc_rect.left() + 30.0, doc_rect.top() + 32.0),
                            Vec2::new(204.0, 27.0),
                        );
                        let l2 = Rect::from_min_size(
                            Pos2::new(doc_rect.left() + 30.0, doc_rect.top() + 64.0),
                            Vec2::new(344.0, 27.0),
                        );
                        let sel_blue = Color32::from_rgb(206, 232, 255);
                        painter.rect_filled(l1, CornerRadius::same(4), sel_blue);
                        painter.rect_filled(l2, CornerRadius::same(4), sel_blue);
                        painter.text(
                            Pos2::new(l1.left() + 6.0, l1.center().y),
                            Align2::LEFT_CENTER,
                            "Fluid desktop companion.",
                            font_regular(16.0),
                            Color32::from_rgb(24, 30, 42),
                        );
                        painter.text(
                            Pos2::new(l2.left() + 6.0, l2.center().y),
                            Align2::LEFT_CENTER,
                            "Keeps every line break clean and readable.",
                            font_regular(16.0),
                            Color32::from_rgb(24, 30, 42),
                        );

                        let pop_rect = Rect::from_min_size(
                            Pos2::new(doc_rect.left() + 18.0, l2.bottom() + 8.0),
                            Vec2::new(440.0, 240.0),
                        );
                        let mut pop_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(pop_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.popover.render(ctx, &mut pop_ui, &self.palette);
                    }
                    PreviewSceneKind::PorcelainLookup => {
                        paint_porcelain_wallpaper(child.painter(), target_rect);
                        let sheet = Rect::from_center_size(
                            target_rect.center(),
                            Vec2::new(550.0, 475.0),
                        );
                        let mut q_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(sheet)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.quick_lookup.render(ctx, &mut q_ui, &self.palette);
                    }
                    PreviewSceneKind::PorcelainSettings => {
                        paint_porcelain_wallpaper(child.painter(), target_rect);
                        let sheet = Rect::from_center_size(
                            target_rect.center(),
                            Vec2::new(760.0, 540.0),
                        );
                        let mut s_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(sheet)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.settings_porcelain.render(ctx, &mut s_ui, &self.palette);
                    }
                    PreviewSceneKind::SakuraPetPopover => {
                        paint_sakura_wallpaper(child.painter(), target_rect);

                        // Left/center: warm ivory editorial reading notes card (`concept_c_pet_and_snip_popover.png`)
                        let painter = child.painter();
                        let card_rect = Rect::from_min_size(
                            Pos2::new(target_rect.left() + 116.0, target_rect.top() + 52.0),
                            Vec2::new(430.0, 448.0),
                        );
                        painter.rect_filled(
                            card_rect.translate(Vec2::new(0.0, 8.0)).expand(2.0),
                            CornerRadius::same(16),
                            Color32::from_rgba_unmultiplied(68, 44, 62, 26),
                        );
                        painter.rect_filled(
                            card_rect,
                            CornerRadius::same(16),
                            Color32::from_rgb(254, 250, 245),
                        );
                        painter.text(
                            Pos2::new(card_rect.left() + 34.0, card_rect.top() + 42.0),
                            Align2::LEFT_CENTER,
                            "READING NOTES",
                            font_regular(11.5),
                            Color32::from_rgb(162, 136, 134),
                        );
                        painter.text(
                            Pos2::new(card_rect.left() + 34.0, card_rect.top() + 72.0),
                            Align2::LEFT_CENTER,
                            "Quiet Tools for Daily Focus",
                            font_bold(22.0),
                            Color32::from_rgb(66, 46, 52),
                        );
                        painter.text(
                            Pos2::new(card_rect.left() + 34.0, card_rect.top() + 112.0),
                            Align2::LEFT_CENTER,
                            "Good desktop software stays gentle and light.",
                            font_regular(14.5),
                            Color32::from_rgb(94, 74, 80),
                        );

                        let hl1 = Rect::from_min_size(
                            Pos2::new(card_rect.left() + 30.0, card_rect.top() + 146.0),
                            Vec2::new(192.0, 26.0),
                        );
                        let hl2 = Rect::from_min_size(
                            Pos2::new(card_rect.left() + 30.0, card_rect.top() + 176.0),
                            Vec2::new(324.0, 26.0),
                        );
                        let blush_hl = Color32::from_rgb(249, 224, 220);
                        painter.rect_filled(hl1, CornerRadius::same(4), blush_hl);
                        painter.rect_filled(hl2, CornerRadius::same(4), blush_hl);
                        painter.text(
                            Pos2::new(hl1.left() + 6.0, hl1.center().y),
                            Align2::LEFT_CENTER,
                            "Fluid desktop companion.",
                            font_regular(15.0),
                            Color32::from_rgb(68, 44, 52),
                        );
                        painter.text(
                            Pos2::new(hl2.left() + 6.0, hl2.center().y),
                            Align2::LEFT_CENTER,
                            "Keeps every line break clean and readable.",
                            font_regular(15.0),
                            Color32::from_rgb(68, 44, 52),
                        );

                        // Top-right: real Sakura Pet medallion + sakura charm + vertical 5-icon dock
                        let pet_size = self.pet_sakura.window_size();
                        let pet_rect = Rect::from_min_size(
                            Pos2::new(
                                target_rect.right() - pet_size.x - 24.0,
                                target_rect.top() + 20.0,
                            ),
                            pet_size,
                        );
                        let mut pet_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(pet_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.pet_sakura.render(ctx, &mut pet_ui, fake_screen);

                        // Real Sakura careted blush popover docked cleanly below the highlighted lines
                        let pop_rect = Rect::from_min_size(
                            Pos2::new(card_rect.left() + 110.0, hl2.bottom() + 10.0),
                            Vec2::new(436.0, 220.0),
                        );
                        let mut pop_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(pop_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.popover.render(ctx, &mut pop_ui, &self.palette);
                    }
                    PreviewSceneKind::SakuraLookup => {
                        paint_sakura_wallpaper(child.painter(), target_rect);
                        let sheet = Rect::from_center_size(
                            target_rect.center(),
                            Vec2::new(550.0, 475.0),
                        );
                        let mut q_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(sheet)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.quick_lookup.render(ctx, &mut q_ui, &self.palette);
                    }
                    PreviewSceneKind::SakuraSnipLive => {
                        // 1. Simulated `Quiet Design Journal` document card (`concept_c_snip_and_live.png`)
                        let painter = child.painter();
                        painter.rect_filled(target_rect, CornerRadius::ZERO, Color32::from_rgb(76, 66, 98));

                        let app_window = Rect::from_min_max(
                            Pos2::new(target_rect.left() + 92.0, target_rect.top() + 36.0),
                            Pos2::new(target_rect.right() - 92.0, target_rect.bottom()),
                        );
                        painter.rect_filled(
                            app_window,
                            CornerRadius {
                                nw: 14,
                                ne: 14,
                                sw: 0,
                                se: 0,
                            },
                            Color32::from_rgb(200, 196, 208),
                        );

                        let sheet = Rect::from_min_max(
                            Pos2::new(target_rect.left() + 190.0, target_rect.top() + 58.0),
                            Pos2::new(target_rect.right() - 190.0, target_rect.bottom()),
                        );
                        painter.rect_filled(
                            sheet,
                            CornerRadius {
                                nw: 10,
                                ne: 10,
                                sw: 0,
                                se: 0,
                            },
                            Color32::from_rgb(252, 249, 245),
                        );
                        painter.text(
                            Pos2::new(sheet.left() + 56.0, sheet.top() + 46.0),
                            Align2::LEFT_CENTER,
                            "Quiet Design Journal",
                            font_bold(23.0),
                            Color32::from_rgb(44, 36, 48),
                        );
                        // Subtle placeholder document lines above & below the cutout
                        let line_col = Color32::from_rgb(220, 214, 222);
                        for (dx, dy, lw) in [
                            (56.0, 74.0, 340.0),
                            (56.0, 88.0, 310.0),
                            (56.0, 102.0, 276.0),
                            (56.0, 304.0, 232.0),
                            (56.0, 320.0, 214.0),
                            (56.0, 364.0, 150.0),
                            (56.0, 380.0, 342.0),
                        ] {
                            painter.rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(sheet.left() + dx, sheet.top() + dy),
                                    Vec2::new(lw, 6.0),
                                ),
                                CornerRadius::same(3),
                                line_col,
                            );
                        }

                        // Target cutout text (matches exact Win32 snip cutout `420 × 128`!)
                        let sel = (230i32, 186i32, 650i32, 314i32);
                        let cutout_rect = Rect::from_min_max(
                            Pos2::new(target_rect.left() + sel.0 as f32, target_rect.top() + sel.1 as f32),
                            Pos2::new(target_rect.left() + sel.2 as f32, target_rect.top() + sel.3 as f32),
                        );
                        painter.rect_filled(cutout_rect, CornerRadius::same(2), Color32::from_rgb(255, 252, 248));
                        painter.text(
                            Pos2::new(cutout_rect.left() + 26.0, cutout_rect.top() + 50.0),
                            Align2::LEFT_CENTER,
                            "Design feels effortless when every quiet detail",
                            FontId::proportional(16.0),
                            Color32::from_rgb(36, 30, 42),
                        );
                        painter.text(
                            Pos2::new(cutout_rect.left() + 26.0, cutout_rect.top() + 76.0),
                            Align2::LEFT_CENTER,
                            "serves your daily focus and clarity.",
                            FontId::proportional(16.0),
                            Color32::from_rgb(36, 30, 42),
                        );

                        // 2. Real Win32 UpdateLayeredWindow(ULW_ALPHA) Sakura Snip Overlay frame
                        let snip_tex = self.ensure_sakura_snip_texture(
                            ctx,
                            scene.width as usize,
                            scene.height as usize,
                            sel,
                        );
                        Image::new(&snip_tex).paint_at(&child, target_rect);

                        // 3. Real Sakura Live Subtitle Bar cleanly centered on 1 sleek line (760px bar + 24px shadow pad)
                        let live_container_w = 784.0_f32;
                        let live_left = target_rect.center().x - live_container_w * 0.5;
                        let live_full = Rect::from_min_size(
                            Pos2::new(live_left, target_rect.bottom() - 160.0),
                            Vec2::new(live_container_w, 156.0),
                        );
                        let bar_clip = Rect::from_min_max(
                            Pos2::new(target_rect.left(), target_rect.bottom() - 78.0),
                            target_rect.max,
                        );
                        let mut live_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(live_full)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        live_ui.set_clip_rect(bar_clip);
                        let _ = self.live_box_sakura.render(ctx, &mut live_ui, &self.palette);
                    }
                }
            });

        self.frame_in_scene += 1;
        // Let entrance animations settle (~14 frames) before capturing crisp final screenshot
        if self.frame_in_scene >= 14 && !self.screenshot_requested {
            self.screenshot_requested = true;
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(UserData::default()));
        } else if self.frame_in_scene > 80 {
            warn!(
                "Timed out waiting for screenshot event on {}; advancing",
                scene.filename
            );
            self.scene_idx += 1;
            self.frame_in_scene = 0;
            self.screenshot_requested = false;
        }

        ctx.request_repaint();
    }
}

fn paint_mesh_wallpaper(
    painter: &egui::Painter,
    rect: Rect,
    base: Color32,
    sample_rgb: impl Fn(f32, f32) -> (f32, f32, f32),
) {
    painter.rect_filled(rect, CornerRadius::ZERO, base);

    let clipped = painter.with_clip_rect(rect);
    let cols = 20usize;
    let rows = 14usize;
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.reserve((cols + 1) * (rows + 1));

    for ry in 0..=rows {
        let v = ry as f32 / rows as f32;
        let y = rect.top() + rect.height() * v;
        for rx in 0..=cols {
            let u = rx as f32 / cols as f32;
            let x = rect.left() + rect.width() * u;
            let (r, g, b) = sample_rgb(u, v);
            mesh.vertices.push(egui::epaint::Vertex {
                pos: Pos2::new(x, y),
                uv: egui::epaint::WHITE_UV,
                color: Color32::from_rgb(
                    r.clamp(0.0, 255.0).round() as u8,
                    g.clamp(0.0, 255.0).round() as u8,
                    b.clamp(0.0, 255.0).round() as u8,
                ),
            });
        }
    }

    let stride = (cols + 1) as u32;
    for ry in 0..rows as u32 {
        for rx in 0..cols as u32 {
            let i00 = ry * stride + rx;
            let i10 = i00 + 1;
            let i01 = i00 + stride;
            let i11 = i01 + 1;
            mesh.add_triangle(i00, i10, i11);
            mesh.add_triangle(i00, i11, i01);
        }
    }

    clipped.add(egui::Shape::mesh(mesh));
}

/// Moody twilight slate-indigo dusk wallpaper for `Obsidian Frost` previews.
fn paint_obsidian_wallpaper(painter: &egui::Painter, rect: Rect) {
    paint_mesh_wallpaper(painter, rect, Color32::from_rgb(13, 18, 28), |u, v| {
        let mist1 = (-(((u - 0.34).powi(2) * 1.9) + ((v - 0.42).powi(2) * 3.8))).exp();
        let mist2 = (-(((u - 0.78).powi(2) * 2.2) + ((v - 0.34).powi(2) * 3.0))).exp();
        let depth = (1.0 - v * 0.48).clamp(0.38, 1.0);
        let r = (13.0 + mist1 * 30.0 + mist2 * 22.0) * depth;
        let g = (19.0 + mist1 * 38.0 + mist2 * 30.0) * depth;
        let b = (32.0 + mist1 * 54.0 + mist2 * 46.0) * depth;
        (r, g, b)
    });
}

/// Bright airy warm-pearl-to-ice-blue silk wallpaper for `Porcelain Milk` previews.
fn paint_porcelain_wallpaper(painter: &egui::Painter, rect: Rect) {
    paint_mesh_wallpaper(painter, rect, Color32::from_rgb(242, 245, 249), |u, v| {
        let warm = (-(((u - 0.14).powi(2) * 1.6) + ((v - 0.24).powi(2) * 1.8))).exp();
        let cool = (-(((u - 0.86).powi(2) * 1.5) + ((v - 0.74).powi(2) * 1.6))).exp();
        let r = 242.0 + warm * 10.0 - cool * 18.0;
        let g = 244.0 + warm * 6.0 - cool * 6.0;
        let b = 248.0 - warm * 6.0 + cool * 6.0;
        (r, g, b)
    });
}

/// Dreamy pastel periwinkle-lavender-to-peach-blush wallpaper for `Sakura Atelier` previews.
fn paint_sakura_wallpaper(painter: &egui::Painter, rect: Rect) {
    paint_mesh_wallpaper(painter, rect, Color32::from_rgb(212, 198, 222), |u, v| {
        let peri = (-(((u - 0.14).powi(2) * 1.5) + ((v - 0.22).powi(2) * 1.6))).exp();
        let peach = (-(((u - 0.86).powi(2) * 1.4) + ((v - 0.76).powi(2) * 1.5))).exp();
        let glow = (-(((u - 0.50).powi(2) * 2.2) + ((v - 0.36).powi(2) * 2.4))).exp();
        let r = 198.0 - peri * 28.0 + peach * 48.0 + glow * 16.0;
        let g = 184.0 - peri * 10.0 + peach * 22.0 + glow * 14.0;
        let b = 212.0 + peri * 18.0 - peach * 10.0 + glow * 12.0;
        (r, g, b)
    });
}

fn render_egui_ui_previews(out_dir: &Path) -> Result<Vec<String>, String> {
    let out_dir_buf = out_dir.to_path_buf();
    let expected_paths: Vec<String> = PREVIEW_SCENES
        .iter()
        .map(|s| out_dir_buf.join(s.filename).display().to_string())
        .collect();

    let native_options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Pili Preview Renderer")
            .with_decorations(false)
            .with_inner_size(vec2(960.0, 680.0))
            .with_resizable(false),
        ..Default::default()
    };

    eframe::run_native(
        "Pili Preview Renderer",
        native_options,
        Box::new(move |_cc| Ok(Box::new(PreviewRendererApp::new(out_dir_buf)))),
    )
    .map_err(|e| format!("eframe preview renderer failed: {e}"))?;

    let existing = expected_paths
        .into_iter()
        .filter(|p| Path::new(p).exists())
        .collect();
    Ok(existing)
}

#[cfg(target_os = "windows")]
fn show_windows_error_box(title: &str, message: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};

    let title_w: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    let msg_w: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: Valid null-terminated UTF-16 strings passed to `MessageBoxW`.
    unsafe {
        let _ = MessageBoxW(
            HWND::default(),
            PCWSTR(msg_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

#[cfg(not(target_os = "windows"))]
fn show_windows_error_box(_title: &str, _message: &str) {}

fn launch_desktop_pet(
    launch_options: AppLaunchOptions,
    initial_pos: Pos2,
    initial_size: Vec2,
    icon_rgba: Vec<u8>,
    icon_w: u32,
    icon_h: u32,
    transparent: bool,
) -> Result<(), eframe::Error> {
    let native_options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Pili Translator")
            .with_decorations(false)
            .with_transparent(transparent)
            .with_always_on_top()
            .with_visible(true)
            .with_resizable(false)
            .with_taskbar(false)
            .with_position(initial_pos)
            .with_inner_size(initial_size)
            .with_icon(egui::IconData {
                rgba: icon_rgba,
                width: icon_w,
                height: icon_h,
            }),
        ..Default::default()
    };

    eframe::run_native(
        "Pili Translator",
        native_options,
        Box::new(move |cc| {
            let mut app = PiliApp::new(launch_options).map_err(std::io::Error::other)?;
            app.setup_egui_context(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

fn main() -> ExitCode {
    enable_windows_dpi_awareness();

    let args = match parse_cli_args() {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("Error: {err}");
            return ExitCode::from(2);
        }
    };

    if args.help {
        print_help();
        return ExitCode::SUCCESS;
    }

    let is_gui = !args.smoke_test && args.render_previews.is_none();
    init_logging(args.debug, is_gui);

    if args.smoke_test {
        return match run_smoke_test(&args) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Smoke test failed: {err}");
                ExitCode::FAILURE
            }
        };
    }

    if let Some(dir) = &args.render_previews {
        return match run_render_previews(dir) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("Render previews failed: {err}");
                ExitCode::FAILURE
            }
        };
    }

    // Prevent duplicate tray icons when the user double-clicks the executable twice;
    // instead, bring the already-running Pili pet straight onto the visible screen.
    let _single_instance = match acquire_single_instance_guard() {
        Some(guard) => guard,
        None => {
            info!("Another Pili Translator instance is already running; signaled it to surface.");
            return ExitCode::SUCCESS;
        }
    };

    let launch_options = AppLaunchOptions {
        skin_override: args.skin,
        no_hotkeys: args.no_hotkeys,
        config_path: args.config,
        db_path: None,
        headless: false,
    };

    // Precompute exact logical initial placement & tray icon before creating the OS window.
    let cfg_mgr = ConfigManager::new(launch_options.config_path.clone());
    let mut pre_cfg = cfg_mgr.load();
    pre_cfg.clamp_glass_opacity();
    if let Some(skin) = &launch_options.skin_override {
        let trimmed = skin.trim();
        if !trimmed.is_empty() {
            pre_cfg.pet_skin = trimmed.to_string();
        }
    }
    let logical_bounds = ScreenCapture::primary_screen_logical_rect();
    let mut pre_pet = PetController::new(&pre_cfg);
    pre_pet.set_theme(&pre_cfg.theme, pre_cfg.glass_opacity);
    pre_pet.show_toast("Pili sẵn sàng — Kéo thả tự do • Alt+Q khoanh dịch!", 4.5);
    if pre_pet.has_initialized_pos() {
        pre_pet.clamp_to_bounds(logical_bounds);
    } else {
        pre_pet.reset_to_visible_spot(logical_bounds);
    }
    let initial_pos = Pos2::new(pre_pet.pos_x, pre_pet.pos_y);
    let initial_size = pre_pet.window_size();
    let (icon_rgba, icon_w, icon_h) = pre_pet.sprites().get_tray_icon_rgba();
    info!(
        "Launching Pili Translator: theme={}, logical_bounds={:?}, scale={:.2}, initial_pos=({:.1}, {:.1}), size=({:.1}, {:.1})",
        pre_cfg.theme,
        logical_bounds,
        ScreenCapture::primary_scale_factor(),
        initial_pos.x,
        initial_pos.y,
        initial_size.x,
        initial_size.y
    );

    let first_attempt = launch_desktop_pet(
        launch_options.clone(),
        initial_pos,
        initial_size,
        icon_rgba.clone(),
        icon_w,
        icon_h,
        true,
    );

    if let Err(err) = first_attempt {
        warn!("Transparent OpenGL window init failed ({err}); retrying without transparency...");
        if let Err(fallback_err) = launch_desktop_pet(
            launch_options,
            initial_pos,
            initial_size,
            icon_rgba,
            icon_w,
            icon_h,
            false,
        ) {
            error!("eframe exited with error: {fallback_err}");
            eprintln!("eframe exited with error: {fallback_err}");
            let log_hint = pili_log_path()
                .map(|p| format!("\n\nChi tiết log: {}", p.display()))
                .unwrap_or_default();
            show_windows_error_box(
                "Pili Translator — Lỗi khởi động giao diện",
                &format!(
                    "Không thể khởi tạo cửa sổ đồ họa OpenGL cho Pili:\n{fallback_err}{log_hint}"
                ),
            );
            return ExitCode::FAILURE;
        }
    }

    ExitCode::SUCCESS
}
