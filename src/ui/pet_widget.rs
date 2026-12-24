//! 60fps Desktop Companion state-machine, free-floating native OS drag, smooth spring
//! animations, compact cute portrait badge, quick-action pill dock, and context menu.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::time::Duration;

use egui::{
    Align, Color32, Context, CornerRadius, CursorIcon, Frame, Image, Layout, Margin, PointerButton,
    Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::assets::{SpriteManager, WLOP_AVATARS};
use crate::models::{AppConfig, PetState, ScreenRect};
use crate::ui::theme::{liquid_glass_surface_shape, paint_liquid_glass_surface, ThemePalette};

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

/// Pure state-machine + smooth 60fps spring animations & `egui` renderer for Pili.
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

    /// Computes snug outer viewport dimensions around the cute compact avatar plus optional
    /// mini toast pill and floating quick-action dock.
    pub fn window_size(&self) -> Vec2 {
        let sprite = self.pet_size as f32;
        let aura_pad = 12.0;
        let dock_visible = self.quick_bar_open || self.dock_progress > 0.02;
        let width = (sprite + aura_pad).max(if dock_visible {
            338.0
        } else if self.toast_text.is_some() {
            244.0
        } else {
            sprite + aura_pad
        });
        let toast_h = if self.toast_text.is_some() { 30.0 } else { 4.0 };
        let bar_h = if dock_visible { 42.0 } else { 4.0 };
        Vec2::new(width, sprite + aura_pad + toast_h + bar_h)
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

        // Smooth spring for quick-action dock reveal/hide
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
                } else {
                    // Gently settle onto taskbar floor ONLY when gravity is explicitly enabled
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
            }
            PetState::Sleeping | PetState::Thinking | PetState::Speaking | PetState::Ghost => {}
        }

        if (self.pos_x - prev_x).abs() > 0.25 || (self.pos_y - prev_y).abs() > 0.25 {
            actions.push(PetAction::MoveWindow(self.pos_x, self.pos_y));
        }

        actions
    }

    /// Renders the floating companion avatar, animated aura ring, optional toast pill,
    /// sleek glass quick-action dock, and context menu.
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

        // Smooth 60fps during interactions/active animations, silky 30fps gentle float in calm idle
        let repaint_ms = if is_animating_smoothly {
            16
        } else if self.sprites.is_avatar_medallion() {
            33
        } else {
            66
        };
        ctx.request_repaint_after(Duration::from_millis(repaint_ms));

        ui.with_layout(Layout::top_down(Align::Center), |ui| {
            let glass_palette = ThemePalette::dark();
            // 1. Slim, subtle mini toast pill above companion (only when active)
            if let Some(msg) = self.toast_text.clone() {
                let fade = (self.toast_remaining / 0.35).clamp(0.0, 1.0);
                let fg_alpha = (255.0 * fade).round() as u8;
                let toast_galley = ui.painter().layout_no_wrap(
                    msg.clone(),
                    egui::FontId::proportional(11.3),
                    Color32::WHITE,
                );
                let toast_w = (toast_galley.size().x + 22.0).min(ui.available_width() - 6.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(toast_w, 24.0),
                    Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        let rect = ui.max_rect();
                        paint_liquid_glass_surface(
                            ui.painter(),
                            rect,
                            12.0,
                            &glass_palette,
                            fade,
                            false,
                        );
                        Frame::NONE
                            .inner_margin(Margin::symmetric(10, 3))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(msg).size(11.3).color(
                                        Color32::from_rgba_unmultiplied(249, 246, 253, fg_alpha),
                                    ),
                                );
                            });
                    },
                );
                ui.add_space(3.0);
            } else {
                ui.add_space(2.0);
            }

            // 2. Cute compact floating avatar charm with smooth spring hover & native OS drag
            let tex = self.texture_for_current_frame(ctx);
            let slot_size = Vec2::splat(self.pet_size as f32 + 12.0);
            let (slot_rect, response) = ui.allocate_exact_size(slot_size, Sense::click_and_drag());

            // Smooth exponential hover spring (1.00 -> 1.05 scale)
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
                2.0 * (1.0 - self.hover_progress * 0.6)
            };
            let bob_y = (self.visual_time * 2.0).sin() * float_amp;
            let scale = 1.0 + 0.045 * self.hover_progress;

            let center = Pos2::new(slot_rect.center().x, slot_rect.center().y + bob_y);
            let draw_size = Vec2::splat(self.pet_size as f32 * scale);
            let draw_rect = Rect::from_center_size(center, draw_size);
            let orb_radius = draw_size.x * 0.475;

            let ghost_alpha = if self.ghost_mode {
                self.ghost_opacity
            } else {
                1.0
            };

            // Paint delicate soft contact shadow (zero bulky halo bubble!)
            if self.sprites.is_avatar_medallion() {
                paint_medallion_backdrop(
                    ui.painter(),
                    center,
                    orb_radius,
                    self.state,
                    self.visual_time,
                    self.hover_progress,
                    ghost_alpha,
                );
            }

            let tint = Color32::from_rgba_unmultiplied(
                255,
                255,
                255,
                (ghost_alpha * 255.0).round() as u8,
            );
            Image::new(&tex).tint(tint).paint_at(ui, draw_rect);

            // Paint clean warm-pearl edge rim & tiny cute pastel status charm dot
            if self.sprites.is_avatar_medallion() {
                paint_medallion_foreground_ring(
                    ui.painter(),
                    center,
                    orb_radius,
                    self.state,
                    self.visual_time,
                    self.hover_progress,
                    ghost_alpha,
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
                response.context_menu(|ui| {
                    ui.set_min_width(235.0);
                    if ui.button("🔍 Khoanh vùng dịch (Alt+Q)").clicked() {
                        actions.push(PetAction::Snip);
                        ui.close_menu();
                    }
                    if ui.button("📖 Tra từ Việt ↔ Anh (Alt+I)").clicked() {
                        actions.push(PetAction::QuickInput);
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
                    ui.separator();
                    if ui.button("✨ Đổi Avatar WLOP tiếp theo").clicked() {
                        actions.push(PetAction::CycleWlopAvatar);
                        ui.close_menu();
                    }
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

                    ui.menu_button("✨ Chọn nhân vật / Avatar", |ui| {
                        for (idx, &(id, label, _)) in WLOP_AVATARS.iter().enumerate() {
                            let selected = self.sprites.skin_name() == id;
                            if ui
                                .selectable_label(selected, format!("✨ {}. {label}", idx + 1))
                                .clicked()
                            {
                                actions.push(PetAction::SwitchSkin(id.to_string()));
                                ui.close_menu();
                            }
                        }
                        ui.separator();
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

            // 3. Cute compact Soft Pastel Glass floating quick-action pill dock below companion
            if self.quick_bar_open || self.dock_progress > 0.02 {
                let p = ease_out_cubic(self.dock_progress);
                ui.add_space(2.0 + (1.0 - p) * 4.0);
                let dock_w = 312.0_f32.min(ui.available_width() - 4.0);
                ui.allocate_ui_with_layout(
                    Vec2::new(dock_w, 34.0),
                    Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        let bg_idx = ui.painter().add(egui::Shape::Noop);
                        let dock_rect = ui.max_rect();
                        let inner_resp = Frame::NONE
                            .inner_margin(Margin::symmetric(7, 4))
                            .show(ui, |ui| {
                                ui.horizontal_centered(|ui| {
                                    ui.spacing_mut().item_spacing.x = 4.0;
                                    if quick_bar_btn(
                                        ui,
                                        "Khoanh",
                                        "Khoanh vùng dịch trực tiếp trên màn hình (Alt+Q)",
                                        QuickBtnTone::Primary,
                                        p,
                                    ) {
                                        self.quick_bar_open = false;
                                        actions.push(PetAction::Snip);
                                    }
                                    if quick_bar_btn(
                                        ui,
                                        "Tra từ",
                                        "Mở hộp tra từ & dịch nhanh Việt ↔ Anh (Alt+I)",
                                        QuickBtnTone::Accent,
                                        p,
                                    ) {
                                        self.quick_bar_open = false;
                                        actions.push(PetAction::QuickInput);
                                    }
                                    if quick_bar_btn(
                                        ui,
                                        "Clip",
                                        "Dịch văn bản / ảnh trong Clipboard (Alt+T)",
                                        QuickBtnTone::Subtle,
                                        p,
                                    ) {
                                        self.quick_bar_open = false;
                                        actions.push(PetAction::ClipboardTranslate);
                                    }
                                    if quick_bar_btn(
                                        ui,
                                        "Live",
                                        "Bật/tắt khung phụ đề Live (Alt+L)",
                                        QuickBtnTone::Subtle,
                                        p,
                                    ) {
                                        self.quick_bar_open = false;
                                        actions.push(PetAction::ToggleLiveBox);
                                    }
                                    if quick_bar_btn(
                                        ui,
                                        "Ảnh",
                                        "Đổi nhanh Avatar WLOP (1..8)",
                                        QuickBtnTone::Subtle,
                                        p,
                                    ) {
                                        actions.push(PetAction::CycleWlopAvatar);
                                    }
                                    if quick_bar_btn(
                                        ui,
                                        "⚙",
                                        "Cài đặt, Bộ sưu tập Avatar & Azure F0",
                                        QuickBtnTone::Subtle,
                                        p,
                                    ) {
                                        self.quick_bar_open = false;
                                        actions.push(PetAction::OpenSettings);
                                    }
                                });
                            });
                        let pill_rect = inner_resp.response.rect.union(dock_rect);
                        ui.painter().set(
                            bg_idx,
                            liquid_glass_surface_shape(pill_rect, 17.0, &glass_palette, p, false),
                        );
                    },
                );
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

/// Paints a soft, natural drop shadow behind the compact circular avatar charm — zero giant halo bubble!
fn paint_medallion_backdrop(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    state: PetState,
    t: f32,
    hover: f32,
    alpha_scale: f32,
) {
    // Soft grounded shadow directly beneath the avatar sticker
    let shadow_center = Pos2::new(center.x, center.y + 2.5 + hover * 1.0);
    painter.circle_filled(
        shadow_center,
        radius + 1.2,
        Color32::from_rgba_unmultiplied(12, 10, 20, ((56.0 + hover * 20.0) * alpha_scale).round() as u8),
    );

    // Subtle soft sakura hover blush strictly hugging the avatar (only 3px on hover)
    if hover > 0.02 {
        painter.circle_filled(
            center,
            radius + 3.0,
            Color32::from_rgba_unmultiplied(244, 152, 190, (28.0 * hover * alpha_scale).round() as u8),
        );
    }

    // Gentle soft ripple ring only while actively Speaking
    if state == PetState::Speaking {
        let phase = (t * 1.1).fract();
        let ripple_r = radius + 1.5 + phase * 5.0;
        let ripple_a = ((1.0 - phase) * 110.0 * alpha_scale).round() as u8;
        painter.circle_stroke(
            center,
            ripple_r,
            Stroke::new(
                1.2_f32,
                Color32::from_rgba_unmultiplied(254, 216, 130, ripple_a),
            ),
        );
    }
}

/// Paints a clean, cute warm-pearl rim and a tiny pastel status dot at the bottom-right corner
/// (plus a delicate spinning pastel arc closely hugging the rim while Thinking).
fn paint_medallion_foreground_ring(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    state: PetState,
    t: f32,
    hover: f32,
    alpha_scale: f32,
) {
    let ring_r = radius + 0.5;

    // 1. Clean, delicate pearl-cream sticker rim (soft sakura blush on hover)
    let ring_col = match state {
        PetState::Thinking => Color32::from_rgba_unmultiplied(
            198,
            176,
            255,
            (220.0 * alpha_scale).round() as u8,
        ),
        PetState::Speaking => Color32::from_rgba_unmultiplied(
            254,
            216,
            130,
            (225.0 * alpha_scale).round() as u8,
        ),
        PetState::Dragged => Color32::from_rgba_unmultiplied(
            246,
            162,
            196,
            (236.0 * alpha_scale).round() as u8,
        ),
        PetState::Sleeping | PetState::Ghost => Color32::from_rgba_unmultiplied(
            180,
            172,
            208,
            (130.0 * alpha_scale).round() as u8,
        ),
        _ => Color32::from_rgba_unmultiplied(
            lerp_u8(255, 248, hover),
            lerp_u8(246, 168, hover),
            lerp_u8(252, 202, hover),
            ((162.0 + hover * 72.0) * alpha_scale).round() as u8,
        ),
    };
    painter.circle_stroke(center, ring_r, Stroke::new(1.4_f32 + hover * 0.35, ring_col));

    // 2. Graceful thin spinning pastel arc strictly hugging the rim while Thinking
    if state == PetState::Thinking {
        let head_angle = t * 4.0;
        let segments = 16usize;
        let arc_span = PI * 0.72;
        for i in 0..segments {
            let f0 = i as f32 / segments as f32;
            let f1 = (i + 1) as f32 / segments as f32;
            let a0 = head_angle - f0 * arc_span;
            let a1 = head_angle - f1 * arc_span;
            let r_arc = ring_r + 1.2;
            let p0 = Pos2::new(center.x + a0.cos() * r_arc, center.y + a0.sin() * r_arc);
            let p1 = Pos2::new(center.x + a1.cos() * r_arc, center.y + a1.sin() * r_arc);
            let tail_fade = (1.0 - f0).powf(1.4);
            let seg_a = (232.0 * tail_fade * alpha_scale).round() as u8;
            let seg_col = Color32::from_rgba_unmultiplied(
                lerp_u8(198, 244, 1.0 - f0),
                lerp_u8(176, 134, 1.0 - f0),
                lerp_u8(255, 178, 1.0 - f0),
                seg_a,
            );
            painter.line_segment([p0, p1], Stroke::new(2.0 * tail_fade + 0.6, seg_col));
        }
    }

    // 3. Cute tiny pastel status charm dot tucked neatly on bottom-right rim
    let dot_angle = 0.72_f32; // ~41° bottom-right
    let dot_pos = Pos2::new(
        center.x + dot_angle.cos() * (ring_r - 1.5),
        center.y + dot_angle.sin() * (ring_r - 1.5),
    );
    let dot_col = match state {
        PetState::Thinking => Color32::from_rgb(244, 134, 178),
        PetState::Speaking => Color32::from_rgb(254, 214, 124),
        PetState::Sleeping | PetState::Ghost => Color32::from_rgb(170, 162, 206),
        _ => Color32::from_rgb(134, 238, 178),
    };
    let dot_a = (255.0 * alpha_scale).round() as u8;
    painter.circle_filled(
        dot_pos,
        5.4,
        Color32::from_rgba_unmultiplied(28, 26, 38, (235.0 * alpha_scale).round() as u8),
    );
    painter.circle_filled(
        dot_pos,
        3.9,
        Color32::from_rgba_unmultiplied(dot_col.r(), dot_col.g(), dot_col.b(), dot_a),
    );
}

#[derive(Clone, Copy)]
enum QuickBtnTone {
    Primary,
    Accent,
    Subtle,
}

fn quick_bar_btn(
    ui: &mut Ui,
    label: &str,
    tooltip: &str,
    tone: QuickBtnTone,
    alpha: f32,
) -> bool {
    let (fill, stroke_col, fg) = match tone {
        QuickBtnTone::Primary => (
            Color32::from_rgba_unmultiplied(234, 114, 158, (240.0 * alpha).round() as u8),
            Color32::from_rgba_unmultiplied(255, 240, 248, (88.0 * alpha).round() as u8),
            Color32::from_rgba_unmultiplied(255, 255, 255, (255.0 * alpha).round() as u8),
        ),
        QuickBtnTone::Accent => (
            Color32::from_rgba_unmultiplied(128, 106, 214, (192.0 * alpha).round() as u8),
            Color32::from_rgba_unmultiplied(226, 214, 255, (72.0 * alpha).round() as u8),
            Color32::from_rgba_unmultiplied(252, 248, 255, (255.0 * alpha).round() as u8),
        ),
        QuickBtnTone::Subtle => (
            Color32::from_rgba_unmultiplied(46, 44, 64, (206.0 * alpha).round() as u8),
            Color32::from_rgba_unmultiplied(255, 245, 252, (34.0 * alpha).round() as u8),
            Color32::from_rgba_unmultiplied(244, 240, 252, (255.0 * alpha).round() as u8),
        ),
    };
    ui.add(
        egui::Button::new(RichText::new(label).size(11.3).color(fg).strong())
            .fill(fill)
            .stroke(Stroke::new(0.85_f32, stroke_col))
            .corner_radius(CornerRadius::same(11)),
    )
    .on_hover_text(tooltip)
    .clicked()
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
