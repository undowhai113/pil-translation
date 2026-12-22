//! Native platform integration: multi-monitor screen capture, global hotkeys,
//! double-copy detection, clipboard access, and system tray.

pub mod capture;
pub mod hotkeys;
pub mod tray;

pub use capture::{enable_windows_dpi_awareness, CaptureError, MonitorSnapshot, ScreenCapture};
pub use hotkeys::{
    parse_hotkey_string, read_clipboard_image, read_clipboard_text, write_clipboard_text,
    ClipboardError, DoubleCopyDetector, GlobalHotkeyManager, HotkeyEvent,
};
pub use tray::{TrayAction, TrayController};
