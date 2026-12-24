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
    vec2, CentralPanel, Color32, ColorImage, Context, Event, Frame, Image, Margin, Pos2, Rect,
    TextureHandle, TextureOptions, UserData, Vec2, ViewportBuilder, ViewportCommand,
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
};
use pili_translator::ocr::OcrManager;
use pili_translator::platform::win32_snip::render_liquid_glass_snip_frame;
use pili_translator::platform::{
    acquire_single_instance_guard, enable_windows_dpi_awareness, ScreenCapture,
};
use pili_translator::storage::HistoryStore;
use pili_translator::translators::TranslationManager;
use pili_translator::tts::TtsEngine;
use pili_translator::ui::{
    apply_theme, configure_fonts, LiveBoxState, PetController, QuickInputState, ResultBubbleState,
    SettingsDialogState, SettingsTab, ThemePalette,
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
                    .ok_or_else(|| "--skin requires a skin name (e.g. mochi_cat)".to_string())?;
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
    --render-previews <dir>   Export high-DPI sprite sheets & egui UI panel PNGs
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
/// renders real `egui` UI panel screenshots (when a graphical / Xvfb display is present).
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

    // 2. Render real egui UI panel screenshots if a graphical display (or Xvfb) is available
    if has_graphical_display() {
        info!(
            "Graphical display detected; rendering real egui UI panel PNGs to {}",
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

#[derive(Debug, Clone, Copy)]
enum PreviewSceneKind {
    Win32LiquidSnip,
    PetWlopDock,
    QuickLookupViEn,
    DockedSnipPopover,
    ResultBubble,
    SettingsPetGallery,
    SettingsAzure,
    LiveSubtitleBox,
}

struct PreviewSceneSpec {
    kind: PreviewSceneKind,
    filename: &'static str,
    width: f32,
    height: f32,
}

const PREVIEW_SCENES: &[PreviewSceneSpec] = &[
    PreviewSceneSpec {
        kind: PreviewSceneKind::Win32LiquidSnip,
        filename: "ui_win32_liquid_snip.png",
        width: 680.0,
        height: 400.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::PetWlopDock,
        filename: "ui_pet_wlop_dock.png",
        width: 372.0,
        height: 195.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::QuickLookupViEn,
        filename: "ui_quick_lookup_vi_en.png",
        width: 520.0,
        height: 485.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::DockedSnipPopover,
        filename: "ui_docked_snip_popover.png",
        width: 560.0,
        height: 345.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::ResultBubble,
        filename: "ui_result_bubble.png",
        width: 540.0,
        height: 470.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::SettingsPetGallery,
        filename: "ui_settings_pet_gallery.png",
        width: 740.0,
        height: 680.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::SettingsAzure,
        filename: "ui_settings_azure.png",
        width: 740.0,
        height: 680.0,
    },
    PreviewSceneSpec {
        kind: PreviewSceneKind::LiveSubtitleBox,
        filename: "ui_live_subtitle_box.png",
        width: 620.0,
        height: 340.0,
    },
];

struct PreviewRendererApp {
    out_dir: PathBuf,
    scene_idx: usize,
    frame_in_scene: u32,
    screenshot_requested: bool,
    fonts_configured: bool,
    palette: ThemePalette,
    win32_snip_texture: Option<TextureHandle>,
    pet_preview: PetController,
    quick_lookup: QuickInputState,
    compact_bubble: ResultBubbleState,
    bubble: ResultBubbleState,
    live_box: LiveBoxState,
    settings_pet: SettingsDialogState,
    settings_azure: SettingsDialogState,
    saved_paths: Vec<String>,
}

impl PreviewRendererApp {
    fn new(out_dir: PathBuf) -> Self {
        let cfg = AppConfig {
            azure_translator_key: "demo-azure-f0-key-2m-chars".to_string(),
            azure_translator_region: "southeastasia".to_string(),
            pet_skin: "wlop_1".to_string(),
            pet_size: 74,
            ..Default::default()
        };

        // 1. Cute Compact WLOP Pet Charm + Soft Frosted Quick-Action Pill Dock (zero giant bubble!)
        let mut pet_preview = PetController::new(&cfg);
        pet_preview.quick_bar_open = true;
        let fake_screen = ScreenRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        for _ in 0..35 {
            pet_preview.tick(0.016, fake_screen);
        }
        let mini_avatar = pet_preview.sprites().get_mini_avatar_image(44);

        // 2. Interactive Quick Lookup (Việt → Anh) sample with inline result + alternatives!
        let mut quick_lookup = QuickInputState::new("vi");
        quick_lookup.open_fresh();
        quick_lookup.text = "tận tâm".to_string();
        quick_lookup.set_result(
            TranslationResult {
                source_text: "tận tâm".to_string(),
                translated_text: "dedicated".to_string(),
                source_lang: "vi".to_string(),
                target_lang: "en".to_string(),
                engine: "azure_translator".to_string(),
                transliteration: "/ˈdɛd.ɪ.keɪ.tɪd/".to_string(),
                dictionary: Some(DictionaryEntry {
                    word: "dedicated".to_string(),
                    phonetic: "/ˈdɛd.ɪ.keɪ.tɪd/".to_string(),
                    audio_url: String::new(),
                    meanings: vec![DictionaryMeaning {
                        part_of_speech: "adjective".to_string(),
                        definitions: vec![
                            "Devoted to a task or purpose; giving a lot of time and effort."
                                .to_string(),
                            "Wholeheartedly committed to helping others.".to_string(),
                        ],
                        examples: vec![],
                        synonyms: vec![],
                    }],
                }),
                from_cache: false,
                is_code: false,
                duration_ms: 54.0,
                alternatives: vec![
                    "devoted".to_string(),
                    "wholehearted".to_string(),
                    "conscientious".to_string(),
                    "committed".to_string(),
                ],
                error: None,
            },
            Some(9),
        );

        // 3. Compact docked-below translation popover preview preserving multi-line formatting!
        let compact_result = TranslationResult {
            source_text: "Fluid desktop companion.\nKeeps every line break clean and readable."
                .to_string(),
            translated_text:
                "Trợ lý màn hình gọn gàng, dễ thương.\nGiữ nguyên từng dòng xuống hàng rõ ràng, không dính chữ."
                    .to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            engine: "azure_translator".to_string(),
            transliteration: String::new(),
            dictionary: None,
            from_cache: false,
            is_code: false,
            duration_ms: 68.0,
            alternatives: vec![],
            error: None,
        };
        let mut compact_bubble = ResultBubbleState::new();
        compact_bubble.set_avatar_image(mini_avatar.clone());
        compact_bubble.show_result(
            compact_result,
            Some(2),
            false,
            Some(ScreenRect {
                x: 24,
                y: 20,
                width: 480,
                height: 62,
            }),
        );

        // 4. Rich Dictionary ResultBubble sample with Vietnamese diacritics + IPA
        let dict_entry = DictionaryEntry {
            word: "serendipity".to_string(),
            phonetic: "/ˌsɛr.ənˈdɪp.ɪ.ti/".to_string(),
            audio_url: "https://api.dictionaryapi.dev/media/pronunciations/en/serendipity-us.mp3"
                .to_string(),
            meanings: vec![DictionaryMeaning {
                part_of_speech: "noun".to_string(),
                definitions: vec![
                    "The occurrence of finding valuable or agreeable things not sought for."
                        .to_string(),
                    "Sự tình cờ may mắn khi phát hiện ra điều tốt đẹp ngoài mong đợi.".to_string(),
                ],
                examples: vec![
                    "Meeting you at that bookshop in Đà Lạt was pure serendipity.".to_string(),
                ],
                synonyms: vec![
                    "fortuity".to_string(),
                    "providence".to_string(),
                    "chance".to_string(),
                ],
            }],
        };

        let sample_translation = TranslationResult {
            source_text: "serendipity".to_string(),
            translated_text:
                "Sự tình cờ may mắn — khám phá bất ngờ tuyệt vời (đầy đủ dấu tiếng Việt: ă â đ ê ô ơ ư)"
                    .to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            engine: "azure_translator".to_string(),
            transliteration: "/ˌsɛr.ənˈdɪp.ɪ.ti/".to_string(),
            dictionary: Some(dict_entry),
            from_cache: false,
            is_code: false,
            duration_ms: 84.0,
            alternatives: vec![
                "duyên may bất ngờ".to_string(),
                "phát hiện tình cờ".to_string(),
            ],
            error: None,
        };

        let mut bubble = ResultBubbleState::new();
        bubble.set_avatar_image(mini_avatar);
        bubble.show_result(
            sample_translation,
            Some(1),
            true,
            Some(ScreenRect {
                x: 120,
                y: 120,
                width: 320,
                height: 90,
            }),
        );

        // 5. LiveSubtitleBox sample
        let mut live_box = LiveBoxState::new();
        live_box.show();
        live_box.set_subtitle(
            "Xin chào! Khung phụ đề trực tiếp đang dịch siêu mượt 60fps với tiếng Việt sắc nét.",
            "Hello! The live subtitle box is translating smoothly at 60fps.",
            "azure_translator",
        );

        // 6. SettingsDialog — Pet Tab showcasing 8-portrait WLOP Avatar Gallery
        let mut settings_pet = SettingsDialogState::new(&cfg);
        settings_pet.open_with(&cfg);
        settings_pet.active_tab = SettingsTab::Pet;

        // 7. SettingsDialog — Azure Free F0 tab
        let mut settings_azure = SettingsDialogState::new(&cfg);
        settings_azure.open_with(&cfg);
        settings_azure.active_tab = SettingsTab::EnginesAndOcr;
        settings_azure.set_azure_test_result(
            true,
            "Kết nối Microsoft Azure Translator Free F0 thành công (southeastasia)!",
        );

        Self {
            out_dir,
            scene_idx: 0,
            frame_in_scene: 0,
            screenshot_requested: false,
            fonts_configured: false,
            palette: ThemePalette::for_theme("dark"),
            win32_snip_texture: None,
            pet_preview,
            quick_lookup,
            compact_bubble,
            bubble,
            live_box,
            settings_pet,
            settings_azure,
            saved_paths: Vec::new(),
        }
    }

    fn ensure_win32_snip_texture(&mut self, ctx: &Context, w: usize, h: usize) -> TextureHandle {
        if let Some(tex) = &self.win32_snip_texture {
            return tex.clone();
        }
        let mut bgra = vec![0u32; w * h];
        render_liquid_glass_snip_frame(
            &mut bgra,
            w,
            h,
            Some((64, 146, 588, 224)),
            (w / 2) as i32,
            18,
            1.0,
        );
        let mut premul_rgba = Vec::with_capacity(w * h * 4);
        for px in bgra {
            let [b, g, r, a] = px.to_le_bytes();
            premul_rgba.extend_from_slice(&[r, g, b, a]);
        }
        let img = ColorImage::from_rgba_premultiplied([w, h], &premul_rgba);
        let tex = ctx.load_texture("pili_preview_win32_snip", img, TextureOptions::LINEAR);
        self.win32_snip_texture = Some(tex.clone());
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

        let pad = 24.0;
        let target_w = (((scene.width + pad) * pixels_per_point).round() as u32)
            .max(1)
            .min(full.width());
        let target_h = (((scene.height + pad) * pixels_per_point).round() as u32)
            .max(1)
            .min(full.height());

        let cropped = DynamicImage::ImageRgba8(full).crop_imm(0, 0, target_w, target_h);
        let path = self.out_dir.join(scene.filename);
        cropped
            .save(&path)
            .map_err(|e| format!("Failed to save {}: {e}", path.display()))?;
        Ok(path)
    }
}

impl eframe::App for PreviewRendererApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [20.0 / 255.0, 18.0 / 255.0, 28.0 / 255.0, 1.0]
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        if !self.fonts_configured {
            configure_fonts(ctx);
            self.palette = apply_theme(ctx, "dark");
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
        let backdrop = Color32::from_rgb(20, 18, 28);

        CentralPanel::default()
            .frame(Frame::NONE.fill(backdrop).inner_margin(Margin::same(12)))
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
                    PreviewSceneKind::Win32LiquidSnip => {
                        // Simulated bright desktop browser article underneath the native Win32
                        // UpdateLayeredWindow(ULW_ALPHA) soft sakura snip overlay
                        let painter = child.painter();
                        painter.rect_filled(
                            target_rect,
                            egui::CornerRadius::same(12),
                            Color32::from_rgb(248, 246, 252),
                        );
                        let chrome = Rect::from_min_size(
                            target_rect.min,
                            Vec2::new(target_rect.width(), 38.0),
                        );
                        painter.rect_filled(
                            chrome,
                            egui::CornerRadius {
                                nw: 12,
                                ne: 12,
                                sw: 0,
                                se: 0,
                            },
                            Color32::from_rgb(236, 232, 244),
                        );
                        painter.text(
                            Pos2::new(target_rect.left() + 18.0, target_rect.top() + 19.0),
                            egui::Align2::LEFT_CENTER,
                            "● ● ●   docs.microsoft.com/en-us/azure/ai-services/translator",
                            egui::FontId::proportional(12.5),
                            Color32::from_rgb(86, 78, 108),
                        );
                        painter.text(
                            Pos2::new(target_rect.left() + 68.0, target_rect.top() + 88.0),
                            egui::Align2::LEFT_CENTER,
                            "Azure AI Translator — Instant Neural Translation",
                            egui::FontId::proportional(20.0),
                            Color32::from_rgb(36, 30, 50),
                        );
                        painter.text(
                            Pos2::new(target_rect.left() + 68.0, target_rect.top() + 122.0),
                            egui::Align2::LEFT_CENTER,
                            "Build fast, accurate multilingual desktop workflows with zero lag.",
                            egui::FontId::proportional(13.5),
                            Color32::from_rgb(92, 84, 114),
                        );
                        let quote_rect = Rect::from_min_max(
                            Pos2::new(target_rect.left() + 72.0, target_rect.top() + 154.0),
                            Pos2::new(target_rect.left() + 580.0, target_rect.top() + 216.0),
                        );
                        painter.rect_filled(
                            quote_rect,
                            egui::CornerRadius::same(8),
                            Color32::from_rgb(246, 236, 244),
                        );
                        painter.text(
                            Pos2::new(quote_rect.left() + 14.0, quote_rect.top() + 20.0),
                            egui::Align2::LEFT_CENTER,
                            "Fluid desktop companion with instant flash-free screen translation.",
                            egui::FontId::proportional(14.5),
                            Color32::from_rgb(34, 28, 48),
                        );
                        painter.text(
                            Pos2::new(quote_rect.left() + 14.0, quote_rect.top() + 44.0),
                            egui::Align2::LEFT_CENTER,
                            "Native Win32 UpdateLayeredWindow keeps the live desktop 100% visible.",
                            egui::FontId::proportional(13.5),
                            Color32::from_rgb(76, 66, 98),
                        );
                        painter.text(
                            Pos2::new(target_rect.left() + 68.0, target_rect.top() + 278.0),
                            egui::Align2::LEFT_CENTER,
                            "Free F0 tier includes 2,000,000 characters per month across 100+ languages.",
                            egui::FontId::proportional(13.5),
                            Color32::from_rgb(88, 80, 108),
                        );
                        painter.text(
                            Pos2::new(target_rect.left() + 68.0, target_rect.top() + 308.0),
                            egui::Align2::LEFT_CENTER,
                            "Supports automatic language detection, bilingual dictionary IPA & instant TTS.",
                            egui::FontId::proportional(13.5),
                            Color32::from_rgb(88, 80, 108),
                        );

                        let snip_tex = self.ensure_win32_snip_texture(
                            ctx,
                            scene.width as usize,
                            scene.height as usize,
                        );
                        Image::new(&snip_tex).paint_at(&child, target_rect);
                    }
                    PreviewSceneKind::PetWlopDock => {
                        paint_aurora_wallpaper(child.painter(), target_rect, 16.0);
                        let fake_screen = ScreenRect {
                            x: 0,
                            y: 0,
                            width: 1920,
                            height: 1080,
                        };
                        child.add_space(24.0);
                        let _ = self.pet_preview.render(ctx, &mut child, fake_screen);
                    }
                    PreviewSceneKind::QuickLookupViEn => {
                        paint_aurora_wallpaper(child.painter(), target_rect, 16.0);
                        let inner = target_rect.shrink(10.0);
                        let mut q_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(inner)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.quick_lookup.render(ctx, &mut q_ui, &self.palette);
                    }
                    PreviewSceneKind::DockedSnipPopover => {
                        // Simulated multi-line selected text on top + soft glass popover docked right below
                        paint_aurora_wallpaper(child.painter(), target_rect, 16.0);
                        let painter = child.painter();
                        let sel_rect = Rect::from_min_size(
                            Pos2::new(target_rect.left() + 20.0, target_rect.top() + 18.0),
                            Vec2::new(516.0, 62.0),
                        );
                        painter.rect_filled(
                            sel_rect,
                            egui::CornerRadius::same(10),
                            Color32::from_rgba_unmultiplied(255, 246, 252, 18),
                        );
                        painter.rect_stroke(
                            sel_rect,
                            egui::CornerRadius::same(10),
                            egui::Stroke::new(
                                1.4_f32,
                                Color32::from_rgba_unmultiplied(244, 158, 190, 210),
                            ),
                            egui::StrokeKind::Outside,
                        );
                        painter.text(
                            Pos2::new(sel_rect.left() + 14.0, sel_rect.top() + 21.0),
                            egui::Align2::LEFT_CENTER,
                            "Fluid desktop companion.",
                            egui::FontId::proportional(14.0),
                            Color32::from_rgb(249, 246, 253),
                        );
                        painter.text(
                            Pos2::new(sel_rect.left() + 14.0, sel_rect.top() + 44.0),
                            egui::Align2::LEFT_CENTER,
                            "Keeps every line break clean and readable.",
                            egui::FontId::proportional(14.0),
                            Color32::from_rgb(220, 214, 236),
                        );
                        let bubble_rect = Rect::from_min_size(
                            Pos2::new(sel_rect.left(), sel_rect.bottom() + 10.0),
                            Vec2::new(516.0, 236.0),
                        );
                        let mut b_ui = child.new_child(
                            egui::UiBuilder::new()
                                .max_rect(bubble_rect)
                                .layout(egui::Layout::top_down(egui::Align::Min)),
                        );
                        let _ = self.compact_bubble.render(ctx, &mut b_ui, &self.palette);
                    }
                    PreviewSceneKind::ResultBubble => {
                        paint_aurora_wallpaper(child.painter(), target_rect, 16.0);
                        let _ = self.bubble.render(ctx, &mut child, &self.palette);
                    }
                    PreviewSceneKind::SettingsPetGallery => {
                        let _ = self.settings_pet.render(ctx, &mut child, &self.palette);
                    }
                    PreviewSceneKind::SettingsAzure => {
                        let _ = self.settings_azure.render(ctx, &mut child, &self.palette);
                    }
                    PreviewSceneKind::LiveSubtitleBox => {
                        paint_aurora_wallpaper(child.painter(), target_rect, 14.0);
                        let painter = child.painter();
                        painter.text(
                            Pos2::new(target_rect.center().x, target_rect.top() + 86.0),
                            egui::Align2::CENTER_CENTER,
                            "Simulated Video / Game Subtitle Area",
                            egui::FontId::proportional(15.0),
                            Color32::from_rgba_unmultiplied(242, 236, 252, 168),
                        );
                        let _ = self.live_box.render(ctx, &mut child, &self.palette);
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

/// Paints a cozy soft-dusk lavender-sakura mesh wallpaper backdrop for UI preview scenes
/// (zero banding!) so Soft Frosted Pastel Glass cards look calm and inviting.
fn paint_aurora_wallpaper(painter: &egui::Painter, rect: Rect, radius: f32) {
    let cr = egui::CornerRadius::same(radius.round() as u8);
    painter.rect_filled(rect, cr, Color32::from_rgb(28, 24, 40));

    let clipped = painter.with_clip_rect(rect);
    let cols = 16usize;
    let rows = 10usize;
    let mut mesh = egui::epaint::Mesh::default();
    mesh.vertices.reserve((cols + 1) * (rows + 1));

    for ry in 0..=rows {
        let v = ry as f32 / rows as f32;
        let y = rect.top() + rect.height() * v;
        for rx in 0..=cols {
            let u = rx as f32 / cols as f32;
            let x = rect.left() + rect.width() * u;

            // Soft pastel twilight lobes (dusty rose, warm lavender, twilight indigo)
            let d1 = ((u - 0.20).powi(2) * 2.0 + (v - 0.24).powi(2) * 2.2).min(10.0);
            let lobe1 = (-d1 * 2.0).exp();

            let d2 = ((u - 0.82).powi(2) * 2.0 + (v - 0.30).powi(2) * 2.2).min(10.0);
            let lobe2 = (-d2 * 2.0).exp();

            let d3 = ((u - 0.50).powi(2) * 1.9 + (v - 0.86).powi(2) * 2.2).min(10.0);
            let lobe3 = (-d3 * 1.9).exp();

            let r = 32.0 + lobe1 * 72.0 + lobe2 * 44.0 + lobe3 * 54.0;
            let g = 28.0 + lobe1 * 40.0 + lobe2 * 38.0 + lobe3 * 46.0;
            let b = 48.0 + lobe1 * 68.0 + lobe2 * 82.0 + lobe3 * 76.0;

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
            .with_inner_size(vec2(800.0, 740.0))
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
    if let Some(skin) = &launch_options.skin_override {
        let trimmed = skin.trim();
        if !trimmed.is_empty() {
            pre_cfg.pet_skin = trimmed.to_string();
        }
    }
    let logical_bounds = ScreenCapture::primary_screen_logical_rect();
    let mut pre_pet = PetController::new(&pre_cfg);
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
        "Launching Pili Translator: logical_bounds={:?}, scale={:.2}, initial_pos=({:.1}, {:.1}), size=({:.1}, {:.1})",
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
