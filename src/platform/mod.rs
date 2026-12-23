//! Native platform integration: multi-monitor screen capture, global hotkeys,
//! double-copy detection, clipboard access, and system tray.

pub mod capture;
pub mod hotkeys;
pub mod tray;
pub mod win32_snip;

pub use capture::{
    enable_windows_dpi_awareness, sanitize_scale_factor, scale_rect_to_logical,
    scale_rect_to_physical, CaptureError, MonitorSnapshot, ScreenCapture,
};
pub use hotkeys::{
    parse_hotkey_string, read_clipboard_image, read_clipboard_text, write_clipboard_text,
    ClipboardError, DoubleCopyDetector, GlobalHotkeyManager, HotkeyEvent,
};
pub use tray::{acquire_single_instance_guard, SingleInstanceGuard, TrayAction, TrayController};
pub use win32_snip::{
    launch_native_win32_snip, render_liquid_glass_snip_frame, supports_native_win32_snip,
    NativeSnipOutcome,
};
