//! 60fps Desktop Pet state-machine, physics, drag/gravity, quick-action bar, and context menu.

use std::collections::HashMap;
use std::time::Duration;

use egui::{
    Align, Color32, Context, CornerRadius, Frame, Image, Layout, Margin, PointerButton, RichText,
    Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::assets::SpriteManager;
use crate::models::{AppConfig, PetState, ScreenRect};

/// Actions emitted by [`PetController`] for the host application (`PiliApp`) to execute.
#[derive(Debug, Clone, PartialEq)]
pub enum PetAction {
    Snip,
    ClipboardTranslate,
    ToggleLiveBox,
    QuickInput,
    OpenHistory,
    OpenSettings,
    ToggleGhost(bool),
    SwitchSkin(String),
    HideToTray,
    Quit,
    MoveWindow(f32, f32),
    /// Requests the platform native context menu (unclipped by the small pet viewport on Windows).
    OpenNativeMenu,
}

/// Pure state-machine + smooth 60fps physics & `egui` renderer for Pili the Desktop Pet.
pub struct PetController {
    sprites: SpriteManager,
    skin_generation: u64,
    textures: HashMap<(u64, PetState, usize, bool), TextureHandle>,

    pub pos_x: f32,
    pub pos_y: f32,
    pub vel_x: f32,
    pub vel_y: f32,
    pub facing_left: bool,
    initialized_pos: bool,

    pub state: PetState,
    pub pet_size: u32,
    pub wander_enabled: bool,
    pub gravity_enabled: bool,
    pub ghost_mode: bool,
    pub ghost_opacity: f32,
    pub break_reminder_enabled: bool,
    pub break_reminder_minutes: u32,
    pub sleep_after_secs: f32,
    pub quick_bar_open: bool,

    anim_elapsed: f32,
    frame_idx: usize,
    inactivity_secs: f32,
    wander_timer: f32,
    wander_phase_duration: f32,
    wander_dir: f32,
    state_override_timer: Option<f32>,
    break_elapsed_secs: f32,

    toast_text: Option<String>,
    toast_remaining: f32,
    dragging: bool,
    bounces_remaining: u8,
}

impl PetController {
    /// Creates a new [`PetController`] initialized from [`AppConfig`].
    pub fn new(config: &AppConfig) -> Self {
        let sprites = SpriteManager::new(&config.pet_skin, &config.custom_skin_dir, config.pet_size);
        Self::from_sprite_manager(sprites, config)
    }

    /// Creates a [`PetController`] with a pre-built [`SpriteManager`].
    pub fn from_sprite_manager(sprites: SpriteManager, config: &AppConfig) -> Self {
        let initial_state = if config.ghost_mode {
            PetState::Ghost
        } else {
            PetState::Idle
        };
        Self {
            sprites,
            skin_generation: 1,
            textures: HashMap::new(),
            pos_x: 0.0,
            pos_y: 0.0,
            vel_x: 0.0,
            vel_y: 0.0,
            facing_left: false,
            initialized_pos: false,
            state: initial_state,
            pet_size: config.pet_size.clamp(48, 220),
            wander_enabled: config.pet_wander,
            gravity_enabled: config.pet_gravity,
            ghost_mode: config.ghost_mode,
            ghost_opacity: config.ghost_opacity.clamp(0.15, 1.0),
            break_reminder_enabled: config.enable_break_reminder,
            break_reminder_minutes: config.break_reminder_minutes.max(1),
            sleep_after_secs: 45.0,
            quick_bar_open: false,
            anim_elapsed: 0.0,
            frame_idx: 0,
            inactivity_secs: 0.0,
            wander_timer: 0.0,
            wander_phase_duration: 4.5,
            wander_dir: -1.0,
            state_override_timer: None,
            break_elapsed_secs: 0.0,
            toast_text: None,
            toast_remaining: 0.0,
            dragging: false,
            bounces_remaining: 1,
        }
    }

    /// Synchronizes live settings from [`AppConfig`], reloading sprites only when skin/dir/size changed.
    pub fn apply_config(&mut self, config: &AppConfig) {
        let clamped_size = config.pet_size.clamp(48, 220);
        if self.sprites.skin_name() != config.pet_skin.trim()
            || self.sprites.custom_dir() != config.custom_skin_dir.trim()
            || self.sprites.size() != clamped_size
        {
            self.set_skin(&config.pet_skin, &config.custom_skin_dir, clamped_size);
        }
        self.pet_size = clamped_size;
        self.wander_enabled = config.pet_wander;
        self.gravity_enabled = config.pet_gravity;
        self.ghost_opacity = config.ghost_opacity.clamp(0.15, 1.0);
        self.break_reminder_enabled = config.enable_break_reminder;
        self.break_reminder_minutes = config.break_reminder_minutes.max(1);
        if self.ghost_mode != config.ghost_mode {
            self.set_ghost_mode(config.ghost_mode);
        }
    }

    /// Switches active skin/custom directory/size and clears cached GPU textures cleanly.
    pub fn set_skin(&mut self, skin_name: &str, custom_dir: &str, size: u32) {
        let clamped = size.clamp(48, 220);
        self.sprites = SpriteManager::new(skin_name, custom_dir, clamped);
        self.pet_size = clamped;
        self.skin_generation = self.skin_generation.wrapping_add(1);
        self.textures.clear();
        self.frame_idx = 0;
        self.anim_elapsed = 0.0;
    }

    /// Returns a reference to the underlying [`SpriteManager`].
    pub fn sprites(&self) -> &SpriteManager {
        &self.sprites
    }

    /// Returns the current animation frame index.
    pub fn frame_idx(&self) -> usize {
        self.frame_idx
    }

    /// Explicitly sets pet state and resets frame timing (and user inactivity for active states).
    pub fn set_state(&mut self, state: PetState) {
        self.set_state_internal(state);
        if !matches!(state, PetState::Sleeping | PetState::Ghost) {
            self.inactivity_secs = 0.0;
        }
    }

    fn set_state_internal(&mut self, state: PetState) {
        if self.state != state {
            self.state = state;
            self.frame_idx = 0;
            self.anim_elapsed = 0.0;
        }
    }

    /// Puts the pet into animated `Thinking` state while OCR/translation runs.
    pub fn set_thinking(&mut self) {
        self.state_override_timer = None;
        self.set_state(PetState::Thinking);
    }

    /// Puts the pet into joyful `Speaking` state for `duration_secs` before returning to Idle/Ghost.
    pub fn set_speaking(&mut self, duration_secs: f32) {
        self.state_override_timer = Some(duration_secs.max(0.4));
        self.set_state(PetState::Speaking);
    }

    /// Returns the pet back to calm `Idle` (or `Ghost` if ghost mode is enabled).
    pub fn set_idle(&mut self) {
        self.state_override_timer = None;
        self.set_state_internal(if self.ghost_mode {
            PetState::Ghost
        } else {
            PetState::Idle
        });
    }

    /// Enables or disables Ghost / Focus mode.
    pub fn set_ghost_mode(&mut self, enabled: bool) {
        self.ghost_mode = enabled;
        self.vel_x = 0.0;
        if enabled {
            self.quick_bar_open = false;
            self.set_state(PetState::Ghost);
        } else {
            self.set_state(PetState::Idle);
        }
    }

    /// Displays a floating mini toast pill above the pet for `duration_secs`.
    pub fn show_toast(&mut self, text: impl Into<String>, duration_secs: f32) {
        let msg = text.into();
        if msg.trim().is_empty() {
            self.toast_text = None;
            self.toast_remaining = 0.0;
        } else {
            self.toast_text = Some(msg);
            self.toast_remaining = duration_secs.max(0.5);
        }
    }

    /// Returns the currently visible toast message, if any.
    pub fn toast_text(&self) -> Option<&str> {
        self.toast_text.as_deref()
    }

    /// Computes recommended outer viewport dimensions to accommodate the pet, optional toast,
    /// and optional quick-action bar cleanly with zero clipping.
    pub fn window_size(&self) -> Vec2 {
        let sprite = self.pet_size as f32;
        let width = (sprite + 44.0).max(if self.quick_bar_open {
            286.0
        } else if self.toast_text.is_some() {
            260.0
        } else {
            sprite + 28.0
        });
        let toast_h = if self.toast_text.is_some() { 42.0 } else { 8.0 };
        let bar_h = if self.quick_bar_open { 40.0 } else { 8.0 };
        Vec2::new(width, sprite + toast_h + bar_h)
    }

    /// Computes the taskbar floor Y coordinate for `screen_bounds` (in logical UI points).
    pub fn floor_y(&self, screen_bounds: ScreenRect) -> f32 {
        let win_h = self.window_size().y;
        let bottom = (screen_bounds.y + screen_bounds.height as i32) as f32;
        let taskbar_margin = 24.0;
        (bottom - win_h - taskbar_margin).max(screen_bounds.y as f32)
    }

    /// Clamps the pet's current coordinates safely inside `screen_bounds` so it can never
    /// disappear off-screen on DPI or monitor resolution changes. Returns `true` if clamped.
    pub fn clamp_to_bounds(&mut self, screen_bounds: ScreenRect) -> bool {
        if screen_bounds.width == 0 || screen_bounds.height == 0 {
            return false;
        }
        let win = self.window_size();
        let min_x = screen_bounds.x as f32 + 8.0;
        let max_x = ((screen_bounds.x + screen_bounds.width as i32) as f32 - win.x - 8.0).max(min_x);
        let min_y = screen_bounds.y as f32 + 8.0;
        let max_y = ((screen_bounds.y + screen_bounds.height as i32) as f32 - win.y - 8.0).max(min_y);

        let clamped_x = self.pos_x.clamp(min_x, max_x);
        let clamped_y = self.pos_y.clamp(min_y, max_y);
        let changed = (clamped_x - self.pos_x).abs() >= 0.5 || (clamped_y - self.pos_y).abs() >= 0.5;
        self.pos_x = clamped_x;
        self.pos_y = clamped_y;
        changed
    }

    /// Resets the pet to a guaranteed clearly visible spot near the bottom-right of
    /// `screen_bounds` (above the taskbar) and wakes it from sleep.
    pub fn reset_to_visible_spot(&mut self, screen_bounds: ScreenRect) {
        let win = self.window_size();
        let min_x = screen_bounds.x as f32 + 16.0;
        let max_x =
            ((screen_bounds.x + screen_bounds.width as i32) as f32 - win.x - 36.0).max(min_x);
        self.pos_x = max_x;
        self.pos_y = self.floor_y(screen_bounds);
        self.initialized_pos = true;
        self.vel_x = 0.0;
        self.vel_y = 0.0;
        self.inactivity_secs = 0.0;
        if self.state == PetState::Sleeping {
            self.set_idle();
        }
    }

    /// Begins a user drag operation on the pet.
    pub fn start_drag(&mut self) {
        self.dragging = true;
        self.vel_x = 0.0;
        self.vel_y = 0.0;
        self.quick_bar_open = false;
        self.inactivity_secs = 0.0;
        self.bounces_remaining = 1;
        self.set_state(PetState::Dragged);
    }

    /// Updates dragged pet position in virtual desktop space and returns `MoveWindow`.
    pub fn drag_by(&mut self, dx: f32, dy: f32, screen_bounds: ScreenRect) -> PetAction {
        let win = self.window_size();
        let min_x = screen_bounds.x as f32;
        let max_x = ((screen_bounds.x + screen_bounds.width as i32) as f32 - win.x).max(min_x);
        let min_y = screen_bounds.y as f32;
        let max_y = ((screen_bounds.y + screen_bounds.height as i32) as f32 - win.y).max(min_y);

        self.pos_x = (self.pos_x + dx).clamp(min_x, max_x);
        self.pos_y = (self.pos_y + dy).clamp(min_y, max_y);
        if dx.abs() > 0.5 {
            self.facing_left = dx < 0.0;
        }
        PetAction::MoveWindow(self.pos_x, self.pos_y)
    }

    /// Ends a user drag operation, entering `Falling` if released above the floor with gravity on.
    pub fn end_drag(&mut self, screen_bounds: ScreenRect) {
        self.dragging = false;
        let floor = self.floor_y(screen_bounds);
        if self.gravity_enabled && self.pos_y < floor - 4.0 {
            self.vel_y = 0.0;
            self.bounces_remaining = 1;
            self.set_state_internal(PetState::Falling);
        } else {
            self.set_idle();
        }
    }

    /// Deterministic delta-time physics, timers, wandering, auto-sleep, and break reminder tick.
    pub fn tick(&mut self, dt_raw: f32, screen_bounds: ScreenRect) -> Vec<PetAction> {
        let dt = dt_raw.clamp(0.0, 0.1);
        let mut actions = Vec::new();
        let floor = self.floor_y(screen_bounds);
        let win = self.window_size();
        let min_x = screen_bounds.x as f32 + 12.0;
        let max_x =
            ((screen_bounds.x + screen_bounds.width as i32) as f32 - win.x - 12.0).max(min_x);

        // Place neatly at bottom-right above taskbar on first valid screen bounds
        if !self.initialized_pos && screen_bounds.width > 0 && screen_bounds.height > 0 {
            self.pos_x = (max_x - 36.0).max(min_x);
            self.pos_y = floor;
            self.initialized_pos = true;
            actions.push(PetAction::MoveWindow(self.pos_x, self.pos_y));
        }

        // 1. Sprite frame advance
        let fps = state_fps(self.state);
        self.anim_elapsed += dt;
        let frame_dur = 1.0 / fps;
        if self.anim_elapsed >= frame_dur {
            let steps = (self.anim_elapsed / frame_dur).floor() as usize;
            self.anim_elapsed -= steps as f32 * frame_dur;
            let count = self.sprites.frame_count(self.state);
            self.frame_idx = (self.frame_idx + steps) % count;
        }

        // 2. Toast timer
        if self.toast_remaining > 0.0 {
            self.toast_remaining -= dt;
            if self.toast_remaining <= 0.0 {
                self.toast_remaining = 0.0;
                self.toast_text = None;
            }
        }

        // 3. Timed state override (e.g. Speaking -> Idle/Ghost)
        if let Some(rem) = &mut self.state_override_timer {
            *rem -= dt;
            if *rem <= 0.0 {
                self.state_override_timer = None;
                self.set_state_internal(if self.ghost_mode {
                    PetState::Ghost
                } else {
                    PetState::Idle
                });
            }
        }

        // 4. Optional break/hydration reminder
        if self.break_reminder_enabled {
            self.break_elapsed_secs += dt;
            let threshold = (self.break_reminder_minutes.max(1) as f32) * 60.0;
            if self.break_elapsed_secs >= threshold {
                self.break_elapsed_secs = 0.0;
                self.show_toast("Uống ngụm nước nghỉ mắt chút nha!", 8.0);
            }
        } else {
            self.break_elapsed_secs = 0.0;
        }

        // 5. Physics & behavioral state transitions
        let prev_x = self.pos_x;
        let prev_y = self.pos_y;

        match self.state {
            PetState::Dragged => {}
            PetState::Falling => {
                if !self.gravity_enabled {
                    self.set_idle();
                } else {
                    const GRAVITY: f32 = 1550.0;
                    self.vel_y += GRAVITY * dt;
                    self.pos_y += self.vel_y * dt;
                    if self.pos_y >= floor {
                        self.pos_y = floor;
                        if self.bounces_remaining > 0 && self.vel_y > 220.0 {
                            self.vel_y = -self.vel_y * 0.34;
                            self.bounces_remaining -= 1;
                        } else {
                            self.vel_y = 0.0;
                            self.set_idle();
                        }
                    }
                }
            }
            PetState::Idle | PetState::Walking => {
                if self.ghost_mode {
                    self.set_state_internal(PetState::Ghost);
                } else {
                    // Gently settle onto taskbar floor if slightly displaced
                    if self.gravity_enabled && self.pos_y < floor - 4.0 {
                        self.set_state_internal(PetState::Falling);
                    } else {
                        self.inactivity_secs += dt;
                        if self.inactivity_secs >= self.sleep_after_secs {
                            self.vel_x = 0.0;
                            self.set_state_internal(PetState::Sleeping);
                        } else if self.wander_enabled && !self.quick_bar_open {
                            self.wander_timer += dt;
                            if self.state == PetState::Idle {
                                if self.wander_timer >= self.wander_phase_duration {
                                    self.wander_timer = 0.0;
                                    self.wander_phase_duration = 3.2;
                                    // Pick direction toward interior if near an edge
                                    if self.pos_x <= min_x + 40.0 {
                                        self.wander_dir = 1.0;
                                    } else if self.pos_x >= max_x - 40.0 {
                                        self.wander_dir = -1.0;
                                    } else {
                                        self.wander_dir = -self.wander_dir;
                                    }
                                    self.vel_x = self.wander_dir * 54.0;
                                    self.facing_left = self.vel_x < 0.0;
                                    self.set_state_internal(PetState::Walking);
                                }
                            } else {
                                self.pos_x += self.vel_x * dt;
                                if self.pos_x <= min_x {
                                    self.pos_x = min_x;
                                    self.wander_dir = 1.0;
                                    self.vel_x = 54.0;
                                    self.facing_left = false;
                                } else if self.pos_x >= max_x {
                                    self.pos_x = max_x;
                                    self.wander_dir = -1.0;
                                    self.vel_x = -54.0;
                                    self.facing_left = true;
                                }
                                if self.wander_timer >= self.wander_phase_duration {
                                    self.wander_timer = 0.0;
                                    self.wander_phase_duration = 5.0;
                                    self.vel_x = 0.0;
                                    self.set_state_internal(PetState::Idle);
                                }
                            }
                        } else if self.state == PetState::Walking {
                            self.vel_x = 0.0;
                            self.set_state_internal(PetState::Idle);
                        }
                    }
                }
            }
            PetState::Sleeping | PetState::Thinking | PetState::Speaking | PetState::Ghost => {}
        }

        if (self.pos_x - prev_x).abs() > 0.25 || (self.pos_y - prev_y).abs() > 0.25 {
            actions.push(PetAction::MoveWindow(self.pos_x, self.pos_y));
        }

        actions
    }

    /// Renders the pet sprite, optional toast pill, quick-action bar, and context menu.
    pub fn render(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        screen_bounds: ScreenRect,
    ) -> Vec<PetAction> {
        let dt = ctx.input(|i| {
            if i.unstable_dt > 0.0 && i.unstable_dt < 1.0 {
                i.unstable_dt
            } else {
                1.0 / 60.0
            }
        });
        let mut actions = self.tick(dt, screen_bounds);

        // Request smooth repaint rate (60fps when moving/falling, lower power during calm idle)
        let repaint_ms = match self.state {
            PetState::Walking | PetState::Falling | PetState::Dragged => 16,
            PetState::Thinking | PetState::Speaking => 33,
            PetState::Idle | PetState::Sleeping | PetState::Ghost => 120,
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            // 1. Mini toast pill above pet
            if let Some(msg) = self.toast_text.clone() {
                Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(24, 24, 38, 236))
                    .stroke(Stroke::new(1.1_f32, Color32::from_rgb(168, 130, 255)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(10, 5))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(msg)
                                .size(12.0)
                                .color(Color32::from_rgb(236, 240, 252)),
                        );
                    });
                ui.add_space(3.0);
            }

            // 2. Interactive animated sprite
            let tex = self.texture_for_current_frame(ctx);
            let sprite_vec = Vec2::splat(self.pet_size as f32);
            let tint = if self.ghost_mode {
                Color32::from_rgba_unmultiplied(
                    255,
                    255,
                    255,
                    (self.ghost_opacity * 255.0).round() as u8,
                )
            } else {
                Color32::WHITE
            };

            let (rect, response) = ui.allocate_exact_size(sprite_vec, Sense::click_and_drag());
            Image::new(&tex).tint(tint).paint_at(ui, rect);

            // Pointer interactions
            if response.double_clicked_by(PointerButton::Primary) {
                self.inactivity_secs = 0.0;
                self.quick_bar_open = false;
                if self.state == PetState::Sleeping {
                    self.set_idle();
                }
                actions.push(PetAction::Snip);
            } else if response.drag_started_by(PointerButton::Primary) {
                self.start_drag();
            } else if response.dragged_by(PointerButton::Primary) {
                let delta = response.drag_delta();
                if delta.length_sq() > 0.0 {
                    actions.push(self.drag_by(delta.x, delta.y, screen_bounds));
                }
            } else if response.drag_stopped_by(PointerButton::Primary) {
                self.end_drag(screen_bounds);
            } else if response.clicked_by(PointerButton::Primary) {
                self.inactivity_secs = 0.0;
                if self.state == PetState::Sleeping {
                    self.set_idle();
                }
                self.quick_bar_open = !self.quick_bar_open;
            }

            // Right-click menu: on Windows emit OpenNativeMenu so the OS popup floats cleanly
            // outside the compact transparent pet window without clipping.
            if cfg!(target_os = "windows") {
                if response.secondary_clicked() {
                    self.inactivity_secs = 0.0;
                    if self.state == PetState::Sleeping {
                        self.set_idle();
                    }
                    actions.push(PetAction::OpenNativeMenu);
                }
            } else {
                // Rich Vietnamese right-click context menu (non-Windows)
                response.context_menu(|ui| {
                    ui.set_min_width(215.0);
                    if ui.button("🔍 Khoanh vùng dịch (Alt+Q)").clicked() {
                        actions.push(PetAction::Snip);
                        ui.close_menu();
                    }
                    if ui.button("Dịch Clipboard (Alt+T)").clicked() {
                        actions.push(PetAction::ClipboardTranslate);
                        ui.close_menu();
                    }
                    if ui.button("💬 Khung phụ đề Live (Alt+L)").clicked() {
                        actions.push(PetAction::ToggleLiveBox);
                        ui.close_menu();
                    }
                    if ui.button("⌨ Nhập nhanh (Alt+I)").clicked() {
                        actions.push(PetAction::QuickInput);
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("★ Lịch sử & Sổ từ").clicked() {
                        actions.push(PetAction::OpenHistory);
                        ui.close_menu();
                    }
                    if ui.button("⚙ Cài đặt & Azure F0").clicked() {
                        actions.push(PetAction::OpenSettings);
                        ui.close_menu();
                    }
                    ui.separator();

                    let mut ghost = self.ghost_mode;
                    if ui.checkbox(&mut ghost, "👻 Chế độ Ghost / Tập trung").changed() {
                        self.set_ghost_mode(ghost);
                        actions.push(PetAction::ToggleGhost(ghost));
                        ui.close_menu();
                    }

                    ui.menu_button("✨ Đổi nhân vật (Skin)", |ui| {
                        let choices = [
                            ("mochi_cat", "🐱 Mochi Cat"),
                            ("shiba_pup", "🐶 Shiba Pup"),
                            ("pixel_slime", "✨ Pixel Slime"),
                        ];
                        for (id, label) in choices {
                            let selected = self.sprites.skin_name() == id;
                            if ui.selectable_label(selected, label).clicked() {
                                actions.push(PetAction::SwitchSkin(id.to_string()));
                                ui.close_menu();
                            }
                        }
                        if !self.sprites.custom_dir().is_empty() {
                            let selected = self.sprites.skin_name() == "custom";
                            if ui.selectable_label(selected, "🖼 Shimeji tùy chỉnh").clicked() {
                                actions.push(PetAction::SwitchSkin("custom".to_string()));
                                ui.close_menu();
                            }
                        }
                    });

                    ui.separator();
                    if ui.button("Ẩn xuống khay hệ thống").clicked() {
                        actions.push(PetAction::HideToTray);
                        ui.close_menu();
                    }
                    if ui.button("× Thoát Pili").clicked() {
                        actions.push(PetAction::Quit);
                        ui.close_menu();
                    }
                });
            }

            // 3. Single-click compact floating quick-action bar
            if self.quick_bar_open {
                ui.add_space(3.0);
                Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(24, 24, 38, 240))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(84, 86, 114)))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            if quick_bar_btn(ui, "Snip", "Khoanh vùng dịch (Alt+Q)", false) {
                                self.quick_bar_open = false;
                                actions.push(PetAction::Snip);
                            }
                            if quick_bar_btn(ui, "Clip", "Dịch Clipboard (Alt+T)", false) {
                                self.quick_bar_open = false;
                                actions.push(PetAction::ClipboardTranslate);
                            }
                            if quick_bar_btn(ui, "Live", "Bật/tắt khung phụ đề Live (Alt+L)", false)
                            {
                                self.quick_bar_open = false;
                                actions.push(PetAction::ToggleLiveBox);
                            }
                            if quick_bar_btn(ui, "Type", "Nhập văn bản nhanh (Alt+I)", false) {
                                self.quick_bar_open = false;
                                actions.push(PetAction::QuickInput);
                            }
                            if quick_bar_btn(
                                ui,
                                "Ghost",
                                "Bật/tắt chế độ tập trung Ghost (Alt+G)",
                                self.ghost_mode,
                            ) {
                                let next = !self.ghost_mode;
                                self.set_ghost_mode(next);
                                actions.push(PetAction::ToggleGhost(next));
                            }
                            if quick_bar_btn(ui, "⚙", "Cài đặt & Microsoft Azure F0", false) {
                                self.quick_bar_open = false;
                                actions.push(PetAction::OpenSettings);
                            }
                        });
                    });
            }
        });

        actions
    }

    fn texture_for_current_frame(&mut self, ctx: &Context) -> TextureHandle {
        let count = self.sprites.frame_count(self.state);
        let idx = self.frame_idx % count;
        let key = (self.skin_generation, self.state, idx, self.facing_left);
        if let Some(handle) = self.textures.get(&key) {
            return handle.clone();
        }
        let img = self.sprites.get_frame_rgba(self.state, idx, self.facing_left);
        let name = format!(
            "pili_pet_{}_{}_{}_{}",
            self.skin_generation,
            self.state.as_str(),
            idx,
            self.facing_left
        );
        let handle = ctx.load_texture(name, (*img).clone(), TextureOptions::LINEAR);
        self.textures.insert(key, handle.clone());
        handle
    }
}

fn quick_bar_btn(ui: &mut Ui, label: &str, tooltip: &str, active: bool) -> bool {
    let fill = if active {
        Color32::from_rgb(124, 88, 232)
    } else {
        Color32::from_rgb(44, 46, 66)
    };
    let fg = Color32::from_rgb(236, 240, 252);
    ui.add(
        egui::Button::new(RichText::new(label).size(11.5).color(fg).strong())
            .fill(fill)
            .corner_radius(CornerRadius::same(7)),
    )
    .on_hover_text(tooltip)
    .clicked()
}

const fn state_fps(state: PetState) -> f32 {
    match state {
        PetState::Idle => 2.2,
        PetState::Walking => 6.0,
        PetState::Sleeping => 1.6,
        PetState::Dragged => 6.5,
        PetState::Falling => 7.5,
        PetState::Thinking => 4.5,
        PetState::Speaking => 5.5,
        PetState::Ghost => 1.5,
    }
}
