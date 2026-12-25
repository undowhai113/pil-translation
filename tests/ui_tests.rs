//! Headless UI, sprite, physics, overlay, and dialog test suite for Pili (`rust-pet-ui`).

use std::fs::File;
use std::time::{Duration, Instant};

use egui::{
    CentralPanel, Context, Event, Key, Modifiers, Pos2, RawInput, Rect, Vec2,
};
use image::codecs::gif::GifEncoder;
use image::{Delay, DynamicImage, Frame as GifFrame, Rgba, RgbaImage};
use pili_translator::assets::SpriteManager;
use pili_translator::models::{
    AppConfig, DictionaryEntry, DictionaryMeaning, HistoryItem, PetState, ScreenRect,
    TranslationResult,
};
use pili_translator::ui::{
    apply_theme, apply_theme_with_opacity, configure_fonts, draw_sakura_charm, font_bold,
    font_italic, font_regular, liquid_glass_card_with_caret_shape, paint_icon, AzureTestStatus,
    BubbleMode, HistoryDialogState, InPlaceOverlayState, LiveBoxState, PetAction, PetController,
    PiliIcon, QuickInputAction, QuickInputState, ResultBubbleState, SettingsDialogState,
    SettingsTab, SnipEvent, SnipOverlayState, ThemePalette, UiThemeMode,
};
use tempfile::TempDir;

fn make_ctx(theme: &str) -> (Context, pili_translator::ui::ThemePalette) {
    let ctx = Context::default();
    configure_fonts(&ctx);
    let palette = apply_theme(&ctx, theme);
    (ctx, palette)
}

fn raw_input(width: f32, height: f32) -> RawInput {
    RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(width, height))),
        ..Default::default()
    }
}

#[test]
fn sprites_builtin_skins_all_states_and_sheet_export() {
    let skins = SpriteManager::list_builtin_skins();
    assert_eq!(skins, vec!["mochi_cat", "shiba_pup", "pixel_slime"]);

    let tmp = TempDir::new().expect("tempdir");

    for skin in &skins {
        let mgr = SpriteManager::new(skin, "", 96);
        assert_eq!(mgr.skin_name(), skin);
        assert_eq!(mgr.size(), 96);

        for &state in PetState::all() {
            let count = mgr.frame_count(state);
            assert!(count >= 2, "{skin}/{state:?} should have >=2 frames");

            let right = mgr.get_frame_rgba(state, 0, false);
            let left = mgr.get_frame_rgba(state, 0, true);
            assert_eq!(right.size, [96, 96]);
            assert_eq!(left.size, [96, 96]);

            // Every state must draw visible non-transparent content and keep corner (0,0) transparent
            let opaque_pixels = right.pixels.iter().filter(|c| c.a() > 20).count();
            assert!(
                opaque_pixels > 400,
                "{skin}/{state:?} expected visible sprite pixels, got {opaque_pixels}"
            );
            assert_eq!(
                right.pixels[0].a(),
                0,
                "{skin}/{state:?} top-left corner should remain cleanly transparent"
            );

            // Out-of-range frame index wraps safely
            let wrapped = mgr.get_frame_rgba(state, count + 7, false);
            assert_eq!(wrapped.size, [96, 96]);
        }

        // Export sprite sheet PNG cleanly
        let sheet_path = tmp.path().join(format!("{skin}_sheet.png"));
        mgr.save_sprite_sheet_png(&sheet_path)
            .expect("save sprite sheet");
        let loaded = image::open(&sheet_path).expect("open saved sprite sheet");
        assert!(loaded.width() >= 96 * 4);
        assert!(loaded.height() >= 96 * 8);
    }

    // Tray icon RGBA check (32x32)
    let mgr = SpriteManager::new("mochi_cat", "", 96);
    let (rgba, w, h) = mgr.get_tray_icon_rgba();
    assert_eq!((w, h), (32, 32));
    assert_eq!(rgba.len(), (32 * 32 * 4) as usize);
    let visible_tray_px = rgba.as_chunks::<4>().0.iter().filter(|px| px[3] > 180).count();
    assert!(visible_tray_px > 250);
}

#[test]
fn sprites_custom_png_and_multiframe_gif_loader() {
    let tmp = TempDir::new().expect("tempdir");

    // 1. Custom folder with idle.png + walk.png -> missing states fall back cleanly
    let png_dir = tmp.path().join("png_pet");
    std::fs::create_dir_all(&png_dir).unwrap();
    let idle_img = RgbaImage::from_pixel(32, 32, Rgba([220, 120, 180, 255]));
    idle_img.save(png_dir.join("idle.png")).unwrap();
    let walk_img = RgbaImage::from_pixel(32, 32, Rgba([80, 200, 220, 255]));
    walk_img.save(png_dir.join("walk.png")).unwrap();

    let custom_mgr = SpriteManager::new("custom", png_dir.to_str().unwrap(), 64);
    assert_eq!(custom_mgr.frame_count(PetState::Idle), 1);
    assert_eq!(custom_mgr.frame_count(PetState::Walking), 1);
    // Sleeping falls back to Idle
    assert_eq!(custom_mgr.frame_count(PetState::Sleeping), 1);

    let idle_px = custom_mgr.get_frame_rgba(PetState::Idle, 0, false);
    let walk_px = custom_mgr.get_frame_rgba(PetState::Walking, 0, false);
    let ghost_px = custom_mgr.get_frame_rgba(PetState::Ghost, 0, false);
    let center = 32 * 64 + 32;
    assert!(idle_px.pixels[center].r() > 180);
    assert!(walk_px.pixels[center].b() > 180);
    assert!(
        ghost_px.pixels[center].a() < 180 && ghost_px.pixels[center].a() > 80,
        "Ghost fallback should be translucent"
    );

    // 2. Multi-frame animated GIF skin (`idle.gif` with 2 distinct frames)
    let gif_dir = tmp.path().join("gif_pet");
    std::fs::create_dir_all(&gif_dir).unwrap();
    let gif_path = gif_dir.join("idle.gif");
    {
        let file = File::create(&gif_path).unwrap();
        let mut encoder = GifEncoder::new(file);
        let f1 = GifFrame::from_parts(
            RgbaImage::from_pixel(24, 24, Rgba([255, 80, 80, 255])),
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        );
        let f2 = GifFrame::from_parts(
            RgbaImage::from_pixel(24, 24, Rgba([80, 80, 255, 255])),
            0,
            0,
            Delay::from_numer_denom_ms(100, 1),
        );
        encoder.encode_frame(f1).unwrap();
        encoder.encode_frame(f2).unwrap();
    }

    let gif_mgr = SpriteManager::new("custom", gif_dir.to_str().unwrap(), 64);
    assert_eq!(gif_mgr.frame_count(PetState::Idle), 2);
    let g0 = gif_mgr.get_frame_rgba(PetState::Idle, 0, false);
    let g1 = gif_mgr.get_frame_rgba(PetState::Idle, 1, false);
    assert!(g0.pixels[center].r() > 180);
    assert!(g1.pixels[center].b() > 180);
}

#[test]
fn theme_fonts_and_azure_badge_palettes() {
    // 1. All 3 flagship modes + legacy "dark"/"light"/"atelier" compatibility
    assert_eq!(
        UiThemeMode::all(),
        [
            UiThemeMode::Obsidian,
            UiThemeMode::Porcelain,
            UiThemeMode::Sakura
        ]
    );
    assert_eq!(UiThemeMode::from_str_lossy("obsidian"), UiThemeMode::Obsidian);
    assert_eq!(UiThemeMode::from_str_lossy("dark"), UiThemeMode::Obsidian);
    assert_eq!(UiThemeMode::from_str_lossy("unknown"), UiThemeMode::Obsidian);
    assert_eq!(UiThemeMode::from_str_lossy("porcelain"), UiThemeMode::Porcelain);
    assert_eq!(UiThemeMode::from_str_lossy("light"), UiThemeMode::Porcelain);
    assert_eq!(UiThemeMode::from_str_lossy("sakura"), UiThemeMode::Sakura);
    assert_eq!(UiThemeMode::from_str_lossy("atelier"), UiThemeMode::Sakura);

    assert_eq!(UiThemeMode::Obsidian.as_str(), "obsidian");
    assert_eq!(UiThemeMode::Porcelain.as_str(), "porcelain");
    assert_eq!(UiThemeMode::Sakura.as_str(), "sakura");
    assert_eq!(UiThemeMode::Obsidian.display_name(), "Obsidian Frost");
    assert_eq!(UiThemeMode::Porcelain.display_name(), "Porcelain Milk");
    assert_eq!(UiThemeMode::Sakura.display_name(), "Sakura Atelier");
    assert_eq!(UiThemeMode::Obsidian.next(), UiThemeMode::Porcelain);
    assert_eq!(UiThemeMode::Porcelain.next(), UiThemeMode::Sakura);
    assert_eq!(UiThemeMode::Sakura.next(), UiThemeMode::Obsidian);

    let (_ctx_dark, dark) = make_ctx("dark");
    let (_ctx_light, light) = make_ctx("light");
    let (ctx_sakura, sakura) = make_ctx("sakura");

    assert_eq!(dark.mode, UiThemeMode::Obsidian);
    assert_eq!(light.mode, UiThemeMode::Porcelain);
    assert_eq!(sakura.mode, UiThemeMode::Sakura);
    assert!(dark.is_dark);
    assert!(!light.is_dark);
    assert!(!sakura.is_dark);
    assert_ne!(dark.bg_surface, light.bg_surface);
    assert_ne!(light.bg_surface, sakura.bg_surface);
    assert_ne!(dark.bg_surface, sakura.bg_surface);

    // 2. Glass opacity clamping via ThemePalette & apply_theme_with_opacity
    let low_pal = ThemePalette::from_theme_name_and_opacity("obsidian", 0.05);
    assert!((low_pal.glass_opacity - 0.35).abs() < f32::EPSILON);
    let high_pal = ThemePalette::from_theme_name_and_opacity("sakura", 1.8);
    assert!((high_pal.glass_opacity - 1.0).abs() < f32::EPSILON);
    let applied = apply_theme_with_opacity(&ctx_sakura, "porcelain", 0.72);
    assert_eq!(applied.mode, UiThemeMode::Porcelain);
    assert!((applied.glass_opacity - 0.72).abs() < f32::EPSILON);

    // 3. Multi-weight Vietnamese font helpers use distinct families
    let reg = font_regular(15.0);
    let bold = font_bold(18.0);
    let italic = font_italic(14.0);
    assert_ne!(reg.family, bold.family);
    assert_ne!(reg.family, italic.family);
    assert_ne!(bold.family, italic.family);

    // 4. Engine badges across modes
    let (_, _, azure_lbl) = dark.engine_badge("azure_translator", false);
    assert_eq!(azure_lbl, "Azure F0");
    let (_, _, cache_lbl) = dark.engine_badge("azure_translator", true);
    assert_eq!(cache_lbl, "Cache ⚡");
    let (_, _, google_lbl) = light.engine_badge("google_free", false);
    assert_eq!(google_lbl, "Google Free");
    let (_, _, ollama_lbl) = sakura.engine_badge("ollama", false);
    assert_eq!(ollama_lbl, "Ollama AI");

    // 5. All geometric vector icons, Sakura charm, and careted card shape paint cleanly
    let all_icons = [
        PiliIcon::Crop,
        PiliIcon::Search,
        PiliIcon::Clipboard,
        PiliIcon::Waveform,
        PiliIcon::Gear,
        PiliIcon::Copy,
        PiliIcon::Speaker,
        PiliIcon::Pin,
        PiliIcon::PinFilled,
        PiliIcon::Star,
        PiliIcon::StarFilled,
        PiliIcon::Heart,
        PiliIcon::HeartFilled,
        PiliIcon::Close,
        PiliIcon::Swap,
        PiliIcon::Sparkles,
        PiliIcon::Pause,
        PiliIcon::Play,
        PiliIcon::Sliders,
        PiliIcon::Languages,
        PiliIcon::UserAvatar,
        PiliIcon::Keyboard,
        PiliIcon::Plus,
        PiliIcon::Check,
        PiliIcon::SakuraFlower,
        PiliIcon::BrandCube,
        PiliIcon::History,
        PiliIcon::Eye,
        PiliIcon::EyeOff,
        PiliIcon::Trash,
        PiliIcon::Layers,
    ];
    let _ = ctx_sakura.run(raw_input(420.0, 260.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let p = ui.painter();
            let card = Rect::from_min_size(Pos2::new(20.0, 30.0), Vec2::new(360.0, 180.0));
            p.add(liquid_glass_card_with_caret_shape(
                card,
                16.0,
                Some(card.center().x),
                &sakura,
                1.0,
            ));
            for (idx, icon) in all_icons.iter().enumerate() {
                let col = (idx % 8) as f32;
                let row = (idx / 8) as f32;
                paint_icon(
                    p,
                    Pos2::new(50.0 + col * 40.0, 60.0 + row * 34.0),
                    16.0,
                    *icon,
                    sakura.icon_idle,
                );
            }
            draw_sakura_charm(p, Pos2::new(340.0, 175.0), 12.0, 1.0);
        });
    });
}

#[test]
fn pet_controller_physics_states_ghost_break_and_render() {
    let cfg = AppConfig {
        pet_skin: "mochi_cat".to_string(),
        pet_wander: true,
        pet_gravity: true,
        enable_break_reminder: true,
        break_reminder_minutes: 1, // 60s for test
        ..AppConfig::default()
    };
    let screen = ScreenRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    let mut pet = PetController::new(&cfg);
    pet.sleep_after_secs = 20.0;

    // First tick initializes position on taskbar floor and emits MoveWindow
    let actions = pet.tick(0.016, screen);
    assert!(actions.iter().any(|a| matches!(a, PetAction::MoveWindow(_, _))));
    let floor = pet.floor_y(screen);
    assert!((pet.pos_y - floor).abs() < 1.0);

    // Drag up into the air -> Dragged, then release -> Falling -> gravity + bounce -> lands back on floor!
    pet.start_drag();
    assert_eq!(pet.state, PetState::Dragged);
    let move_act = pet.drag_by(-100.0, -350.0, screen);
    assert!(matches!(move_act, PetAction::MoveWindow(_, _)));
    assert!(pet.pos_y < floor - 200.0);

    pet.end_drag(screen);
    assert_eq!(pet.state, PetState::Falling);

    for _ in 0..300 {
        pet.tick(0.02, screen);
        if pet.state == PetState::Idle {
            break;
        }
    }
    assert_eq!(pet.state, PetState::Idle);
    assert!((pet.pos_y - floor).abs() < 1.5);

    // Advance enough time to trigger wandering (`Walking`)
    let mut saw_walking = false;
    for _ in 0..120 {
        pet.tick(0.08, screen);
        if pet.state == PetState::Walking {
            saw_walking = true;
            break;
        }
    }
    assert!(saw_walking, "pet should wander along taskbar");

    // Advance past inactivity threshold -> auto-sleep (`Sleeping`)
    for _ in 0..300 {
        pet.tick(0.1, screen);
        if pet.state == PetState::Sleeping {
            break;
        }
    }
    assert_eq!(pet.state, PetState::Sleeping);

    // Trigger Thinking -> Speaking -> returns to Idle
    pet.set_thinking();
    assert_eq!(pet.state, PetState::Thinking);
    pet.set_speaking(0.5);
    assert_eq!(pet.state, PetState::Speaking);
    for _ in 0..10 {
        pet.tick(0.08, screen);
    }
    assert_eq!(pet.state, PetState::Idle);

    // Ghost mode toggle
    pet.set_ghost_mode(true);
    assert_eq!(pet.state, PetState::Ghost);
    pet.set_ghost_mode(false);
    assert_eq!(pet.state, PetState::Idle);

    // Break reminder fires toast after 60s
    let mut saw_break_toast = false;
    for _ in 0..700 {
        pet.tick(0.1, screen);
        if let Some(t) = pet.toast_text() {
            if t.contains("Uống ngụm nước") {
                saw_break_toast = true;
                break;
            }
        }
    }
    assert!(saw_break_toast, "break reminder toast should fire");

    // Real headless egui render frame with toast & quick-action bar open (zero panics)
    let (ctx, _) = make_ctx("dark");
    pet.quick_bar_open = true;
    pet.show_toast("Xin chào Việt Nam!", 5.0);
    let _ = ctx.run(raw_input(280.0, 220.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = pet.render(ctx, ui, screen);
        });
    });
}

#[test]
fn snip_overlay_hidpi_crop_tiny_drag_ignore_and_esc_cancel() {
    // 2x HiDPI physical screenshot (400x200) representing a 200x100 logical monitor at x = -200
    let mut img = RgbaImage::from_pixel(400, 200, Rgba([20, 20, 20, 255]));
    // Paint a distinctive emerald patch in the bottom-right quadrant (x: 200..400, y: 100..200)
    for y in 100..200 {
        for x in 200..400 {
            img.put_pixel(x, y, Rgba([40, 220, 140, 255]));
        }
    }

    let screen = ScreenRect {
        x: -200,
        y: 0,
        width: 200,
        height: 100,
    };
    let mut overlay = SnipOverlayState::new();
    overlay.begin(DynamicImage::ImageRgba8(img), screen);
    assert!(overlay.is_active());

    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(200.0, 100.0));

    // Tiny selection (< 6x6 logical px) must be ignored
    let tiny = Rect::from_min_size(Pos2::new(10.0, 10.0), Vec2::new(4.0, 5.0));
    assert!(overlay.crop_selection(tiny, viewport).is_none());

    // Exact HiDPI mapping of bottom-right quadrant (logical 100..200 x 50..100 -> physical 200..400 x 100..200)
    let sel = Rect::from_min_max(Pos2::new(100.0, 50.0), Pos2::new(200.0, 100.0));
    let (cropped, desktop_rect) = overlay
        .crop_selection(sel, viewport)
        .expect("valid HiDPI crop");
    assert_eq!((cropped.width(), cropped.height()), (200, 100));
    assert_eq!(
        desktop_rect,
        ScreenRect {
            x: -100,
            y: 50,
            width: 100,
            height: 50,
        }
    );
    let px = cropped.to_rgba8().get_pixel(50, 25).0;
    assert_eq!(px, [40, 220, 140, 255]);

    // Real egui frame + ESC cancellation
    let (ctx, _) = make_ctx("dark");
    let mut event_out: Option<SnipEvent> = None;
    let _ = ctx.run(raw_input(800.0, 600.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            event_out = overlay.render(ctx, ui);
        });
    });
    assert!(event_out.is_none());
    assert!(overlay.is_active());

    let mut esc_input = raw_input(800.0, 600.0);
    esc_input.events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let _ = ctx.run(esc_input, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            event_out = overlay.render(ctx, ui);
        });
    });
    assert!(matches!(event_out, Some(SnipEvent::Cancelled)));
    assert!(!overlay.is_active());
}

#[test]
fn result_bubble_and_inplace_overlay_headless_frames() {
    let (ctx, palette) = make_ctx("dark");
    let mut bubble = ResultBubbleState::new();
    assert!(!bubble.is_visible());

    // 1. Loading mode
    bubble.show_loading("Serendipity");
    assert!(matches!(bubble.mode, BubbleMode::Loading { .. }));
    let _ = ctx.run(raw_input(480.0, 520.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = bubble.render(ctx, ui, &palette);
        });
    });

    // 2. Result mode with Vietnamese diacritics + Dictionary IPA + alternatives + code badge
    let result = TranslationResult {
        source_text: "serendipity".to_string(),
        translated_text: "Sự tình cờ may mắn, cơ duyên bất ngờ".to_string(),
        source_lang: "en".to_string(),
        target_lang: "vi".to_string(),
        engine: "azure_translator".to_string(),
        transliteration: String::new(),
        dictionary: Some(DictionaryEntry {
            word: "serendipity".to_string(),
            phonetic: "/ˌsɛr.ənˈdɪp.ɪ.ti/".to_string(),
            audio_url: "https://example.com/serendipity.mp3".to_string(),
            meanings: vec![DictionaryMeaning {
                part_of_speech: "noun".to_string(),
                definitions: vec!["The occurrence of finding valuable things by chance.".to_string()],
                examples: vec!["Meeting her in Hà Nội was pure serendipity.".to_string()],
                synonyms: vec!["chance".to_string(), "fortune".to_string()],
            }],
        }),
        from_cache: false,
        is_code: true,
        duration_ms: 142.0,
        alternatives: vec!["Cơ duyên".to_string(), "May mắn tình cờ".to_string()],
        error: None,
    };
    let capture_rect = ScreenRect {
        x: 120,
        y: 180,
        width: 320,
        height: 80,
    };
    bubble.show_result(result.clone(), Some(42), false, Some(capture_rect));
    bubble.set_favorite(42, true);

    // Pinning prevents auto-dismiss
    bubble.pinned = true;
    assert!(!bubble.dismiss_if_unpinned());
    assert!(bubble.is_visible());

    let _ = ctx.run(raw_input(480.0, 560.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = bubble.render(ctx, ui, &palette);
        });
    });

    // 3. Error mode
    bubble.show_error("Mất kết nối mạng tạm thời", "hello world");
    let _ = ctx.run(raw_input(480.0, 320.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = bubble.render(ctx, ui, &palette);
        });
    });

    bubble.pinned = false;
    assert!(bubble.dismiss_if_unpinned());
    assert!(!bubble.is_visible());

    // 4. In-Place Overlay render & ESC dismiss
    let mut inplace = InPlaceOverlayState::new();
    inplace.show(&result, capture_rect);
    assert!(inplace.is_visible());
    let fsize = inplace.fitted_font_size(320.0, 80.0);
    assert!((11.5..=22.0).contains(&fsize));

    let mut closed = false;
    let _ = ctx.run(raw_input(320.0, 80.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            closed = inplace.render(ctx, ui, &palette);
        });
    });
    assert!(!closed);

    let mut esc_in = raw_input(320.0, 80.0);
    esc_in.events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let _ = ctx.run(esc_in, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            closed = inplace.render(ctx, ui, &palette);
        });
    });
    assert!(closed);
    assert!(!inplace.is_visible());
}

#[test]
fn live_box_tick_capture_rect_and_headless_render() {
    let (ctx, palette) = make_ctx("dark");
    let mut live = LiveBoxState::new();
    let t0 = Instant::now();

    assert!(!live.should_tick_at(t0, 800));
    live.show();
    assert!(live.should_tick_at(t0, 800));
    live.mark_captured_at(t0);
    assert!(!live.should_tick_at(t0 + Duration::from_millis(300), 800));
    assert!(live.should_tick_at(t0 + Duration::from_millis(850), 800));

    live.paused = true;
    assert!(!live.should_tick_at(t0 + Duration::from_secs(5), 800));
    live.paused = false;

    live.set_subtitle(
        "Xin chào! Đây là phụ đề dịch trực tiếp tiếng Việt siêu mượt.",
        "Hello! This is live Vietnamese subtitles.",
        "azure_translator",
    );

    let _ = ctx.run(raw_input(600.0, 260.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = live.render(ctx, ui, &palette);
        });
    });

    let cap = live.capture_rect(Pos2::new(100.0, 200.0));
    assert!(cap.x >= 100);
    assert!(cap.y >= 200);
    assert!(cap.width >= 500);
    assert!(cap.height >= 100);

    // Paused frame renders cleanly too
    live.paused = true;
    let _ = ctx.run(raw_input(600.0, 260.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = live.render(ctx, ui, &palette);
        });
    });
}

#[test]
fn settings_history_and_quick_input_dialogs_headless_frames() {
    let (ctx, palette) = make_ctx("dark");
    let cfg = AppConfig::default();

    // 1. Settings Dialog across all 3 tabs + Azure test badges
    let mut settings = SettingsDialogState::new(&cfg);
    settings.open_with(&cfg);

    for tab in [
        SettingsTab::General,
        SettingsTab::EnginesAndOcr,
        SettingsTab::Pet,
    ] {
        settings.active_tab = tab;
        if tab == SettingsTab::EnginesAndOcr {
            settings.set_azure_test_result(true, "Kết nối Azure F0 OK (southeastasia)");
            assert!(matches!(
                settings.azure_test_status,
                AzureTestStatus::Success(_)
            ));
        }
        let _ = ctx.run(raw_input(660.0, 560.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = settings.render(ctx, ui, &palette);
            });
        });
    }

    // 2. History Dialog: Unicode Vietnamese search + favorites filter + render
    let mut history = HistoryDialogState::new();
    history.open();
    let sample_items = vec![
        HistoryItem {
            id: Some(1),
            source_text: "serendipity".to_string(),
            translated_text: "Cơ duyên bất ngờ".to_string(),
            source_lang: "en".to_string(),
            target_lang: "vi".to_string(),
            engine: "azure_translator".to_string(),
            phonetic: "/ˌsɛr.ənˈdɪp.ɪ.ti/".to_string(),
            favorite: true,
            created_at: "2026-12-22 18:00".to_string(),
        },
        HistoryItem {
            id: Some(2),
            source_text: "Xin chào thế giới".to_string(),
            translated_text: "Hello world".to_string(),
            source_lang: "vi".to_string(),
            target_lang: "en".to_string(),
            engine: "google_free".to_string(),
            phonetic: String::new(),
            favorite: false,
            created_at: "2026-12-22 18:05".to_string(),
        },
    ];
    history.search_query = "cơ duyên".to_string();
    assert_eq!(history.filtered_items(&sample_items).len(), 1);
    history.search_query.clear();
    history.favorites_only = true;
    assert_eq!(history.filtered_items(&sample_items).len(), 1);
    history.favorites_only = false;

    let _ = ctx.run(raw_input(640.0, 540.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = history.render(ctx, ui, &sample_items, &palette);
        });
    });

    // 3. Interactive Quick Lookup Dialog (Việt ↔ Anh): default vi -> en, Enter submits inline, stays open, ESC closes
    let mut quick = QuickInputState::new("vi");
    quick.open_fresh();
    assert_eq!(quick.source_lang, "vi");
    assert_eq!(quick.target_lang, "en");
    quick.swap_languages();
    assert_eq!(quick.source_lang, "en");
    assert_eq!(quick.target_lang, "vi");
    quick.set_direction("vi", "en");

    quick.text = "mượt mà\ndễ thương".to_string();
    let mut submit_in = raw_input(520.0, 440.0);
    submit_in.events.push(Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let mut emitted = Vec::new();
    let _ = ctx.run(submit_in, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            emitted = quick.render(ctx, ui, &palette);
        });
    });
    assert_eq!(
        emitted,
        vec![QuickInputAction::Translate {
            text: "mượt mà\ndễ thương".to_string(),
            source_lang: "vi".to_string(),
            target_lang: "en".to_string(),
        }]
    );
    assert!(
        quick.open,
        "Interactive Quick Lookup stays open so user sees inline results and can keep looking up words"
    );
    assert!(quick.loading);

    // Populate inline result and render cleanly
    quick.set_result(
        TranslationResult {
            source_text: "mượt mà\ndễ thương".to_string(),
            translated_text: "smooth\ncute".to_string(),
            source_lang: "vi".to_string(),
            target_lang: "en".to_string(),
            engine: "azure_translator".to_string(),
            alternatives: vec!["fluid".to_string(), "adorable".to_string()],
            ..TranslationResult::default()
        },
        Some(42),
    );
    assert!(!quick.loading);
    let _ = ctx.run(raw_input(520.0, 440.0), |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            let _ = quick.render(ctx, ui, &palette);
        });
    });

    // ESC closes cleanly
    let mut esc_in = raw_input(520.0, 440.0);
    esc_in.events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let mut esc_actions = Vec::new();
    let _ = ctx.run(esc_in, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            esc_actions = quick.render(ctx, ui, &palette);
        });
    });
    assert_eq!(esc_actions, vec![QuickInputAction::Close]);
    assert!(!quick.open);
}

#[test]
fn test_pet_hidpi_clamping_and_reset_to_visible_spot() {
    let cfg = AppConfig::default();
    let mut pet = PetController::new(&cfg);

    // Simulate a 1920x1080 Windows 11 laptop at 150% DPI scaling -> 1280x720 logical points
    let logical_150 = ScreenRect {
        x: 0,
        y: 0,
        width: 1280,
        height: 676,
    };

    // Previously, physical coords (1748, 920) put the pet way outside 1280x676 logical bounds.
    pet.pos_x = 1748.0;
    pet.pos_y = 920.0;
    assert!(pet.clamp_to_bounds(logical_150));
    let win = pet.window_size();
    assert!(pet.pos_x >= 8.0 && pet.pos_x + win.x <= 1280.0);
    assert!(pet.pos_y >= 8.0 && pet.pos_y + win.y <= 676.0);

    // Resetting puts the pet cleanly near bottom-right and wakes it from sleep
    pet.set_state(PetState::Sleeping);
    pet.reset_to_visible_spot(logical_150);
    assert_eq!(pet.state, PetState::Idle);
    assert!(pet.pos_x >= 16.0 && pet.pos_x + win.x <= 1280.0);
    assert!(pet.pos_y >= 0.0 && pet.pos_y + win.y <= 676.0);
}

#[test]
fn wlop_avatar_pack_medallions_cycling_and_tray_icon() {
    let wlop_skins = SpriteManager::list_wlop_skins();
    assert_eq!(wlop_skins.len(), 8);
    assert_eq!(wlop_skins[0], "wlop_1");
    assert_eq!(wlop_skins[7], "wlop_8");

    for skin in &wlop_skins {
        assert!(SpriteManager::is_wlop_skin(skin));
        assert!(SpriteManager::wlop_skin_label(skin).is_some());

        let mgr = SpriteManager::new(skin, "", 96);
        assert!(mgr.is_avatar_medallion());
        let right = mgr.get_frame_rgba(PetState::Idle, 0, false);
        let left = mgr.get_frame_rgba(PetState::Idle, 0, true);
        assert_eq!(right.size, [96, 96]);
        // Portraits stay unmirrored so faces never flip awkwardly
        assert_eq!(right.pixels, left.pixels);
        // Circular mask guarantees transparent corners and rich visible center pixels
        assert_eq!(right.pixels[0].a(), 0);
        assert!(right.pixels[48 * 96 + 48].a() > 240);

        let mini = mgr.get_mini_avatar_image(36);
        assert_eq!(mini.size, [36, 36]);
    }

    // Cycling wraps cleanly from wlop_8 back to wlop_1
    let (next_id, _, idx) = SpriteManager::next_wlop_skin("wlop_1");
    assert_eq!((next_id, idx), ("wlop_2", 2));
    let (wrapped_id, _, wrapped_idx) = SpriteManager::next_wlop_skin("wlop_8");
    assert_eq!((wrapped_id, wrapped_idx), ("wlop_1", 1));

    // Tray icon for active WLOP skin renders a crisp circular 32x32 medallion
    let mgr = SpriteManager::new("wlop_1", "", 96);
    let (rgba, w, h) = mgr.get_tray_icon_rgba();
    assert_eq!((w, h), (32, 32));
    assert_eq!(rgba.len(), 32 * 32 * 4);
    assert_eq!(rgba[3], 0, "top-left corner of circular tray icon should be transparent");
    assert!(rgba[(16 * 32 + 16) * 4 + 3] > 240);
}

#[test]
fn free_floating_companion_stays_where_placed_and_docked_popover_sits_below_text() {
    let cfg = AppConfig::default();
    assert!(!cfg.pet_gravity);
    assert!(!cfg.pet_wander);
    assert_eq!(cfg.pet_skin, "wlop_1");

    let screen = ScreenRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1036,
    };

    // 1. Free-floating drag stays right at top-left without dropping to bottom taskbar
    let mut pet = PetController::new(&cfg);
    pet.tick(0.016, screen);
    pet.start_drag();
    pet.sync_external_position(220.0, 140.0);
    pet.end_drag(screen);
    assert_eq!(pet.state, PetState::Idle);
    for _ in 0..60 {
        pet.tick(0.016, screen);
    }
    assert!((pet.pos_x - 220.0).abs() < 0.5);
    assert!((pet.pos_y - 140.0).abs() < 0.5);

    // 2. Flash-free live-desktop snip overlay maps logical selection cleanly
    let mut snip = SnipOverlayState::new();
    snip.begin_live(screen);
    assert!(snip.is_active());
    assert!(snip.is_live_mode());
    let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1920.0, 1036.0));
    let sel = Rect::from_min_size(Pos2::new(300.0, 200.0), Vec2::new(420.0, 48.0));
    let mapped = snip
        .map_selection_to_desktop(sel, viewport)
        .expect("mapped desktop selection");
    assert_eq!(
        mapped,
        ScreenRect {
            x: 300,
            y: 200,
            width: 420,
            height: 48,
        }
    );

    // 3. Docked ResultBubble sits directly UNDERNEATH the snipped text (y = 200 + 48 + 8 = 256)
    let bubble_size = Vec2::new(460.0, 170.0);
    let below_pos = pili_translator::ui::compute_docked_bubble_pos(
        Some(mapped),
        Pos2::new(220.0, 140.0),
        bubble_size,
        screen,
    );
    assert!((below_pos.x - 300.0).abs() < 0.5);
    assert!((below_pos.y - 256.0).abs() < 0.5);

    // 4. When snipped at the very bottom edge, popover flips cleanly directly ABOVE the text
    let bottom_snip = ScreenRect {
        x: 300,
        y: 960,
        width: 420,
        height: 50,
    };
    let flipped_pos = pili_translator::ui::compute_docked_bubble_pos(
        Some(bottom_snip),
        Pos2::new(220.0, 140.0),
        bubble_size,
        screen,
    );
    assert!(
        flipped_pos.y + bubble_size.y <= bottom_snip.y as f32,
        "expected bubble to flip cleanly above bottom-edge text, got y={}",
        flipped_pos.y
    );
}

#[test]
fn result_bubble_close_pin_esc_and_click_outside_interactions() {
    use pili_translator::ui::BubbleAction;

    let (ctx, palette) = make_ctx("dark");
    let mut bubble = ResultBubbleState::new();
    let sample = TranslationResult {
        source_text: "Hello Liquid Glass".to_string(),
        translated_text: "Xin chào giao diện kính lỏng".to_string(),
        source_lang: "en".to_string(),
        target_lang: "vi".to_string(),
        engine: "azure_translator".to_string(),
        ..TranslationResult::default()
    };

    // Helper: simulate a genuine pointer click (hover -> press -> release) at `pos`.
    let click_bubble_at = |ctx: &egui::Context,
                           bubble: &mut ResultBubbleState,
                           pos: Pos2|
     -> Vec<BubbleAction> {
        let mut actions = Vec::new();
        for (pressed_opt, dt) in [(None, 0.016), (Some(true), 0.016), (Some(false), 0.016)] {
            let mut input = raw_input(520.0, 260.0);
            input.predicted_dt = dt;
            input.events.push(Event::PointerMoved(pos));
            if let Some(pressed) = pressed_opt {
                input.events.push(Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            let _ = ctx.run(input, |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    actions.extend(bubble.render(ctx, ui, &palette));
                });
            });
        }
        actions
    };

    // 1. Render Result mode & verify real click on `Ghim` toggles pinned (NOT stolen by drag_hdr!)
    bubble.show_result(sample.clone(), Some(1), false, None);
    for _ in 0..14 {
        let _ = ctx.run(raw_input(520.0, 260.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = bubble.render(ctx, ui, &palette);
            });
        });
    }
    let pin_rect = bubble.pin_button_rect().expect("pin button rect");
    let close_rect = bubble.close_button_rect().expect("close button rect");
    assert!(
        close_rect.left() >= pin_rect.right(),
        "close button should sit cleanly to the right of pin button"
    );

    let _ = click_bubble_at(&ctx, &mut bubble, pin_rect.center());
    assert!(
        bubble.pinned,
        "clicking Ghim must toggle pinned (header drag must not steal clicks)"
    );

    // 2. Real click on `×` must close immediately EVEN when pinned!
    let close_actions = click_bubble_at(&ctx, &mut bubble, close_rect.center());
    assert!(
        !bubble.is_visible(),
        "clicking × must close the ResultBubble immediately"
    );
    assert!(
        close_actions.contains(&BubbleAction::Close),
        "clicking × must emit BubbleAction::Close"
    );

    // 3. Real click on `×` in Loading mode (`render_header_simple`) must also close immediately!
    bubble.show_loading("Loading OCR text...");
    for _ in 0..12 {
        let _ = ctx.run(raw_input(520.0, 200.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = bubble.render(ctx, ui, &palette);
            });
        });
    }
    let loading_close_rect = bubble
        .close_button_rect()
        .expect("loading close button rect");
    let loading_actions = click_bubble_at(&ctx, &mut bubble, loading_close_rect.center());
    assert!(!bubble.is_visible());
    assert!(loading_actions.contains(&BubbleAction::Close));

    // 4. Pressing ESC must close even when pinned!
    bubble.show_result(sample.clone(), Some(2), false, None);
    bubble.pinned = true;
    let mut esc_in = raw_input(520.0, 260.0);
    esc_in.events.push(Event::Key {
        key: Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    let mut esc_actions = Vec::new();
    let _ = ctx.run(esc_in, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            esc_actions = bubble.render(ctx, ui, &palette);
        });
    });
    assert!(!bubble.is_visible());
    assert!(esc_actions.contains(&BubbleAction::Close));

    // 5. Focus-loss dismisses unpinned bubble after it had focus, while pinned bubble stays open.
    bubble.show_result(sample, Some(3), false, None);
    let mut t = ctx.input(|i| i.time) + 0.02;
    for _ in 0..24 {
        t += 0.02;
        let mut inp = raw_input(520.0, 260.0);
        inp.time = Some(t);
        inp.viewports
            .entry(egui::ViewportId::ROOT)
            .or_default()
            .focused = Some(true);
        let _ = ctx.run(inp, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = bubble.render(ctx, ui, &palette);
            });
        });
    }
    assert!(bubble.is_visible());

    // Lose focus while unpinned -> closes cleanly
    t += 0.02;
    let mut blur_in = raw_input(520.0, 260.0);
    blur_in.time = Some(t);
    blur_in
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .focused = Some(false);
    let mut blur_actions = Vec::new();
    let _ = ctx.run(blur_in, |ctx| {
        CentralPanel::default().show(ctx, |ui| {
            blur_actions = bubble.render(ctx, ui, &palette);
        });
    });
    assert!(!bubble.is_visible());
    assert!(blur_actions.contains(&BubbleAction::Close));
}

#[test]
fn three_mode_pet_dock_orientations_and_headless_render() {
    let screen = ScreenRect {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    for (theme_name, expected_mode, expect_vertical_dock) in [
        ("obsidian", UiThemeMode::Obsidian, false),
        ("porcelain", UiThemeMode::Porcelain, false),
        ("sakura", UiThemeMode::Sakura, true),
    ] {
        let cfg = AppConfig {
            theme: theme_name.to_string(),
            glass_opacity: 0.88,
            pet_skin: "wlop_1".to_string(),
            pet_size: 74,
            ..AppConfig::default()
        };
        let mut pet = PetController::new(&cfg);
        assert_eq!(pet.theme_mode(), expected_mode);

        // Closed dock stays compact
        pet.quick_bar_open = false;
        let closed_sz = pet.window_size();
        assert!(closed_sz.x <= 130.0 && closed_sz.y <= 130.0);

        // Opened 5-icon capsule dock: horizontal on Obsidian/Porcelain, vertical on Sakura
        pet.quick_bar_open = true;
        for _ in 0..25 {
            let _ = pet.tick(0.016, screen);
        }
        let open_sz = pet.window_size();
        if expect_vertical_dock {
            assert!(
                open_sz.y > open_sz.x,
                "Sakura vertical dock should be taller than wide, got {open_sz:?}"
            );
            assert!(open_sz.y >= 190.0);
        } else {
            assert!(
                open_sz.x > open_sz.y,
                "{theme_name} horizontal dock should be wider than tall, got {open_sz:?}"
            );
            assert!(open_sz.x >= 260.0);
        }

        // Dynamic set_theme switches mode cleanly at runtime
        pet.set_theme("sakura", 0.92);
        assert_eq!(pet.theme_mode(), UiThemeMode::Sakura);
        pet.set_theme(theme_name, 0.88);
        assert_eq!(pet.theme_mode(), expected_mode);

        let (ctx, _) = make_ctx(theme_name);
        let _ = ctx.run(raw_input(open_sz.x + 20.0, open_sz.y + 20.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = pet.render(ctx, ui, screen);
            });
        });
    }
}

#[test]
fn three_mode_popover_lookup_settings_and_live_bar_headless() {
    use pili_translator::ui::BubbleAction;

    let dict_result = TranslationResult {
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
        alternatives: vec!["devoted".to_string(), "committed".to_string()],
        error: None,
    };

    let multiline_popover = TranslationResult {
        source_text: "Fluid desktop companion.\nKeeps every line break clean and readable."
            .to_string(),
        translated_text:
            "Trợ lý màn hình gọn gàng, dễ thương.\nGiữ nguyên từng dòng xuống hàng rõ ràng."
                .to_string(),
        source_lang: "en".to_string(),
        target_lang: "vi".to_string(),
        engine: "azure_translator".to_string(),
        ..TranslationResult::default()
    };

    let capture_rect = ScreenRect {
        x: 160,
        y: 220,
        width: 420,
        height: 60,
    };

    for theme_name in ["obsidian", "porcelain", "sakura"] {
        let (ctx, palette) = make_ctx(theme_name);

        // 1. Docked Popover (incl. Sakura upward caret + icon-only footer) + Pin/Close clicks
        let mut bubble = ResultBubbleState::new();
        bubble.show_result(multiline_popover.clone(), Some(7), false, Some(capture_rect));
        for _ in 0..8 {
            let _ = ctx.run(raw_input(520.0, 260.0), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let _ = bubble.render(ctx, ui, &palette);
                });
            });
        }
        assert!(bubble.pin_button_rect().is_some());
        assert!(bubble.close_button_rect().is_some());

        // Dictionary mode renders cleanly across all 3 themes too
        bubble.show_result(dict_result.clone(), Some(8), true, Some(capture_rect));
        let _ = ctx.run(raw_input(520.0, 460.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = bubble.render(ctx, ui, &palette);
            });
        });

        // ESC closes popover across all 3 themes
        let mut esc_in = raw_input(520.0, 460.0);
        esc_in.events.push(Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut esc_out = Vec::new();
        let _ = ctx.run(esc_in, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                esc_out = bubble.render(ctx, ui, &palette);
            });
        });
        assert!(esc_out.contains(&BubbleAction::Close));

        // 2. Spotlight Quick Lookup: VI -> EN default, Shift+Enter newline, Enter submit, ESC close
        let mut quick = QuickInputState::new("vi");
        quick.open_fresh();
        assert_eq!(quick.source_lang, "vi");
        assert_eq!(quick.target_lang, "en");
        quick.text = "tận tâm".to_string();

        // Warm-up frame so the search TextEdit gains focus
        let _ = ctx.run(raw_input(560.0, 490.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = quick.render(ctx, ui, &palette);
            });
        });

        // Shift+Enter must NOT submit; it passes through to TextEdit::multiline to insert a newline
        let mut shift_enter_in = raw_input(560.0, 490.0);
        shift_enter_in.events.push(Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::SHIFT,
        });
        let mut shift_actions = Vec::new();
        let _ = ctx.run(shift_enter_in, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                shift_actions = quick.render(ctx, ui, &palette);
            });
        });
        assert!(
            shift_actions.is_empty(),
            "{theme_name}: Shift+Enter must NOT submit Quick Lookup"
        );
        assert!(
            quick.text.contains('\n'),
            "{theme_name}: Shift+Enter should insert a newline into focused TextEdit, got {:?}",
            quick.text
        );
        assert!(quick.open);

        // Plain Enter submits inline without stray newline & keeps dialog open
        quick.text = "tận tâm".to_string();
        let mut enter_in = raw_input(560.0, 490.0);
        enter_in.events.push(Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut enter_actions = Vec::new();
        let _ = ctx.run(enter_in, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                enter_actions = quick.render(ctx, ui, &palette);
            });
        });
        assert_eq!(
            enter_actions,
            vec![QuickInputAction::Translate {
                text: "tận tâm".to_string(),
                source_lang: "vi".to_string(),
                target_lang: "en".to_string(),
            }]
        );
        assert!(quick.open);

        // Render rich dictionary + bilingual quote across all 3 themes
        quick.set_result(dict_result.clone(), Some(99));
        let _ = ctx.run(raw_input(560.0, 490.0), |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                let _ = quick.render(ctx, ui, &palette);
            });
        });

        // ESC closes Quick Lookup cleanly
        let mut q_esc = raw_input(560.0, 490.0);
        q_esc.events.push(Event::Key {
            key: Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
        let mut q_esc_actions = Vec::new();
        let _ = ctx.run(q_esc, |ctx| {
            CentralPanel::default().show(ctx, |ui| {
                q_esc_actions = quick.render(ctx, ui, &palette);
            });
        });
        assert_eq!(q_esc_actions, vec![QuickInputAction::Close]);
        assert!(!quick.open);

        // 3. 2-Column Settings Studio: all 4 tabs + 3-theme switch + WLOP gallery + Azure F0 quota bar
        let cfg = AppConfig {
            theme: theme_name.to_string(),
            glass_opacity: 0.88,
            azure_translator_key: "f0-demo-key".to_string(),
            azure_chars_month: "2026-12".to_string(),
            azure_chars_used: 142_500,
            ..AppConfig::default()
        };
        let mut settings = SettingsDialogState::new(&cfg);
        settings.open_with(&cfg);
        settings.set_azure_test_result(true, "Azure F0 OK (southeastasia)");
        for tab in [
            SettingsTab::General,
            SettingsTab::EnginesAndOcr,
            SettingsTab::Pet,
            SettingsTab::Hotkeys,
        ] {
            settings.active_tab = tab;
            let _ = ctx.run(raw_input(760.0, 540.0), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let _ = settings.render(ctx, ui, &palette);
                });
            });
        }

        // 4. Sleek Live Subtitle Bar (active + paused) across all 3 themes
        let mut live = LiveBoxState::new();
        live.show();
        live.set_subtitle(
            "Thiết kế trở nên nhẹ nhàng khi từng chi tiết nhỏ đều nâng niu sự tập trung của bạn.",
            "Design feels effortless when every quiet detail serves your daily focus and clarity.",
            "azure_translator",
        );
        for paused in [false, true] {
            live.paused = paused;
            let _ = ctx.run(raw_input(780.0, 260.0), |ctx| {
                CentralPanel::default().show(ctx, |ui| {
                    let _ = live.render(ctx, ui, &palette);
                });
            });
        }
    }
}


