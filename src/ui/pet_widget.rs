//! 60fps Desktop Companion state-machine, free-floating native OS drag, smooth spring
//! animations, compact 3-mode WLOP portrait medallion, minimalist 5-icon capsule dock,
//! and quick theme-switching context menu.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Duration;

use egui::{
    Color32, Context, CornerRadius, CursorIcon, Frame, Image, Margin, PointerButton, Pos2, Rect,
    RichText, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::assets::{SpriteManager, WLOP_AVATARS};
use crate::models::{AppConfig, PetState, ScreenRect};
use crate::ui::icons::{draw_sakura_charm, paint_icon, PiliIcon};
use crate::ui::theme::{
    font_regular, paint_liquid_glass_surface, ThemePalette, UiThemeMode,
};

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
    /// Cycles cleanly to the next embedded WLOP portrait avatar.
    CycleWlopAvatar,
    /// Switches active UI theme mode (`"obsidian"`, `"porcelain"`, or `"sakura"`).
    SetTheme(String),
    HideToTray,
    Quit,
    MoveWindow(f32, f32),
    /// Hands window movement off to the native OS compositor (zero-jitter DWM drag on Windows).
    StartNativeDrag,
    /// Emitted when user finishes moving the pet so its free-floating coordinates can be saved.
    PositionSettled(f32, f32),
    /// Requests the platform native context menu (unclipped by the small pet viewport on Windows).
    OpenNativeMenu,
}

/// Outer transparent margin so 6-layer feathered shadows and hover scale never clip at viewport edges.
const SHADOW_PAD_X: f32 = 12.0;
const SHADOW_PAD_TOP: f32 = 12.0;
const SHADOW_PAD_BOTTOM: f32 = 15.0;
const DOCK_GAP: f32 = 10.0;
const HORIZ_DOCK_W: f32 = 196.0;
const HORIZ_DOCK_H: f32 = 44.0;
const VERT_DOCK_W: f32 = 44.0;
const VERT_DOCK_H: f32 = 196.0;
const TOAST_SLOT_H: f32 = 34.0;

/// Pure state-machine + smooth 60fps spring animations & 3-mode `egui` renderer for Pili.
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

    theme_mode: UiThemeMode,
    glass_opacity: f32,

    anim_elapsed: f32,
    visual_time: f32,
    hover_progress: f32,
    dock_progress: f32,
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
    native_drag_active: bool,
    press_origin: Option<Pos2>,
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
        let (pos_x, pos_y, initialized_pos) = match (config.pet_pos_x, config.pet_pos_y) {
            (Some(x), Some(y)) if x.is_finite() && y.is_finite() => (x, y, true),
            _ => (0.0, 0.0, false),
        };
        let glass_opacity = if config.glass_opacity.is_finite() {
            config.glass_opacity.clamp(0.35, 1.0)
        } else {
            0.88
        };
        Self {
            sprites,
            skin_generation: 1,
            textures: HashMap::new(),
            pos_x,
            pos_y,
            vel_x: 0.0,
            vel_y: 0.0,
            facing_left: false,
            initialized_pos,
            state: initial_state,
            pet_size: config.pet_size.clamp(48, 220),
            wander_enabled: config.pet_wander,
            gravity_enabled: config.pet_gravity,
            ghost_mode: config.ghost_mode,
            ghost_opacity: config.ghost_opacity.clamp(0.15, 1.0),
            break_reminder_enabled: config.enable_break_reminder,
            break_reminder_minutes: config.break_reminder_minutes.max(1),
            sleep_after_secs: 90.0,
            quick_bar_open: false,
            theme_mode: UiThemeMode::from_str_lossy(&config.theme),
            glass_opacity,
            anim_elapsed: 0.0,
            visual_time: 0.0,
            hover_progress: 0.0,
            dock_progress: 0.0,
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
            native_drag_active: false,
            press_origin: None,
            bounces_remaining: 1,
        }
    }

    /// Updates the active 3-mode visual theme (`"obsidian"`, `"porcelain"`, `"sakura"`)
    /// and glass translucency for the floating companion medallion & capsule dock.
    pub fn set_theme(&mut self, theme: &str, glass_opacity: f32) {
        self.theme_mode = UiThemeMode::from_str_lossy(theme);
        if glass_opacity.is_finite() {
            self.glass_opacity = glass_opacity.clamp(0.35, 1.0);
        }
    }

    /// Returns the active [`UiThemeMode`] rendered by this pet widget.
    pub fn theme_mode(&self) -> UiThemeMode {
        self.theme_mode
    }

    /// Returns whether the pet already has a saved or initialized desktop position.
    pub fn has_initialized_pos(&self) -> bool {
        self.initialized_pos
    }

    /// Returns whether a native OS drag gesture is currently active.
    pub fn is_native_drag_active(&self) -> bool {
        self.native_drag_active
    }

    /// Updates internal coordinates when the OS compositor moves the pet window natively.
    pub fn sync_external_position(&mut self, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            self.pos_x = x;
            self.pos_y = y;
            self.initialized_pos = true;
        }
    }

    /// Completes a native OS drag gesture and returns [`PetAction::PositionSettled`] when ready.
    pub fn finish_native_drag(&mut self, screen_bounds: ScreenRect) -> Option<PetAction> {
        if !self.native_drag_active {
            return None;
        }
        self.native_drag_active = false;
        self.end_drag(screen_bounds);
        Some(PetAction::PositionSettled(self.pos_x, self.pos_y))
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
        self.set_theme(&config.theme, config.glass_opacity);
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

    /// Computes outer viewport dimensions around the circular portrait medallion,
    /// theme-specific 5-icon capsule dock (horizontal-left on Obsidian/Porcelain;
    /// vertical-right on Sakura Atelier), optional toast pill, and shadow breathing room.
    pub fn window_size(&self) -> Vec2 {
        let sprite = self.pet_size as f32;
        let dock_visible = self.quick_bar_open || self.dock_progress > 0.02;
        let toast_h = if self.toast_text.is_some() {
            TOAST_SLOT_H
        } else {
            0.0
        };

        if !dock_visible {
            // Compact medallion only (~98 × 101 at default 74px) with shadow pad
            let base_w = sprite + SHADOW_PAD_X * 2.0;
            let base_h = sprite + SHADOW_PAD_TOP + SHADOW_PAD_BOTTOM;
            let width = if self.toast_text.is_some() {
                base_w.max(244.0)
            } else {
                base_w
            };
            return Vec2::new(width, base_h + toast_h);
        }

        match self.theme_mode {
            UiThemeMode::Obsidian | UiThemeMode::Porcelain => {
                // Horizontal Dynamic-Island 5-icon capsule cleanly to the LEFT of the circular avatar
                let w = SHADOW_PAD_X * 2.0 + HORIZ_DOCK_W + DOCK_GAP + sprite;
                let h = SHADOW_PAD_TOP + sprite.max(HORIZ_DOCK_H) + SHADOW_PAD_BOTTOM + toast_h;
                Vec2::new(w, h)
            }
            UiThemeMode::Sakura => {
                // Slender vertical cream-rose 5-icon capsule cleanly to the RIGHT of the circular avatar
                let base_w = SHADOW_PAD_X * 2.0 + sprite + DOCK_GAP + VERT_DOCK_W;
                let w = if self.toast_text.is_some() {
                    base_w.max(244.0)
                } else {
                    base_w
                };
                let h = SHADOW_PAD_TOP + sprite.max(VERT_DOCK_H) + SHADOW_PAD_BOTTOM + toast_h;
                Vec2::new(w, h)
            }
        }
    }

    /// Computes the taskbar floor Y coordinate for `screen_bounds` (in logical UI points).
    pub fn floor_y(&self, screen_bounds: ScreenRect) -> f32 {
        let win_h = self.window_size().y;
        let bottom = (screen_bounds.y + screen_bounds.height as i32) as f32;
        let taskbar_margin = 20.0;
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
        if dx.abs() > 0.5 && !self.sprites.is_avatar_medallion() {
            self.facing_left = dx < 0.0;
        }
        PetAction::MoveWindow(self.pos_x, self.pos_y)
    }

    /// Ends a user drag operation, entering `Falling` ONLY if gravity is enabled and above floor.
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

    /// Deterministic delta-time physics, spring animations, timers, wandering, auto-sleep, and break reminder tick.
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

        // Continuous visual clock (never resets on state change -> zero animation stutter!)
        self.visual_time += dt;

        // Smooth spring for quick-action capsule dock reveal/hide
        let dock_target = if self.quick_bar_open { 1.0 } else { 0.0 };
        let dock_lerp = 1.0 - (-16.0 * dt).exp();
        self.dock_progress += (dock_target - self.dock_progress) * dock_lerp;
        if (self.dock_progress - dock_target).abs() < 0.005 {
            self.dock_progress = dock_target;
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
                } else if self.gravity_enabled && self.pos_y < floor - 4.0 {
                    // Gently settle onto taskbar floor ONLY when gravity is explicitly enabled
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
                                if self.pos_x <= min_x + 40.0 {
                                    self.wander_dir = 1.0;
                                } else if self.pos_x >= max_x - 40.0 {
                                    self.wander_dir = -1.0;
                                } else {
                                    self.wander_dir = -self.wander_dir;
                                }
                                self.vel_x = self.wander_dir * 54.0;
                                if !self.sprites.is_avatar_medallion() {
                                    self.facing_left = self.vel_x < 0.0;
                                }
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
                                if !self.sprites.is_avatar_medallion() {
                                    self.facing_left = true;
                                }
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
            PetState::Sleeping | PetState::Thinking | PetState::Speaking | PetState::Ghost => {}
        }

        if (self.pos_x - prev_x).abs() > 0.25 || (self.pos_y - prev_y).abs() > 0.25 {
            actions.push(PetAction::MoveWindow(self.pos_x, self.pos_y));
        }

        actions
    }

    /// Renders the 3-mode floating portrait medallion, minimalist 5-icon capsule dock
    /// (horizontal-left on Obsidian/Porcelain, vertical-right on Sakura Atelier),
    /// optional mini toast pill, and context menu.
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

        let is_animating_smoothly = self.hover_progress > 0.01
            || (self.dock_progress > 0.01 && self.dock_progress < 0.99)
            || matches!(
                self.state,
                PetState::Walking
                    | PetState::Falling
                    | PetState::Dragged
                    | PetState::Thinking
                    | PetState::Speaking
            );

        // Smooth 60fps during interactions/active animations, calm 30fps gentle float in idle
        let repaint_ms = if is_animating_smoothly {
            16
        } else if self.sprites.is_avatar_medallion() {
            33
        } else {
            66
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        let palette = ThemePalette::from_mode_and_opacity(self.theme_mode, self.glass_opacity);
        let sprite = self.pet_size as f32;
        let dock_visible = self.quick_bar_open || self.dock_progress > 0.02;
        let dock_p = ease_out_cubic(self.dock_progress);

        let avail = ui.available_rect_before_wrap();
        let mut content_top = avail.top() + SHADOW_PAD_TOP;

        // 1. Slim frosted mini toast pill centered cleanly above the companion (only when active)
        if let Some(msg) = self.toast_text.clone() {
            let fade = (self.toast_remaining / 0.35).clamp(0.0, 1.0);
            let [tr, tg, tb, _] = palette.text_primary.to_srgba_unmultiplied();
            let fg_col = Color32::from_rgba_unmultiplied(tr, tg, tb, (255.0 * fade).round() as u8);
            let galley = ui
                .painter()
                .layout_no_wrap(msg.clone(), font_regular(11.4), fg_col);
            let toast_w = (galley.size().x + 22.0).min((avail.width() - 16.0).max(96.0));
            let toast_h = 24.0;
            let toast_rect = Rect::from_center_size(
                Pos2::new(avail.center().x, content_top + toast_h * 0.5),
                Vec2::new(toast_w, toast_h),
            );
            paint_liquid_glass_surface(ui.painter(), toast_rect, 12.0, &palette, fade, false);
            let mut toast_ui = ui.new_child(egui::UiBuilder::new().max_rect(toast_rect));
            Frame::NONE
                .inner_margin(Margin::symmetric(10, 3))
                .show(&mut toast_ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(msg).font(font_regular(11.4)).color(fg_col));
                    });
                });
            content_top += TOAST_SLOT_H;
        }

        // 2. Compute exact theme-faithful geometry for Avatar Medallion + 5-Icon Capsule Dock
        let (avatar_slot, dock_rect_opt) = if !dock_visible {
            let slot = Rect::from_center_size(
                Pos2::new(avail.center().x, content_top + sprite * 0.5),
                Vec2::splat(sprite),
            );
            (slot, None)
        } else {
            match self.theme_mode {
                UiThemeMode::Obsidian | UiThemeMode::Porcelain => {
                    // Concept A & B: Horizontal Dynamic-Island capsule to the LEFT of the circular avatar
                    let max_dock_w = (avail.width() - SHADOW_PAD_X * 2.0 - DOCK_GAP - sprite)
                        .clamp(146.0, HORIZ_DOCK_W);
                    let group_w = max_dock_w + DOCK_GAP + sprite;
                    let start_x = (avail.center().x - group_w * 0.5).max(avail.left() + 6.0);
                    let row_cy = content_top + sprite.max(HORIZ_DOCK_H) * 0.5;

                    let slide_x = (1.0 - dock_p) * 10.0;
                    let dock_rect = Rect::from_min_size(
                        Pos2::new(start_x + slide_x, row_cy - HORIZ_DOCK_H * 0.5),
                        Vec2::new(max_dock_w, HORIZ_DOCK_H),
                    );
                    let avatar_slot = Rect::from_min_size(
                        Pos2::new(start_x + max_dock_w + DOCK_GAP, row_cy - sprite * 0.5),
                        Vec2::splat(sprite),
                    );
                    (avatar_slot, Some(dock_rect))
                }
                UiThemeMode::Sakura => {
                    // Concept C: Circular avatar on LEFT, slender vertical 5-icon capsule on RIGHT
                    // Top edge of avatar aligns cleanly with top edge of the vertical capsule!
                    let group_w = sprite + DOCK_GAP + VERT_DOCK_W;
                    let start_x = (avail.center().x - group_w * 0.5).max(avail.left() + 6.0);
                    let max_dock_h =
                        (avail.bottom() - SHADOW_PAD_BOTTOM - content_top).clamp(156.0, VERT_DOCK_H);

                    let avatar_slot =
                        Rect::from_min_size(Pos2::new(start_x, content_top), Vec2::splat(sprite));
                    let slide_x = -(1.0 - dock_p) * 8.0;
                    let dock_rect = Rect::from_min_size(
                        Pos2::new(start_x + sprite + DOCK_GAP + slide_x, content_top),
                        Vec2::new(VERT_DOCK_W, max_dock_h),
                    );
                    (avatar_slot, Some(dock_rect))
                }
            }
        };

        // Reserve full layout bounds so parent containers / tests measure accurately
        let mut union_rect = avatar_slot.expand(SHADOW_PAD_X);
        if let Some(dr) = dock_rect_opt {
            union_rect = union_rect.union(dr.expand(SHADOW_PAD_X));
        }
        ui.allocate_rect(union_rect, Sense::hover());

        // 3. Render Minimalist 5-Icon Floating Capsule Dock (Icons ONLY — zero text pills!)
        if let Some(dock_rect) = dock_rect_opt {
            if dock_p > 0.02 {
                let is_vertical = self.theme_mode == UiThemeMode::Sakura;
                let dock_radius = if is_vertical {
                    16.0
                } else {
                    dock_rect.height() * 0.5
                };
                paint_liquid_glass_surface(
                    ui.painter(),
                    dock_rect,
                    dock_radius,
                    &palette,
                    dock_p,
                    false,
                );

                let dock_items: [(PiliIcon, &str, PetAction); 5] = [
                    (
                        PiliIcon::Crop,
                        "Khoanh vùng dịch (Alt+Q)",
                        PetAction::Snip,
                    ),
                    (
                        PiliIcon::Search,
                        "Tra từ & Dịch nhanh Việt ↔ Anh (Alt+I)",
                        PetAction::QuickInput,
                    ),
                    (
                        PiliIcon::Clipboard,
                        "Dịch Clipboard (Alt+T)",
                        PetAction::ClipboardTranslate,
                    ),
                    (
                        PiliIcon::Waveform,
                        "Phụ đề Live (Alt+L)",
                        PetAction::ToggleLiveBox,
                    ),
                    (
                        PiliIcon::Gear,
                        "Cài đặt & Giao diện",
                        PetAction::OpenSettings,
                    ),
                ];

                let pad_main = 6.0_f32;
                let count = dock_items.len() as f32;
                let mut item_rects = Vec::with_capacity(5);
                if is_vertical {
                    let usable_h = (dock_rect.height() - pad_main * 2.0).max(120.0);
                    let cell_h = usable_h / count;
                    for i in 0..5 {
                        let cy = dock_rect.top() + pad_main + cell_h * (i as f32 + 0.5);
                        let box_s = cell_h.min(dock_rect.width() - 8.0).min(34.0);
                        item_rects.push(Rect::from_center_size(
                            Pos2::new(dock_rect.center().x, cy),
                            Vec2::splat(box_s),
                        ));
                    }
                } else {
                    let usable_w = (dock_rect.width() - pad_main * 2.0).max(130.0);
                    let cell_w = usable_w / count;
                    for i in 0..5 {
                        let cx = dock_rect.left() + pad_main + cell_w * (i as f32 + 0.5);
                        let box_s = cell_w.min(dock_rect.height() - 8.0).min(34.0);
                        item_rects.push(Rect::from_center_size(
                            Pos2::new(cx, dock_rect.center().y),
                            Vec2::splat(box_s),
                        ));
                    }
                }

                // Collect responses first so we know if any icon is hovered (subtle resting
                // accent on the primary Crop icon only when no other icon is hovered on Obsidian/Sakura!)
                let mut responses = Vec::with_capacity(5);
                let mut any_hovered = false;
                for (i, &(_, tooltip, _)) in dock_items.iter().enumerate() {
                    let resp = ui
                        .interact(
                            item_rects[i],
                            ui.id().with(("pili_dock_icon", i)),
                            Sense::click(),
                        )
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(tooltip);
                    any_hovered |= resp.hovered();
                    responses.push(resp);
                }

                for (i, (icon, _, action)) in dock_items.into_iter().enumerate() {
                    let resp = &responses[i];
                    let rect = item_rects[i];
                    let hovered = resp.hovered();
                    let pressed = resp.is_pointer_button_down_on();
                    let resting_primary = i == 0
                        && !any_hovered
                        && matches!(self.theme_mode, UiThemeMode::Obsidian | UiThemeMode::Sakura);

                    paint_dock_icon_slot(
                        ui,
                        rect,
                        icon,
                        hovered,
                        pressed,
                        resting_primary,
                        dock_p,
                        &palette,
                    );

                    if resp.clicked() {
                        self.quick_bar_open = false;
                        actions.push(action);
                    }
                }
            }
        }

        // 4. Compact Circular WLOP Portrait Medallion (smooth spring hover & native OS drag)
        let tex = self.texture_for_current_frame(ctx);
        let response = ui.interact(
            avatar_slot,
            ui.id().with("pili_pet_medallion"),
            Sense::click_and_drag(),
        );

        let hovered = response.hovered() || self.dragging || self.native_drag_active;
        let hover_target = if hovered { 1.0 } else { 0.0 };
        let hover_lerp = 1.0 - (-14.0 * dt).exp();
        self.hover_progress += (hover_target - self.hover_progress) * hover_lerp;

        if self.dragging || self.native_drag_active {
            ctx.set_cursor_icon(CursorIcon::Grabbing);
        } else if response.hovered() {
            ctx.set_cursor_icon(CursorIcon::Grab);
        }

        // Gentle subtle floating levitation (pauses softly when hovered/dragged)
        let float_amp = if matches!(self.state, PetState::Dragged | PetState::Falling) {
            0.0
        } else {
            1.8 * (1.0 - self.hover_progress * 0.65)
        };
        let bob_y = (self.visual_time * 2.0).sin() * float_amp;
        let scale = 1.0 + 0.042 * self.hover_progress;

        let center = Pos2::new(avatar_slot.center().x, avatar_slot.center().y + bob_y);
        let draw_size = Vec2::splat(sprite * scale);
        let draw_rect = Rect::from_center_size(center, draw_size);
        let orb_radius = draw_size.x * 0.475;

        let ghost_alpha = if self.ghost_mode {
            self.ghost_opacity
        } else {
            1.0
        };

        // Soft feathered contact drop shadow strictly hugging the portrait (ZERO giant halo!)
        if self.sprites.is_avatar_medallion() {
            paint_medallion_backdrop(
                ui.painter(),
                center,
                orb_radius,
                self.state,
                self.visual_time,
                self.hover_progress,
                ghost_alpha,
                &palette,
            );
        }

        let tint = Color32::from_rgba_unmultiplied(
            255,
            255,
            255,
            (ghost_alpha * 255.0).round() as u8,
        );
        Image::new(&tex).tint(tint).paint_at(ui, draw_rect);

        // Theme-specific medallion rim & status charm (emerald dot on Obsidian/Porcelain; vector sakura on Sakura)
        if self.sprites.is_avatar_medallion() {
            paint_medallion_foreground_ring(
                ui.painter(),
                center,
                orb_radius,
                self.state,
                self.visual_time,
                self.hover_progress,
                ghost_alpha,
                &palette,
            );
        }

        // Pointer interactions with a 4.5px deadzone so click / double-click NEVER collide
        // with native OS `ViewportCommand::StartDrag`!
        let primary_down = ctx.input(|i| i.pointer.primary_down());
        if response.is_pointer_button_down_on() && primary_down {
            if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                match self.press_origin {
                    None => {
                        self.press_origin = Some(pos);
                    }
                    Some(origin)
                        if !self.native_drag_active && (pos - origin).length() >= 4.5 =>
                    {
                        self.press_origin = None;
                        self.native_drag_active = true;
                        self.start_drag();
                        actions.push(PetAction::StartNativeDrag);
                    }
                    _ => {}
                }
            }
        } else {
            self.press_origin = None;
        }

        if response.double_clicked_by(PointerButton::Primary) {
            self.inactivity_secs = 0.0;
            self.quick_bar_open = false;
            if self.state == PetState::Sleeping {
                self.set_idle();
            }
            actions.push(PetAction::Snip);
        } else if response.clicked_by(PointerButton::Primary) {
            self.inactivity_secs = 0.0;
            if self.state == PetState::Sleeping {
                self.set_idle();
            }
            self.quick_bar_open = !self.quick_bar_open;
        }

        // Right-click menu: on Windows emit OpenNativeMenu so the OS popup floats unclipped;
        // on Linux/macOS show full egui context menu including the crisp 3-theme quick switcher.
        if cfg!(target_os = "windows") {
            if response.secondary_clicked() {
                self.inactivity_secs = 0.0;
                if self.state == PetState::Sleeping {
                    self.set_idle();
                }
                actions.push(PetAction::OpenNativeMenu);
            }
        } else {
            response.context_menu(|ui| {
                ui.set_min_width(240.0);
                if ui.button("Khoanh vùng dịch (Alt+Q)").clicked() {
                    actions.push(PetAction::Snip);
                    ui.close_menu();
                }
                if ui.button("Tra từ Việt ↔ Anh (Alt+I)").clicked() {
                    actions.push(PetAction::QuickInput);
                    ui.close_menu();
                }
                if ui.button("Dịch Clipboard (Alt+T)").clicked() {
                    actions.push(PetAction::ClipboardTranslate);
                    ui.close_menu();
                }
                if ui.button("Khung phụ đề Live (Alt+L)").clicked() {
                    actions.push(PetAction::ToggleLiveBox);
                    ui.close_menu();
                }
                ui.separator();

                ui.menu_button("Giao diện (3 chế độ)", |ui| {
                    for mode in UiThemeMode::all() {
                        let selected = self.theme_mode == mode;
                        if ui.selectable_label(selected, mode.display_name()).clicked() {
                            self.theme_mode = mode;
                            actions.push(PetAction::SetTheme(mode.as_str().to_string()));
                            ui.close_menu();
                        }
                    }
                });

                if ui.button("Đổi Avatar WLOP tiếp theo").clicked() {
                    actions.push(PetAction::CycleWlopAvatar);
                    ui.close_menu();
                }
                if ui.button("Lịch sử & Sổ từ").clicked() {
                    actions.push(PetAction::OpenHistory);
                    ui.close_menu();
                }
                if ui.button("Cài đặt & Azure F0").clicked() {
                    actions.push(PetAction::OpenSettings);
                    ui.close_menu();
                }
                ui.separator();

                let mut ghost = self.ghost_mode;
                if ui.checkbox(&mut ghost, "Chế độ Ghost / Tập trung").changed() {
                    self.set_ghost_mode(ghost);
                    actions.push(PetAction::ToggleGhost(ghost));
                    ui.close_menu();
                }

                ui.menu_button("Chọn nhân vật / Avatar", |ui| {
                    for (idx, &(id, label, _)) in WLOP_AVATARS.iter().enumerate() {
                        let selected = self.sprites.skin_name() == id;
                        if ui
                            .selectable_label(selected, format!("{}. {label}", idx + 1))
                            .clicked()
                        {
                            actions.push(PetAction::SwitchSkin(id.to_string()));
                            ui.close_menu();
                        }
                    }
                    ui.separator();
                    let choices = [
                        ("mochi_cat", "Mochi Cat"),
                        ("shiba_pup", "Shiba Pup"),
                        ("pixel_slime", "Pixel Slime"),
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
                        if ui.selectable_label(selected, "Shimeji tùy chỉnh").clicked() {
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
                if ui.button("Thoát Pili").clicked() {
                    actions.push(PetAction::Quit);
                    ui.close_menu();
                }
            });
        }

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

/// Paints a single minimalist vector icon slot inside the floating 5-icon capsule dock:
/// - **Obsidian**: smooth circular translucent pearl highlight on hover/primary slot
/// - **Porcelain**: clean monochrome icons on frosted white with airy soft circle on hover
/// - **Sakura Atelier**: warm rose-taupe hairline icons with soft blush rounded square on hover/primary slot
#[allow(clippy::too_many_arguments)]
fn paint_dock_icon_slot(
    ui: &Ui,
    rect: Rect,
    icon: PiliIcon,
    hovered: bool,
    pressed: bool,
    resting_primary: bool,
    alpha: f32,
    palette: &ThemePalette,
) {
    let painter = ui.painter();
    let a = alpha.clamp(0.0, 1.0);
    let highlighted = hovered || pressed || resting_primary;

    if highlighted {
        let bg = match palette.mode {
            UiThemeMode::Obsidian => {
                let base = if pressed {
                    Color32::from_rgb(64, 72, 86)
                } else if hovered {
                    Color32::from_rgb(54, 61, 74)
                } else {
                    palette.icon_active_bg
                };
                base.linear_multiply(a)
            }
            UiThemeMode::Porcelain => {
                let base = if pressed {
                    palette.icon_active_bg
                } else {
                    Color32::from_rgb(232, 240, 253)
                };
                base.linear_multiply(a)
            }
            UiThemeMode::Sakura => {
                let base = if pressed {
                    Color32::from_rgb(241, 198, 209)
                } else if hovered {
                    Color32::from_rgb(244, 208, 217)
                } else {
                    palette.icon_active_bg
                };
                base.linear_multiply(a)
            }
        };

        if palette.mode == UiThemeMode::Sakura {
            painter.rect_filled(rect, CornerRadius::same(10), bg);
        } else {
            let circle_r = (rect.width().min(rect.height()) * 0.5).max(14.0);
            painter.circle_filled(rect.center(), circle_r, bg);
        }
    }

    let base_col = match palette.mode {
        UiThemeMode::Obsidian => {
            if hovered || resting_primary {
                palette.text_primary
            } else {
                Color32::from_rgb(198, 206, 220)
            }
        }
        UiThemeMode::Porcelain => {
            if hovered {
                palette.accent
            } else {
                Color32::from_rgb(64, 74, 92)
            }
        }
        UiThemeMode::Sakura => {
            if hovered || resting_primary {
                palette.tag_fg
            } else {
                Color32::from_rgb(118, 92, 100)
            }
        }
    };
    let [r, g, b, ca] = base_col.to_srgba_unmultiplied();
    let icon_col = Color32::from_rgba_unmultiplied(r, g, b, (ca as f32 * a).round() as u8);
    let icon_size = (rect.width().min(rect.height()) * 0.52).clamp(15.0, 17.5);
    paint_icon(painter, rect.center(), icon_size, icon, icon_col);
}

/// Paints a soft, natural multi-layer ambient drop shadow behind the compact circular avatar medallion
/// — zero giant halo bubble!
#[allow(clippy::too_many_arguments)]
fn paint_medallion_backdrop(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    state: PetState,
    t: f32,
    hover: f32,
    alpha_scale: f32,
    palette: &ThemePalette,
) {
    let a = alpha_scale.clamp(0.0, 1.0);
    let (sr, sg, sb, peak): (u8, u8, u8, f32) = match palette.mode {
        UiThemeMode::Obsidian => (4, 6, 12, 84.0 + hover * 18.0),
        UiThemeMode::Porcelain => (20, 32, 54, 28.0 + hover * 10.0),
        UiThemeMode::Sakura => (86, 48, 60, 34.0 + hover * 12.0),
    };

    const SHADOW_SHELLS: [(f32, f32, f32); 4] = [
        (6.5, 4.8, 0.11),
        (4.2, 3.2, 0.18),
        (2.2, 1.9, 0.28),
        (0.8, 1.0, 0.36),
    ];
    for (expand, dy, weight) in SHADOW_SHELLS {
        let la = (peak * weight * a).round() as u8;
        if la == 0 {
            continue;
        }
        painter.circle_filled(
            Pos2::new(center.x, center.y + dy + hover * 0.6),
            radius + expand,
            Color32::from_rgba_unmultiplied(sr, sg, sb, la),
        );
    }

    // Gentle soft ripple ring only while actively Speaking
    if state == PetState::Speaking {
        let phase = (t * 1.1).fract();
        let ripple_r = radius + 2.0 + phase * 6.0;
        let ripple_a = ((1.0 - phase) * 116.0 * a).round() as u8;
        let [ar, ag, ab, _] = palette.accent.to_srgba_unmultiplied();
        painter.circle_stroke(
            center,
            ripple_r,
            Stroke::new(1.25_f32, Color32::from_rgba_unmultiplied(ar, ag, ab, ripple_a)),
        );
    }
}

/// Paints the 3-mode circular portrait rim, optional subtle Thinking spinning arc,
/// and bottom-right status emblem (crisp emerald/mint dot on Obsidian & Porcelain;
/// adorable 5-petal vector cherry blossom on Sakura Atelier).
#[allow(clippy::too_many_arguments)]
fn paint_medallion_foreground_ring(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    state: PetState,
    t: f32,
    hover: f32,
    alpha_scale: f32,
    palette: &ThemePalette,
) {
    let a = alpha_scale.clamp(0.0, 1.0);
    let ring_r = radius + 0.4;

    // 1. Theme-specific crisp circular rim
    match palette.mode {
        UiThemeMode::Obsidian => {
            // Ultra-thin 1.35px refined silver-pearl rim (brightens softly on hover)
            let rim_col = match state {
                PetState::Thinking => {
                    Color32::from_rgba_unmultiplied(110, 231, 183, (220.0 * a).round() as u8)
                }
                PetState::Speaking => {
                    Color32::from_rgba_unmultiplied(253, 224, 71, (215.0 * a).round() as u8)
                }
                PetState::Sleeping | PetState::Ghost => {
                    Color32::from_rgb(112, 120, 138).linear_multiply(a)
                }
                _ => Color32::from_rgb(
                    lerp_u8(168, 218, hover),
                    lerp_u8(176, 226, hover),
                    lerp_u8(192, 240, hover),
                )
                .linear_multiply(a),
            };
            painter.circle_stroke(center, ring_r, Stroke::new(1.35_f32 + hover * 0.2, rim_col));
        }
        UiThemeMode::Porcelain => {
            // Crisp 2.2px pure-white glass ring + delicate translucent outer hairline
            let white_ring = Color32::from_rgba_unmultiplied(255, 255, 255, (248.0 * a).round() as u8);
            painter.circle_stroke(center, ring_r + 0.5, Stroke::new(2.2_f32, white_ring));
            let hairline = if hover > 0.05 {
                Color32::from_rgba_unmultiplied(
                    59,
                    130,
                    246,
                    ((28.0 + hover * 90.0) * a).round() as u8,
                )
            } else {
                Color32::from_rgba_unmultiplied(15, 23, 42, (26.0 * a).round() as u8)
            };
            painter.circle_stroke(center, ring_r + 1.6, Stroke::new(0.85_f32, hairline));
        }
        UiThemeMode::Sakura => {
            // Delicate 1.5px warm rose-gold rim matching Concept C
            let rose_rim = match state {
                PetState::Thinking => {
                    Color32::from_rgba_unmultiplied(226, 130, 150, (240.0 * a).round() as u8)
                }
                PetState::Sleeping | PetState::Ghost => {
                    Color32::from_rgba_unmultiplied(206, 174, 182, (150.0 * a).round() as u8)
                }
                _ => Color32::from_rgba_unmultiplied(
                    lerp_u8(236, 226, hover),
                    lerp_u8(186, 130, hover),
                    lerp_u8(192, 150, hover),
                    ((224.0 + hover * 30.0) * a).round() as u8,
                ),
            };
            painter.circle_stroke(center, ring_r + 0.3, Stroke::new(1.55_f32 + hover * 0.25, rose_rim));
        }
    }

    // 2. Smooth thin spinning rim arc while actively Thinking
    if state == PetState::Thinking {
        let head_angle = t * 4.2;
        let segments = 16usize;
        let arc_span = PI * 0.70;
        let (cr0, cg0, cb0, cr1, cg1, cb1) = match palette.mode {
            UiThemeMode::Obsidian => (110, 231, 183, 240, 246, 255),
            UiThemeMode::Porcelain => (59, 130, 246, 147, 197, 253),
            UiThemeMode::Sakura => (226, 130, 150, 250, 206, 214),
        };
        for i in 0..segments {
            let f0 = i as f32 / segments as f32;
            let f1 = (i + 1) as f32 / segments as f32;
            let a0 = head_angle - f0 * arc_span;
            let a1 = head_angle - f1 * arc_span;
            let r_arc = ring_r + 1.4;
            let p0 = Pos2::new(center.x + a0.cos() * r_arc, center.y + a0.sin() * r_arc);
            let p1 = Pos2::new(center.x + a1.cos() * r_arc, center.y + a1.sin() * r_arc);
            let tail_fade = (1.0 - f0).powf(1.35);
            let seg_a = (232.0 * tail_fade * a).round() as u8;
            let seg_col = Color32::from_rgba_unmultiplied(
                lerp_u8(cr1, cr0, 1.0 - f0),
                lerp_u8(cg1, cg0, 1.0 - f0),
                lerp_u8(cb1, cb0, 1.0 - f0),
                seg_a,
            );
            painter.line_segment([p0, p1], Stroke::new(1.9 * tail_fade + 0.6, seg_col));
        }
    }

    // 3. Bottom-right signature charm / status dot
    let emblem_angle = 0.72_f32; // ~41° bottom-right
    let emblem_pos = Pos2::new(
        center.x + emblem_angle.cos() * (ring_r - 1.2),
        center.y + emblem_angle.sin() * (ring_r - 1.2),
    );

    if palette.mode == UiThemeMode::Sakura {
        // Adorable 5-petal cherry blossom tucked on bottom-right rim (Concept C!)
        let charm_r = (radius * 0.29).clamp(8.5, 13.5);
        let charm_pos = Pos2::new(
            center.x + emblem_angle.cos() * (ring_r - 0.5),
            center.y + emblem_angle.sin() * (ring_r - 0.5),
        );
        draw_sakura_charm(painter, charm_pos, charm_r, a);
    } else {
        // Crisp emerald/mint status dot (Concept A & B!)
        let dot_col = match state {
            PetState::Thinking => palette.accent,
            PetState::Speaking => palette.gold,
            PetState::Sleeping | PetState::Ghost => Color32::from_rgb(148, 160, 180),
            _ => match palette.mode {
                UiThemeMode::Obsidian => Color32::from_rgb(104, 232, 168), // luminous mint-emerald
                UiThemeMode::Porcelain => Color32::from_rgb(34, 197, 94),  // fresh Apple emerald
                UiThemeMode::Sakura => palette.accent_rose,
            },
        };
        let outer_ring_col = match palette.mode {
            UiThemeMode::Obsidian => {
                Color32::from_rgba_unmultiplied(20, 22, 27, (242.0 * a).round() as u8)
            }
            UiThemeMode::Porcelain => {
                Color32::from_rgba_unmultiplied(255, 255, 255, (252.0 * a).round() as u8)
            }
            UiThemeMode::Sakura => Color32::WHITE,
        };
        let dot_a = (255.0 * a).round() as u8;
        painter.circle_filled(emblem_pos, 6.0, outer_ring_col);
        painter.circle_filled(
            emblem_pos,
            4.3,
            Color32::from_rgba_unmultiplied(dot_col.r(), dot_col.g(), dot_col.b(), dot_a),
        );
    }
}

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn lerp_u8(a: u8, b: u8, t: f32) -> u8 {
    let t = t.clamp(0.0, 1.0);
    (a as f32 + (b as f32 - a as f32) * t).round() as u8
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
