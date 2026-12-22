//! Native system tray controller wrapping `tray-icon`, safely no-op in headless sessions.

use std::collections::HashMap;

use tracing::warn;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::models::AppConfig;

/// Semantic actions emitted when the user interacts with the system tray menu or icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayAction {
    Snip,
    Clipboard,
    LiveBox,
    QuickInput,
    History,
    ToggleGhost,
    Settings,
    TogglePetVisible,
    Quit,
}

/// Manages the native OS tray icon and Vietnamese context menu.
///
/// Degrades cleanly to a safe no-op in headless CI or environments without a tray host.
pub struct TrayController {
    _tray_icon: Option<TrayIcon>,
    action_map: HashMap<MenuId, TrayAction>,
    snip_item: MenuItem,
    clipboard_item: MenuItem,
    live_box_item: MenuItem,
    quick_input_item: MenuItem,
    ghost_item: CheckMenuItem,
    toggle_pet_item: MenuItem,
}

impl TrayController {
    /// Creates the system tray menu and (when supported by the active GUI session) attaches
    /// the native tray icon.
    pub fn new(config: &AppConfig, icon_rgba: Option<(Vec<u8>, u32, u32)>, headless: bool) -> Self {
        let menu = Menu::new();
        let mut action_map = HashMap::new();

        let snip_item = MenuItem::new(format_label("Khoanh vùng dịch", &config.hotkey_snip), true, None);
        let clipboard_item = MenuItem::new(
            format_label("Dịch Clipboard", &config.hotkey_clipboard),
            true,
            None,
        );
        let live_box_item = MenuItem::new(
            format_label("Khung phụ đề Live", &config.hotkey_live_box),
            true,
            None,
        );
        let quick_input_item = MenuItem::new(
            format_label("Nhập nhanh", &config.hotkey_quick_input),
            true,
            None,
        );
        let history_item = MenuItem::new("Lịch sử & Sổ từ", true, None);
        let ghost_item = CheckMenuItem::new(
            format_label("Chế độ Ghost", &config.hotkey_ghost),
            true,
            config.ghost_mode,
            None,
        );
        let settings_item = MenuItem::new("Cài đặt", true, None);
        let toggle_pet_item = MenuItem::new("Hiện/Ẩn Pet", true, None);
        let quit_item = MenuItem::new("Thoát", true, None);

        action_map.insert(snip_item.id().clone(), TrayAction::Snip);
        action_map.insert(clipboard_item.id().clone(), TrayAction::Clipboard);
        action_map.insert(live_box_item.id().clone(), TrayAction::LiveBox);
        action_map.insert(quick_input_item.id().clone(), TrayAction::QuickInput);
        action_map.insert(history_item.id().clone(), TrayAction::History);
        action_map.insert(ghost_item.id().clone(), TrayAction::ToggleGhost);
        action_map.insert(settings_item.id().clone(), TrayAction::Settings);
        action_map.insert(toggle_pet_item.id().clone(), TrayAction::TogglePetVisible);
        action_map.insert(quit_item.id().clone(), TrayAction::Quit);

        let sep1 = PredefinedMenuItem::separator();
        let sep2 = PredefinedMenuItem::separator();
        let sep3 = PredefinedMenuItem::separator();

        let _ = menu.append_items(&[
            &snip_item,
            &clipboard_item,
            &live_box_item,
            &quick_input_item,
            &sep1,
            &history_item,
            &ghost_item,
            &settings_item,
            &sep2,
            &toggle_pet_item,
            &sep3,
            &quit_item,
        ]);

        let tray_icon = if !headless && tray_backend_available() {
            build_native_tray_icon(menu, icon_rgba)
        } else {
            None
        };

        Self {
            _tray_icon: tray_icon,
            action_map,
            snip_item,
            clipboard_item,
            live_box_item,
            quick_input_item,
            ghost_item,
            toggle_pet_item,
        }
    }

    /// Returns `true` if a native OS tray icon is currently active.
    pub fn is_active(&self) -> bool {
        self._tray_icon.is_some()
    }

    /// Updates menu shortcut labels and ghost checkmark after config changes.
    pub fn update_from_config(&self, config: &AppConfig) {
        self.snip_item
            .set_text(format_label("Khoanh vùng dịch", &config.hotkey_snip));
        self.clipboard_item
            .set_text(format_label("Dịch Clipboard", &config.hotkey_clipboard));
        self.live_box_item
            .set_text(format_label("Khung phụ đề Live", &config.hotkey_live_box));
        self.quick_input_item
            .set_text(format_label("Nhập nhanh", &config.hotkey_quick_input));
        self.ghost_item
            .set_text(format_label("Chế độ Ghost", &config.hotkey_ghost));
        self.ghost_item.set_checked(config.ghost_mode);
    }

    /// Synchronizes the "Chế độ Ghost" checkbox state.
    pub fn set_ghost_checked(&self, checked: bool) {
        self.ghost_item.set_checked(checked);
    }

    /// Updates the pet visibility toggle label (`"Ẩn Pet"` vs `"Hiện Pet"`).
    pub fn set_pet_visible(&self, visible: bool) {
        self.toggle_pet_item
            .set_text(if visible { "Ẩn Pet" } else { "Hiện Pet" });
    }

    /// Replaces the tray icon bitmap if a native tray icon is active.
    pub fn update_icon(&self, rgba: Vec<u8>, width: u32, height: u32) {
        if let Some(tray) = &self._tray_icon {
            if let Ok(icon) = Icon::from_rgba(rgba, width, height) {
                let _ = tray.set_icon(Some(icon));
            }
        }
    }

    /// Drains all pending tray menu and tray icon click events without blocking.
    pub fn poll_events(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        if self._tray_icon.is_none() {
            return actions;
        }

        let menu_rx = MenuEvent::receiver();
        while let Ok(event) = menu_rx.try_recv() {
            if let Some(&action) = self.action_map.get(event.id()) {
                actions.push(action);
            }
        }

        let icon_rx = TrayIconEvent::receiver();
        while let Ok(event) = icon_rx.try_recv() {
            if let TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            } = event
            {
                actions.push(TrayAction::TogglePetVisible);
            }
        }

        actions
    }
}

fn format_label(title: &str, shortcut: &str) -> String {
    let trimmed = shortcut.trim();
    if trimmed.is_empty() {
        title.to_string()
    } else {
        format!("{title} ({trimmed})")
    }
}

fn tray_backend_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        // `tray-icon` on Linux relies on GTK + libappindicator with an active GTK event loop,
        // whereas `eframe` drives winit directly. Guard Linux tray creation so headless CI
        // and non-GTK sessions degrade cleanly without panicking in gtk-rs.
        let has_display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty())
            || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
        has_display && std::env::var_os("PILI_ENABLE_GTK_TRAY").is_some()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

fn build_native_tray_icon(
    menu: Menu,
    icon_rgba: Option<(Vec<u8>, u32, u32)>,
) -> Option<TrayIcon> {
    let mut builder = TrayIconBuilder::new()
        .with_tooltip("Pili — Desktop Pet Translator")
        .with_menu(Box::new(menu));

    if let Some((rgba, w, h)) = icon_rgba {
        match Icon::from_rgba(rgba, w, h) {
            Ok(icon) => {
                builder = builder.with_icon(icon);
            }
            Err(err) => {
                warn!("Invalid tray icon RGBA payload: {err}");
            }
        }
    }

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || builder.build()));
    match result {
        Ok(Ok(icon)) => Some(icon),
        Ok(Err(err)) => {
            warn!("System tray unavailable: {err}");
            None
        }
        Err(_) => {
            warn!("System tray backend panicked during init; continuing without tray icon");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headless_tray_controller_is_safe_noop() {
        let cfg = AppConfig::default();
        let tray = TrayController::new(&cfg, None, true);
        assert!(!tray.is_active());
        assert!(tray.poll_events().is_empty());
        tray.set_ghost_checked(true);
        tray.set_pet_visible(false);
        tray.update_from_config(&cfg);
    }
}
