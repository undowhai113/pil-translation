//! Global hotkeys, double-`Ctrl+C` detection, and headless-safe clipboard helpers.

use std::collections::HashMap;
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager as RawGlobalHotKeyManager, HotKeyState};
use image::{DynamicImage, RgbaImage};
use thiserror::Error;
use tracing::{debug, info, warn};

use crate::models::AppConfig;

/// Default maximum interval between two copy events to trigger double-copy translation.
pub const DEFAULT_DOUBLE_COPY_WINDOW_MS: u64 = 450;

/// Cooldown after a double-copy trigger to prevent rapid triple-copy bursts from double-firing.
pub const DEFAULT_DOUBLE_COPY_COOLDOWN_MS: u64 = 650;

/// Clipboard errors returned by [`write_clipboard_text`].
#[derive(Debug, Error)]
pub enum ClipboardError {
    #[error("Clipboard unavailable: {0}")]
    Unavailable(String),
    #[error("Failed to write clipboard: {0}")]
    WriteFailed(String),
}

/// High-level semantic hotkey events handled by `PiliApp`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyEvent {
    Snip,
    Clipboard,
    LiveBox,
    Ghost,
    QuickInput,
    DoubleCopy,
}

/// Pure, deterministic state machine detecting rapid double-copy (`Ctrl+C` x2)
/// within a configurable time window (default 450ms).
#[derive(Debug, Clone)]
pub struct DoubleCopyDetector {
    window: Duration,
    cooldown: Duration,
    last_copy: Option<Instant>,
    last_trigger: Option<Instant>,
    last_sequence: Option<u32>,
    last_text: Option<String>,
}

impl Default for DoubleCopyDetector {
    fn default() -> Self {
        Self::with_default_window()
    }
}

impl DoubleCopyDetector {
    /// Creates a detector with the given double-tap window and default cooldown.
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            cooldown: Duration::from_millis(DEFAULT_DOUBLE_COPY_COOLDOWN_MS),
            last_copy: None,
            last_trigger: None,
            last_sequence: None,
            last_text: None,
        }
    }

    /// Creates a detector using the standard 450ms window.
    pub fn with_default_window() -> Self {
        Self::new(Duration::from_millis(DEFAULT_DOUBLE_COPY_WINDOW_MS))
    }

    /// Returns the configured detection window.
    pub fn window(&self) -> Duration {
        self.window
    }

    /// Resets transient copy timing state.
    pub fn reset(&mut self) {
        self.last_copy = None;
        self.last_trigger = None;
    }

    /// Records a copy event occurring right now. Returns `true` if this completes
    /// a double-copy within the configured window.
    pub fn record_copy(&mut self) -> bool {
        self.record_copy_at(Instant::now())
    }

    /// Records a copy event at a caller-supplied [`Instant`] (ideal for deterministic tests).
    pub fn record_copy_at(&mut self, now: Instant) -> bool {
        if let Some(triggered_at) = self.last_trigger {
            if now.saturating_duration_since(triggered_at) < self.cooldown {
                self.last_copy = None;
                return false;
            }
        }

        if let Some(prev) = self.last_copy {
            if now.saturating_duration_since(prev) <= self.window {
                self.last_copy = None;
                self.last_trigger = Some(now);
                return true;
            }
        }

        self.last_copy = Some(now);
        false
    }

    /// Tracks OS clipboard sequence number increments (e.g. Win32 `GetClipboardSequenceNumber`).
    ///
    /// The very first observed sequence seeds the baseline without triggering.
    pub fn record_sequence_at(&mut self, seq: u32, now: Instant) -> bool {
        match self.last_sequence {
            None => {
                self.last_sequence = Some(seq);
                false
            }
            Some(prev) if prev == seq => false,
            Some(_) => {
                self.last_sequence = Some(seq);
                self.record_copy_at(now)
            }
        }
    }

    /// Returns whether `seq` differs from the last observed OS clipboard sequence number.
    pub fn has_sequence_changed(&self, seq: u32) -> bool {
        self.last_sequence != Some(seq)
    }

    /// Records a sequence number update (e.g. Pili's own clipboard write) without priming or
    /// triggering double-copy detection.
    pub fn observe_sequence_without_trigger(&mut self, seq: u32) {
        self.last_sequence = Some(seq);
        self.last_copy = None;
        self.last_text = None;
    }

    /// Tracks OS clipboard sequence changes together with the clipboard's plain-text snapshot.
    ///
    /// Specifically prevents screenshot tools (`Win + Shift + S`, PrintScreen, Snipping Tool)
    /// and non-text clipboard updates from ever triggering `DoubleCopy`:
    /// - If `text` is `None` or blank (image / file / empty clipboard), transient double-copy
    ///   state is cleared and `false` is returned.
    /// - Only triggers `true` when TWO sequence updates occur within [`Self::window`] carrying
    ///   the **exact same** non-empty plain text (matching genuine `Ctrl+C` x2).
    pub fn record_sequence_with_text_at(
        &mut self,
        seq: u32,
        text: Option<&str>,
        now: Instant,
    ) -> bool {
        let trimmed = text.map(str::trim).filter(|s| !s.is_empty());

        match self.last_sequence {
            None => {
                self.last_sequence = Some(seq);
                self.last_text = trimmed.map(str::to_string);
                return false;
            }
            Some(prev) if prev == seq => return false,
            Some(_) => {
                self.last_sequence = Some(seq);
            }
        }

        // Non-text clipboard writes (e.g. Win+Shift+S screenshot images) clear pending state
        // and NEVER trigger DoubleCopy!
        let Some(cur_text) = trimmed else {
            self.last_copy = None;
            self.last_text = None;
            return false;
        };

        if let Some(triggered_at) = self.last_trigger {
            if now.saturating_duration_since(triggered_at) < self.cooldown {
                self.last_copy = None;
                self.last_text = Some(cur_text.to_string());
                return false;
            }
        }

        let same_text = self.last_text.as_deref() == Some(cur_text);
        if same_text {
            if let Some(prev) = self.last_copy {
                let elapsed = now.saturating_duration_since(prev);
                if elapsed <= self.window {
                    self.last_copy = None;
                    self.last_trigger = Some(now);
                    return true;
                }
            }
        }

        self.last_text = Some(cur_text.to_string());
        self.last_copy = Some(now);
        false
    }

    /// Tracks clipboard text snapshots for platforms without a sequence counter.
    ///
    /// The initial snapshot seeds the baseline without triggering; subsequent distinct
    /// non-empty clipboard updates within the window trigger double-copy detection.
    pub fn record_text_snapshot_at(&mut self, text: &str, now: Instant) -> bool {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return false;
        }
        match self.last_text.as_deref() {
            None => {
                self.last_text = Some(trimmed.to_string());
                false
            }
            Some(prev) if prev == trimmed => false,
            Some(_) => {
                self.last_text = Some(trimmed.to_string());
                self.record_copy_at(now)
            }
        }
    }
}

/// Parses a user-facing shortcut string (e.g. `"Alt+Q"`, `"Ctrl+Shift+T"`, `"Win+L"`)
/// into a [`HotKey`].
pub fn parse_hotkey_string(spec: &str) -> Option<HotKey> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return None;
    }

    let normalized = trimmed
        .split('+')
        .map(|part| {
            let p = part.trim();
            match p.to_ascii_lowercase().as_str() {
                "win" | "meta" | "windows" => "Super".to_string(),
                "ctl" => "Ctrl".to_string(),
                _ => p.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("+");

    HotKey::from_str(&normalized).ok()
}

/// Reads plain text from the OS clipboard, returning `None` safely in headless environments.
pub fn read_clipboard_text() -> Option<String> {
    if !clipboard_environment_available() {
        return None;
    }
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let text = clipboard.get_text().ok()?;
    if text.trim().is_empty() {
        None
    } else {
        Some(text)
    }
}

/// Reads an image from the OS clipboard as a [`DynamicImage`], returning `None` safely
/// if headless or if the clipboard does not currently hold image data.
pub fn read_clipboard_image() -> Option<DynamicImage> {
    if !clipboard_environment_available() {
        return None;
    }
    let mut clipboard = arboard::Clipboard::new().ok()?;
    let img_data = clipboard.get_image().ok()?;
    let width = u32::try_from(img_data.width).ok()?;
    let height = u32::try_from(img_data.height).ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    let rgba = RgbaImage::from_raw(width, height, img_data.bytes.into_owned())?;
    Some(DynamicImage::ImageRgba8(rgba))
}

/// Writes UTF-8 text to the OS clipboard without panicking in headless environments.
pub fn write_clipboard_text(text: &str) -> Result<(), ClipboardError> {
    if !clipboard_environment_available() {
        return Err(ClipboardError::Unavailable(
            "no active graphical clipboard session".to_string(),
        ));
    }
    let mut clipboard =
        arboard::Clipboard::new().map_err(|e| ClipboardError::Unavailable(e.to_string()))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| ClipboardError::WriteFailed(e.to_string()))
}

fn clipboard_environment_available() -> bool {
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

fn global_hotkey_environment_available() -> bool {
    #[cfg(target_os = "linux")]
    {
        // Note: `global-hotkey` 0.6 X11 backend calls `XOpenDisplay(NULL)` and dereferences
        // it without a null check, so we MUST verify X11 reachability via xcap first!
        let has_display = std::env::var_os("DISPLAY").is_some_and(|v| !v.is_empty());
        if !has_display {
            return false;
        }
        xcap::Monitor::all().is_ok()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

#[cfg(target_os = "windows")]
fn windows_clipboard_sequence_number() -> u32 {
    #[link(name = "user32")]
    extern "system" {
        fn GetClipboardSequenceNumber() -> u32;
    }
    // SAFETY: Standard Win32 user32 query taking no arguments and returning a monotonic u32.
    unsafe { GetClipboardSequenceNumber() }
}

/// Manages OS-wide global hotkeys and the optional background double-copy watcher thread.
pub struct GlobalHotkeyManager {
    inner: Option<RawGlobalHotKeyManager>,
    registered: Vec<HotKey>,
    id_map: HashMap<u32, HotkeyEvent>,
    disabled: bool,
    double_copy_enabled: Arc<AtomicBool>,
    watcher_stop: Arc<AtomicBool>,
    watcher_rx: Option<mpsc::Receiver<HotkeyEvent>>,
    watcher_handle: Option<JoinHandle<()>>,
    self_written_text: Arc<Mutex<Option<String>>>,
}

impl GlobalHotkeyManager {
    /// Initializes global hotkey registration and the lightweight double-copy watcher.
    ///
    /// Pass `disabled = true` (e.g. `--no-hotkeys` or `--smoke-test`) to skip OS hooks cleanly.
    pub fn new(config: &AppConfig, disabled: bool) -> Self {
        let double_copy_enabled = Arc::new(AtomicBool::new(config.enable_double_copy_translate));
        let watcher_stop = Arc::new(AtomicBool::new(false));
        let self_written_text = Arc::new(Mutex::new(None));

        if disabled {
            return Self {
                inner: None,
                registered: Vec::new(),
                id_map: HashMap::new(),
                disabled: true,
                double_copy_enabled,
                watcher_stop,
                watcher_rx: None,
                watcher_handle: None,
                self_written_text,
            };
        }

        let inner = if global_hotkey_environment_available() {
            match RawGlobalHotKeyManager::new() {
                Ok(mgr) => Some(mgr),
                Err(err) => {
                    warn!("Global hotkeys unavailable in this session: {err}");
                    None
                }
            }
        } else {
            info!("Skipping global hotkey registration (headless or non-X11 environment)");
            None
        };

        let (watcher_rx, watcher_handle) = if clipboard_environment_available() {
            let (tx, rx) = mpsc::channel();
            let stop_flag = Arc::clone(&watcher_stop);
            let enabled_flag = Arc::clone(&double_copy_enabled);
            let self_written = Arc::clone(&self_written_text);
            let handle = thread::Builder::new()
                .name("pili-clipboard-watcher".to_string())
                .spawn(move || {
                    run_clipboard_watcher(stop_flag, enabled_flag, self_written, tx);
                })
                .ok();
            (Some(rx), handle)
        } else {
            (None, None)
        };

        let mut mgr = Self {
            inner,
            registered: Vec::new(),
            id_map: HashMap::new(),
            disabled: false,
            double_copy_enabled,
            watcher_stop,
            watcher_rx,
            watcher_handle,
            self_written_text,
        };
        mgr.register_from_config(config);
        mgr
    }

    /// Re-registers hotkeys and toggles double-copy detection when settings change.
    pub fn update_config(&mut self, config: &AppConfig) {
        self.double_copy_enabled
            .store(config.enable_double_copy_translate, Ordering::Relaxed);
        if self.disabled {
            return;
        }
        self.unregister_all();
        self.register_from_config(config);
    }

    /// Records text written to the clipboard by Pili itself so the double-copy watcher
    /// ignores our own "Copy translation" actions.
    pub fn mark_self_clipboard_write(&self, text: &str) {
        if let Ok(mut guard) = self.self_written_text.lock() {
            *guard = Some(text.trim().to_string());
        }
    }

    /// Returns whether at least one OS global hotkey is actively registered.
    pub fn is_active(&self) -> bool {
        self.inner.is_some() && !self.registered.is_empty()
    }

    /// Returns the number of currently registered OS global hotkeys.
    pub fn registered_count(&self) -> usize {
        self.registered.len()
    }

    /// Drains all pending global hotkey and double-copy events without blocking.
    pub fn poll_events(&self) -> Vec<HotkeyEvent> {
        let mut events = Vec::new();

        if self.inner.is_some() {
            let receiver = GlobalHotKeyEvent::receiver();
            while let Ok(ev) = receiver.try_recv() {
                if ev.state() == HotKeyState::Pressed {
                    if let Some(&mapped) = self.id_map.get(&ev.id()) {
                        events.push(mapped);
                    }
                }
            }
        }

        if let Some(rx) = &self.watcher_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }

        events
    }

    fn register_from_config(&mut self, config: &AppConfig) {
        let Some(mgr) = self.inner.as_ref() else {
            return;
        };

        let bindings = [
            (&config.hotkey_snip, HotkeyEvent::Snip),
            (&config.hotkey_clipboard, HotkeyEvent::Clipboard),
            (&config.hotkey_live_box, HotkeyEvent::LiveBox),
            (&config.hotkey_ghost, HotkeyEvent::Ghost),
            (&config.hotkey_quick_input, HotkeyEvent::QuickInput),
        ];

        for (spec, event) in bindings {
            let Some(hotkey) = parse_hotkey_string(spec) else {
                warn!("Ignoring invalid hotkey binding '{spec}' for {event:?}");
                continue;
            };
            match mgr.register(hotkey) {
                Ok(()) => {
                    debug!("Registered global hotkey '{spec}' -> {event:?}");
                    self.id_map.insert(hotkey.id(), event);
                    self.registered.push(hotkey);
                }
                Err(err) => {
                    warn!("Could not register global hotkey '{spec}' for {event:?}: {err}");
                }
            }
        }
    }

    fn unregister_all(&mut self) {
        if let Some(mgr) = self.inner.as_ref() {
            if !self.registered.is_empty() {
                let _ = mgr.unregister_all(&self.registered);
            }
        }
        self.registered.clear();
        self.id_map.clear();
    }
}

impl Drop for GlobalHotkeyManager {
    fn drop(&mut self) {
        self.watcher_stop.store(true, Ordering::Relaxed);
        self.unregister_all();
        if let Some(handle) = self.watcher_handle.take() {
            let _ = handle.join();
        }
    }
}

fn run_clipboard_watcher(
    stop: Arc<AtomicBool>,
    enabled: Arc<AtomicBool>,
    self_written: Arc<Mutex<Option<String>>>,
    tx: mpsc::Sender<HotkeyEvent>,
) {
    let mut detector = DoubleCopyDetector::with_default_window();
    let mut clipboard = arboard::Clipboard::new().ok();

    while !stop.load(Ordering::Relaxed) {
        if !enabled.load(Ordering::Relaxed) {
            detector.reset();
            thread::sleep(Duration::from_millis(250));
            continue;
        }

        let now = Instant::now();

        #[cfg(target_os = "windows")]
        {
            let seq = windows_clipboard_sequence_number();
            if seq != 0 && detector.has_sequence_changed(seq) {
                if clipboard.is_none() {
                    clipboard = arboard::Clipboard::new().ok();
                }
                let clip_text = clipboard.as_mut().and_then(|cb| cb.get_text().ok());
                let is_self_write = clip_text
                    .as_deref()
                    .map(|t| check_and_consume_self_write_text(t, &self_written))
                    .unwrap_or(false);

                if is_self_write {
                    detector.observe_sequence_without_trigger(seq);
                } else if detector.record_sequence_with_text_at(seq, clip_text.as_deref(), now)
                    && tx.send(HotkeyEvent::DoubleCopy).is_err()
                {
                    break;
                }
            }
        }

        #[cfg(not(target_os = "windows"))]
        {
            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            if let Some(cb) = clipboard.as_mut() {
                if let Ok(text) = cb.get_text() {
                    let trimmed = text.trim();
                    let is_self_write = self_written
                        .lock()
                        .ok()
                        .map(|mut g| {
                            if g.as_deref() == Some(trimmed) {
                                *g = None;
                                true
                            } else {
                                false
                            }
                        })
                        .unwrap_or(false);

                    if !is_self_write
                        && detector.record_text_snapshot_at(trimmed, now)
                        && tx.send(HotkeyEvent::DoubleCopy).is_err()
                    {
                        break;
                    }
                }
            }
        }

        thread::sleep(Duration::from_millis(75));
    }
}

#[cfg(target_os = "windows")]
fn check_and_consume_self_write_text(
    text: &str,
    self_written: &Arc<Mutex<Option<String>>>,
) -> bool {
    let trimmed = text.trim();
    if let Ok(mut guard) = self_written.lock() {
        if guard.as_deref() == Some(trimmed) {
            *guard = None;
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_copy_detector_triggers_inside_450ms_window_only() {
        let mut detector = DoubleCopyDetector::with_default_window();
        let t0 = Instant::now();

        assert!(!detector.record_copy_at(t0));
        assert!(detector.record_copy_at(t0 + Duration::from_millis(250)));

        // Cooldown prevents a third quick press from immediately firing again.
        assert!(!detector.record_copy_at(t0 + Duration::from_millis(350)));

        // After cooldown + outside 450ms window does not trigger.
        let t1 = t0 + Duration::from_secs(2);
        assert!(!detector.record_copy_at(t1));
        assert!(!detector.record_copy_at(t1 + Duration::from_millis(600)));

        // Next press within 450ms of the previous copy DOES trigger.
        assert!(detector.record_copy_at(t1 + Duration::from_millis(900)));
    }

    #[test]
    fn win_shift_s_image_clipboard_bursts_never_trigger_double_copy() {
        let mut detector = DoubleCopyDetector::with_default_window();
        let t0 = Instant::now();

        // Baseline sequence with existing text on clipboard
        assert!(!detector.record_sequence_with_text_at(10, Some("old text"), t0));

        // User presses Win+Shift+S -> Snipping Tool writes screenshot image in 3 rapid steps
        // (no plain text in clipboard -> text is None)
        assert!(!detector.record_sequence_with_text_at(11, None, t0 + Duration::from_millis(80)));
        assert!(!detector.record_sequence_with_text_at(12, None, t0 + Duration::from_millis(160)));
        assert!(!detector.record_sequence_with_text_at(13, None, t0 + Duration::from_millis(240)));

        // Even if the user had just copied text 100ms earlier and then pressed Win+Shift+S,
        // the image write clears pending state and never triggers.
        let t1 = t0 + Duration::from_secs(2);
        assert!(!detector.record_sequence_with_text_at(14, Some("hello"), t1));
        assert!(!detector.record_sequence_with_text_at(15, None, t1 + Duration::from_millis(100)));
        assert!(!detector.record_sequence_with_text_at(16, None, t1 + Duration::from_millis(180)));
        assert!(!detector.record_sequence_with_text_at(
            17,
            Some("hello"),
            t1 + Duration::from_millis(260)
        ));
    }

    #[test]
    fn double_copy_sequence_requires_same_non_empty_text_within_window() {
        let mut detector = DoubleCopyDetector::with_default_window();
        let t0 = Instant::now();

        // Seed baseline
        assert!(!detector.record_sequence_with_text_at(100, Some("initial"), t0));

        // Two rapid copies of DIFFERENT text do NOT trigger
        assert!(!detector.record_sequence_with_text_at(
            101,
            Some("first word"),
            t0 + Duration::from_millis(100)
        ));
        assert!(!detector.record_sequence_with_text_at(
            102,
            Some("second word"),
            t0 + Duration::from_millis(250)
        ));

        // Genuine Ctrl+C x2 on the SAME text within 450ms DOES trigger
        assert!(detector.record_sequence_with_text_at(
            103,
            Some("second word"),
            t0 + Duration::from_millis(450)
        ));

        // Cooldown suppresses a rapid 3rd press
        assert!(!detector.record_sequence_with_text_at(
            104,
            Some("second word"),
            t0 + Duration::from_millis(600)
        ));

        // Self-write clears state so copying the same text later once won't trigger
        let t2 = t0 + Duration::from_secs(3);
        detector.observe_sequence_without_trigger(105);
        assert!(!detector.record_sequence_with_text_at(106, Some("translated"), t2));
        assert!(detector.record_sequence_with_text_at(
            107,
            Some("translated"),
            t2 + Duration::from_millis(220)
        ));
    }

    #[test]
    fn parses_standard_and_alias_hotkeys() {
        assert!(parse_hotkey_string("Alt+Q").is_some());
        assert!(parse_hotkey_string("Ctrl+Shift+T").is_some());
        assert!(parse_hotkey_string("Win+L").is_some());
        assert!(parse_hotkey_string("").is_none());
    }
}
