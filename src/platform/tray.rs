//! Native system tray controller and Windows single-instance coordination.
//!
//! - **Windows**: Uses native Win32 `Shell_NotifyIconW` + `CreatePopupMenu` + `TrackPopupMenu`
//!   anchored directly at `GetCursorPos()`. Unlike `tray-icon 0.19`'s `Shell_NotifyIconGetRect`
//!   gate, this works 100% reliably inside the Windows 11 XAML overflow flyout (`^`) as well as
//!   pinned taskbar tray slots. Left-clicking the tray icon immediately brings Pili onto the
//!   visible screen; right-clicking always pops up the full Vietnamese menu at the cursor.
//! - **Linux / macOS**: Wraps `tray-icon`, cleanly degrading to a no-op in headless sessions.

/// Semantic actions emitted when the user interacts with the system tray menu or icon.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum TrayAction {
    Snip,
    Clipboard,
    LiveBox,
    QuickInput,
    History,
    CycleAvatar,
    ToggleGhost,
    SetTheme(String),
    Settings,
    /// Left-clicking the tray icon or re-launching the app brings Pili onto the visible screen.
    BringPetToFront,
    TogglePetVisible,
    Quit,
}

/// Alias for [`TrayAction`] for callers referring to tray events.
pub type TrayEvent = TrayAction;

fn normalize_theme_key(theme: &str) -> &'static str {
    match theme.trim().to_ascii_lowercase().as_str() {
        "porcelain" | "light" => "porcelain",
        "sakura" | "sakura_atelier" | "blush" => "sakura",
        _ => "obsidian",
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

/// Keeps the single-instance OS mutex alive for the lifetime of the process.
pub struct SingleInstanceGuard {
    #[cfg(target_os = "windows")]
    handle: windows::Win32::Foundation::HANDLE,
}

#[cfg(target_os = "windows")]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

/// Ensures only one interactive Pili desktop instance runs at a time on Windows.
///
/// If another instance is already running, this signals its tray window to bring the
/// existing pet to the front on-screen and returns `None` so the duplicate process can exit
/// cleanly without leaving a second tray icon.
pub fn acquire_single_instance_guard() -> Option<SingleInstanceGuard> {
    #[cfg(target_os = "windows")]
    {
        win32_tray::acquire_single_instance_guard()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Some(SingleInstanceGuard {})
    }
}

// ============================================================================
// Windows native Win32 system tray implementation (overflow-flyout-proof!)
// ============================================================================
#[cfg(target_os = "windows")]
mod win32_tray {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;
    use std::sync::{mpsc, Arc, Mutex};

    use tracing::warn;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{
        GetLastError, BOOL, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT,
        WPARAM,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO,
        BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
        DestroyIcon, DestroyMenu, DestroyWindow, FindWindowW, GetCursorPos, GetWindowLongPtrW,
        PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
        SetWindowLongPtrW, TrackPopupMenu, CREATESTRUCTW, CW_USEDEFAULT, GWLP_USERDATA, HICON,
        ICONINFO, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN,
        TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, WM_CONTEXTMENU, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_NCCREATE, WM_NULL, WM_RBUTTONUP, WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW,
        WS_OVERLAPPED,
    };

    use super::{format_label, normalize_theme_key, SingleInstanceGuard, TrayAction};
    use crate::models::AppConfig;

    const TRAY_WINDOW_CLASS: &str = "PiliTranslatorTrayWindowClass";
    const TRAY_ICON_UID: u32 = 0x5049;
    const WM_TRAY_CALLBACK: u32 = WM_USER + 1;
    const WM_PILI_BRING_TO_FRONT: u32 = WM_USER + 100;

    const CMD_BRING_FRONT: u32 = 1001;
    const CMD_SNIP: u32 = 1002;
    const CMD_CLIPBOARD: u32 = 1003;
    const CMD_LIVE_BOX: u32 = 1004;
    const CMD_QUICK_INPUT: u32 = 1005;
    const CMD_HISTORY: u32 = 1006;
    const CMD_CYCLE_AVATAR: u32 = 1011;
    const CMD_GHOST: u32 = 1007;
    const CMD_SETTINGS: u32 = 1008;
    const CMD_TOGGLE_PET: u32 = 1009;
    const CMD_QUIT: u32 = 1010;
    const CMD_THEME_OBSIDIAN: u32 = 1012;
    const CMD_THEME_PORCELAIN: u32 = 1013;
    const CMD_THEME_SAKURA: u32 = 1014;

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn acquire_single_instance_guard() -> Option<SingleInstanceGuard> {
        let mutex_name = to_wide("Local\\PiliTranslatorSingleInstanceMutex");
        // SAFETY: Valid null-terminated UTF-16 string passed to `CreateMutexW`.
        let handle_res = unsafe { CreateMutexW(None, BOOL(0), PCWSTR(mutex_name.as_ptr())) };
        match handle_res {
            Ok(handle) => {
                // SAFETY: Reading last Win32 error immediately after `CreateMutexW`.
                let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
                if already_exists {
                    notify_existing_instance();
                    unsafe {
                        let _ = windows::Win32::Foundation::CloseHandle(handle);
                    }
                    None
                } else {
                    Some(SingleInstanceGuard { handle })
                }
            }
            Err(_) => Some(SingleInstanceGuard {
                handle: HANDLE::default(),
            }),
        }
    }

    fn notify_existing_instance() {
        let class_w = to_wide(TRAY_WINDOW_CLASS);
        // SAFETY: Valid class name passed to `FindWindowW` and `PostMessageW`.
        unsafe {
            if let Ok(existing_hwnd) = FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR::null()) {
                if !existing_hwnd.0.is_null() {
                    let _ = PostMessageW(
                        existing_hwnd,
                        WM_PILI_BRING_TO_FRONT,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    #[derive(Clone)]
    struct MenuLabels {
        snip: String,
        clipboard: String,
        live_box: String,
        quick_input: String,
        ghost: String,
        ghost_checked: bool,
        active_theme: &'static str,
        pet_visible: bool,
    }

    impl MenuLabels {
        fn from_config(config: &AppConfig) -> Self {
            Self {
                snip: format_label("Khoanh vùng dịch", &config.hotkey_snip),
                clipboard: format_label("Dịch Clipboard", &config.hotkey_clipboard),
                live_box: format_label("Khung phụ đề Live", &config.hotkey_live_box),
                quick_input: format_label(
                    "Tra từ & Dịch nhanh (Việt ↔ Anh)",
                    &config.hotkey_quick_input,
                ),
                ghost: format_label("Chế độ Ghost", &config.hotkey_ghost),
                ghost_checked: config.ghost_mode,
                active_theme: normalize_theme_key(&config.theme),
                pet_visible: true,
            }
        }
    }

    struct TrayWindowState {
        tx: mpsc::Sender<TrayAction>,
        labels: Arc<Mutex<MenuLabels>>,
        hicon: HICON,
        taskbar_created_msg: u32,
    }

    pub struct TrayController {
        hwnd: HWND,
        rx: mpsc::Receiver<TrayAction>,
        labels: Arc<Mutex<MenuLabels>>,
        state_ptr: *mut TrayWindowState,
        active: bool,
    }

    impl TrayController {
        pub fn new(
            config: &AppConfig,
            icon_rgba: Option<(Vec<u8>, u32, u32)>,
            headless: bool,
        ) -> Self {
            let (tx, rx) = mpsc::channel();
            let labels = Arc::new(Mutex::new(MenuLabels::from_config(config)));

            if headless {
                return Self {
                    hwnd: HWND::default(),
                    rx,
                    labels,
                    state_ptr: ptr::null_mut(),
                    active: false,
                };
            }

            let hicon = icon_rgba
                .and_then(|(rgba, w, h)| create_hicon_from_rgba(&rgba, w, h))
                .unwrap_or_default();

            let class_w = to_wide(TRAY_WINDOW_CLASS);
            let taskbar_msg_w = to_wide("TaskbarCreated");

            // SAFETY: Standard Win32 hidden message window creation + `Shell_NotifyIconW`.
            unsafe {
                let hinstance = GetModuleHandleW(PCWSTR::null())
                    .map(|m| HINSTANCE(m.0))
                    .unwrap_or_default();

                let wc = WNDCLASSW {
                    lpfnWndProc: Some(tray_wnd_proc),
                    hInstance: hinstance,
                    lpszClassName: PCWSTR(class_w.as_ptr()),
                    ..Default::default()
                };
                RegisterClassW(&wc);

                let taskbar_created_msg = RegisterWindowMessageW(PCWSTR(taskbar_msg_w.as_ptr()));
                let state = Box::new(TrayWindowState {
                    tx,
                    labels: Arc::clone(&labels),
                    hicon,
                    taskbar_created_msg,
                });
                let state_ptr = Box::into_raw(state);

                let hwnd_res = CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    PCWSTR(class_w.as_ptr()),
                    PCWSTR::null(),
                    WS_OVERLAPPED,
                    CW_USEDEFAULT,
                    0,
                    CW_USEDEFAULT,
                    0,
                    HWND::default(),
                    windows::Win32::UI::WindowsAndMessaging::HMENU::default(),
                    hinstance,
                    Some(state_ptr.cast::<c_void>()),
                );

                match hwnd_res {
                    Ok(hwnd) => {
                        let registered = add_or_update_tray_icon(hwnd, hicon, NIM_ADD);
                        if !registered {
                            warn!("Shell_NotifyIconW(NIM_ADD) returned false");
                        }
                        Self {
                            hwnd,
                            rx,
                            labels,
                            state_ptr,
                            active: registered,
                        }
                    }
                    Err(err) => {
                        warn!("Failed to create native Windows tray window: {err}");
                        let boxed = Box::from_raw(state_ptr);
                        if !boxed.hicon.0.is_null() {
                            let _ = DestroyIcon(boxed.hicon);
                        }
                        Self {
                            hwnd: HWND::default(),
                            rx,
                            labels,
                            state_ptr: ptr::null_mut(),
                            active: false,
                        }
                    }
                }
            }
        }

        pub fn is_active(&self) -> bool {
            self.active
        }

        pub fn update_from_config(&self, config: &AppConfig) {
            if let Ok(mut guard) = self.labels.lock() {
                guard.snip = format_label("Khoanh vùng dịch", &config.hotkey_snip);
                guard.clipboard = format_label("Dịch Clipboard", &config.hotkey_clipboard);
                guard.live_box = format_label("Khung phụ đề Live", &config.hotkey_live_box);
                guard.quick_input = format_label(
                    "Tra từ & Dịch nhanh (Việt ↔ Anh)",
                    &config.hotkey_quick_input,
                );
                guard.ghost = format_label("Chế độ Ghost", &config.hotkey_ghost);
                guard.ghost_checked = config.ghost_mode;
                guard.active_theme = normalize_theme_key(&config.theme);
            }
        }

        pub fn set_theme(&self, theme: &str) {
            if let Ok(mut guard) = self.labels.lock() {
                guard.active_theme = normalize_theme_key(theme);
            }
        }

        pub fn set_ghost_checked(&self, checked: bool) {
            if let Ok(mut guard) = self.labels.lock() {
                guard.ghost_checked = checked;
            }
        }

        pub fn set_pet_visible(&self, visible: bool) {
            if let Ok(mut guard) = self.labels.lock() {
                guard.pet_visible = visible;
            }
        }

        pub fn update_icon(&self, rgba: Vec<u8>, width: u32, height: u32) {
            if !self.active || self.hwnd.0.is_null() || self.state_ptr.is_null() {
                return;
            }
            if let Some(new_icon) = create_hicon_from_rgba(&rgba, width, height) {
                unsafe {
                    let old_icon = (*self.state_ptr).hicon;
                    (*self.state_ptr).hicon = new_icon;
                    let _ = add_or_update_tray_icon(self.hwnd, new_icon, NIM_MODIFY);
                    if !old_icon.0.is_null() {
                        let _ = DestroyIcon(old_icon);
                    }
                }
            }
        }

        /// Opens the native OS Vietnamese popup menu directly at the current mouse cursor.
        /// Works cleanly even when invoked from inside a tiny transparent pet window!
        pub fn show_context_menu_at_cursor(&self) {
            if !self.active || self.hwnd.0.is_null() || self.state_ptr.is_null() {
                return;
            }
            unsafe {
                show_popup_menu_at_cursor(self.hwnd, &*self.state_ptr);
            }
        }

        pub fn poll_events(&self) -> Vec<TrayAction> {
            let mut actions = Vec::new();
            while let Ok(action) = self.rx.try_recv() {
                actions.push(action);
            }
            actions
        }
    }

    impl Drop for TrayController {
        fn drop(&mut self) {
            unsafe {
                if !self.hwnd.0.is_null() {
                    let nid = NOTIFYICONDATAW {
                        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
                        hWnd: self.hwnd,
                        uID: TRAY_ICON_UID,
                        ..Default::default()
                    };
                    let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
                    let _ = SetWindowLongPtrW(self.hwnd, GWLP_USERDATA, 0);
                    let _ = DestroyWindow(self.hwnd);
                }
                if !self.state_ptr.is_null() {
                    let boxed = Box::from_raw(self.state_ptr);
                    if !boxed.hicon.0.is_null() {
                        let _ = DestroyIcon(boxed.hicon);
                    }
                    self.state_ptr = ptr::null_mut();
                }
            }
        }
    }

    unsafe fn add_or_update_tray_icon(
        hwnd: HWND,
        hicon: HICON,
        message: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE,
    ) -> bool {
        let mut sz_tip = [0u16; 128];
        let tip = "Pili — Desktop Pet Translator (Click để hiện Pet • Chuột phải mở Menu)";
        for (dst, src) in sz_tip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *dst = src;
        }
        let mut flags = NIF_MESSAGE | NIF_TIP;
        if !hicon.0.is_null() {
            flags |= NIF_ICON;
        }
        let nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_UID,
            uFlags: flags,
            uCallbackMessage: WM_TRAY_CALLBACK,
            hIcon: hicon,
            szTip: sz_tip,
            ..Default::default()
        };
        Shell_NotifyIconW(message, &nid).as_bool()
    }

    fn create_hicon_from_rgba(rgba: &[u8], width: u32, height: u32) -> Option<HICON> {
        if width == 0 || height == 0 || rgba.len() != (width * height * 4) as usize {
            return None;
        }
        // SAFETY: Allocates a top-down 32-bit BGRA DIB section + empty 1bpp AND mask,
        // converts RGBA -> BGRA, creates an `HICON`, and frees both GDI bitmaps immediately.
        unsafe {
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width as i32,
                    biHeight: -(height as i32), // top-down DIB
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };

            let hdc = GetDC(HWND::default());
            let mut bits_ptr: *mut c_void = ptr::null_mut();
            let color_bmp: HBITMAP = match CreateDIBSection(
                hdc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                HANDLE::default(),
                0,
            ) {
                Ok(bmp) => bmp,
                Err(_) => {
                    let _ = ReleaseDC(HWND::default(), hdc);
                    return None;
                }
            };
            let _ = ReleaseDC(HWND::default(), hdc);

            if bits_ptr.is_null() {
                let _ = DeleteObject(HGDIOBJ(color_bmp.0));
                return None;
            }

            let dst = std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), rgba.len());
            let (dst_px, _) = dst.as_chunks_mut::<4>();
            let (src_px, _) = rgba.as_chunks::<4>();
            for (d, s) in dst_px.iter_mut().zip(src_px.iter()) {
                d[0] = s[2]; // B
                d[1] = s[1]; // G
                d[2] = s[0]; // R
                d[3] = s[3]; // A
            }

            let mask_bmp = CreateBitmap(width as i32, height as i32, 1, 1, None);
            let icon_info = ICONINFO {
                fIcon: BOOL(1),
                xHotspot: 0,
                yHotspot: 0,
                hbmMask: mask_bmp,
                hbmColor: color_bmp,
            };
            let hicon = CreateIconIndirect(&icon_info).ok();
            let _ = DeleteObject(HGDIOBJ(color_bmp.0));
            if !mask_bmp.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(mask_bmp.0));
            }
            hicon
        }
    }

    unsafe fn append_item(
        hmenu: windows::Win32::UI::WindowsAndMessaging::HMENU,
        cmd_id: u32,
        text: &str,
        checked: bool,
    ) {
        let w = to_wide(text);
        let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
        let _ = AppendMenuW(hmenu, flags, cmd_id as usize, PCWSTR(w.as_ptr()));
    }

    unsafe fn show_popup_menu_at_cursor(hwnd: HWND, state: &TrayWindowState) {
        let Ok(hmenu) = CreatePopupMenu() else {
            return;
        };

        let labels = state
            .labels
            .lock()
            .map(|g| g.clone())
            .unwrap_or_else(|_| MenuLabels::from_config(&AppConfig::default()));

        append_item(hmenu, CMD_BRING_FRONT, "Hiện / Đưa Pet về màn hình", false);
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(hmenu, CMD_SNIP, &labels.snip, false);
        append_item(hmenu, CMD_QUICK_INPUT, &labels.quick_input, false);
        append_item(hmenu, CMD_CLIPBOARD, &labels.clipboard, false);
        append_item(hmenu, CMD_LIVE_BOX, &labels.live_box, false);
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(
            hmenu,
            CMD_THEME_OBSIDIAN,
            "Giao diện: Obsidian Frost",
            labels.active_theme == "obsidian",
        );
        append_item(
            hmenu,
            CMD_THEME_PORCELAIN,
            "Giao diện: Porcelain Milk",
            labels.active_theme == "porcelain",
        );
        append_item(
            hmenu,
            CMD_THEME_SAKURA,
            "Giao diện: Sakura Atelier",
            labels.active_theme == "sakura",
        );
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(hmenu, CMD_CYCLE_AVATAR, "Đổi Avatar WLOP tiếp theo", false);
        append_item(hmenu, CMD_HISTORY, "Lịch sử & Sổ từ", false);
        append_item(hmenu, CMD_GHOST, &labels.ghost, labels.ghost_checked);
        append_item(hmenu, CMD_SETTINGS, "Cài đặt, Avatar & Azure F0", false);
        let _ = AppendMenuW(hmenu, MF_SEPARATOR, 0, PCWSTR::null());
        append_item(
            hmenu,
            CMD_TOGGLE_PET,
            if labels.pet_visible {
                "Ẩn Pili xuống khay"
            } else {
                "Hiện Pili"
            },
            false,
        );
        append_item(hmenu, CMD_QUIT, "Thoát Pili", false);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            hmenu,
            TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            None,
        );
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(hmenu);

        let action = match cmd.0 as u32 {
            CMD_BRING_FRONT => Some(TrayAction::BringPetToFront),
            CMD_SNIP => Some(TrayAction::Snip),
            CMD_CLIPBOARD => Some(TrayAction::Clipboard),
            CMD_LIVE_BOX => Some(TrayAction::LiveBox),
            CMD_QUICK_INPUT => Some(TrayAction::QuickInput),
            CMD_THEME_OBSIDIAN => Some(TrayAction::SetTheme("obsidian".to_string())),
            CMD_THEME_PORCELAIN => Some(TrayAction::SetTheme("porcelain".to_string())),
            CMD_THEME_SAKURA => Some(TrayAction::SetTheme("sakura".to_string())),
            CMD_HISTORY => Some(TrayAction::History),
            CMD_CYCLE_AVATAR => Some(TrayAction::CycleAvatar),
            CMD_GHOST => Some(TrayAction::ToggleGhost),
            CMD_SETTINGS => Some(TrayAction::Settings),
            CMD_TOGGLE_PET => Some(TrayAction::TogglePetVisible),
            CMD_QUIT => Some(TrayAction::Quit),
            _ => None,
        };
        if let Some(act) = action {
            let _ = state.tx.send(act);
        }
    }

    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_NCCREATE {
            let cs = lparam.0 as *const CREATESTRUCTW;
            if !cs.is_null() {
                let ptr = (*cs).lpCreateParams as isize;
                let _ = SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr);
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }

        let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut TrayWindowState;
        if state_ptr.is_null() {
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        let state = &*state_ptr;

        if msg == WM_PILI_BRING_TO_FRONT {
            let _ = state.tx.send(TrayAction::BringPetToFront);
            return LRESULT(0);
        }

        if state.taskbar_created_msg != 0 && msg == state.taskbar_created_msg {
            let _ = add_or_update_tray_icon(hwnd, state.hicon, NIM_ADD);
            return LRESULT(0);
        }

        if msg == WM_TRAY_CALLBACK {
            let event = (lparam.0 & 0xFFFF) as u32;
            match event {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => {
                    let _ = state.tx.send(TrayAction::BringPetToFront);
                    return LRESULT(0);
                }
                WM_RBUTTONUP | WM_CONTEXTMENU => {
                    show_popup_menu_at_cursor(hwnd, state);
                    return LRESULT(0);
                }
                _ => {}
            }
        }

        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(target_os = "windows")]
pub use win32_tray::TrayController;

// ============================================================================
// Non-Windows (`tray-icon`) implementation
// ============================================================================
#[cfg(not(target_os = "windows"))]
mod non_windows_tray {
    use std::collections::HashMap;

    use tracing::warn;
    use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use super::{format_label, normalize_theme_key, TrayAction};
    use crate::models::AppConfig;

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
        theme_obsidian_item: CheckMenuItem,
        theme_porcelain_item: CheckMenuItem,
        theme_sakura_item: CheckMenuItem,
        ghost_item: CheckMenuItem,
        toggle_pet_item: MenuItem,
    }

    impl TrayController {
        pub fn new(
            config: &AppConfig,
            icon_rgba: Option<(Vec<u8>, u32, u32)>,
            headless: bool,
        ) -> Self {
            let menu = Menu::new();
            let mut action_map = HashMap::new();
            let active_theme = normalize_theme_key(&config.theme);

            let bring_front_item = MenuItem::new("Hiện / Đưa Pet về màn hình", true, None);
            let snip_item = MenuItem::new(
                format_label("Khoanh vùng dịch", &config.hotkey_snip),
                true,
                None,
            );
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
                format_label(
                    "Tra từ & Dịch nhanh (Việt ↔ Anh)",
                    &config.hotkey_quick_input,
                ),
                true,
                None,
            );
            let theme_obsidian_item = CheckMenuItem::new(
                "Giao diện: Obsidian Frost",
                true,
                active_theme == "obsidian",
                None,
            );
            let theme_porcelain_item = CheckMenuItem::new(
                "Giao diện: Porcelain Milk",
                true,
                active_theme == "porcelain",
                None,
            );
            let theme_sakura_item = CheckMenuItem::new(
                "Giao diện: Sakura Atelier",
                true,
                active_theme == "sakura",
                None,
            );
            let history_item = MenuItem::new("Lịch sử & Sổ từ", true, None);
            let cycle_avatar_item = MenuItem::new("Đổi Avatar WLOP tiếp theo", true, None);
            let ghost_item = CheckMenuItem::new(
                format_label("Chế độ Ghost", &config.hotkey_ghost),
                true,
                config.ghost_mode,
                None,
            );
            let settings_item = MenuItem::new("Cài đặt, Avatar & Azure F0", true, None);
            let toggle_pet_item = MenuItem::new("Ẩn Pili xuống khay", true, None);
            let quit_item = MenuItem::new("Thoát Pili", true, None);

            action_map.insert(bring_front_item.id().clone(), TrayAction::BringPetToFront);
            action_map.insert(snip_item.id().clone(), TrayAction::Snip);
            action_map.insert(clipboard_item.id().clone(), TrayAction::Clipboard);
            action_map.insert(live_box_item.id().clone(), TrayAction::LiveBox);
            action_map.insert(quick_input_item.id().clone(), TrayAction::QuickInput);
            action_map.insert(
                theme_obsidian_item.id().clone(),
                TrayAction::SetTheme("obsidian".to_string()),
            );
            action_map.insert(
                theme_porcelain_item.id().clone(),
                TrayAction::SetTheme("porcelain".to_string()),
            );
            action_map.insert(
                theme_sakura_item.id().clone(),
                TrayAction::SetTheme("sakura".to_string()),
            );
            action_map.insert(history_item.id().clone(), TrayAction::History);
            action_map.insert(cycle_avatar_item.id().clone(), TrayAction::CycleAvatar);
            action_map.insert(ghost_item.id().clone(), TrayAction::ToggleGhost);
            action_map.insert(settings_item.id().clone(), TrayAction::Settings);
            action_map.insert(toggle_pet_item.id().clone(), TrayAction::TogglePetVisible);
            action_map.insert(quit_item.id().clone(), TrayAction::Quit);

            let sep0 = PredefinedMenuItem::separator();
            let sep1 = PredefinedMenuItem::separator();
            let sep2 = PredefinedMenuItem::separator();
            let sep3 = PredefinedMenuItem::separator();

            let _ = menu.append_items(&[
                &bring_front_item,
                &sep0,
                &snip_item,
                &quick_input_item,
                &clipboard_item,
                &live_box_item,
                &sep1,
                &theme_obsidian_item,
                &theme_porcelain_item,
                &theme_sakura_item,
                &sep2,
                &cycle_avatar_item,
                &history_item,
                &ghost_item,
                &settings_item,
                &sep3,
                &toggle_pet_item,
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
                theme_obsidian_item,
                theme_porcelain_item,
                theme_sakura_item,
                ghost_item,
                toggle_pet_item,
            }
        }

        pub fn is_active(&self) -> bool {
            self._tray_icon.is_some()
        }

        pub fn update_from_config(&self, config: &AppConfig) {
            self.snip_item
                .set_text(format_label("Khoanh vùng dịch", &config.hotkey_snip));
            self.clipboard_item
                .set_text(format_label("Dịch Clipboard", &config.hotkey_clipboard));
            self.live_box_item
                .set_text(format_label("Khung phụ đề Live", &config.hotkey_live_box));
            self.quick_input_item.set_text(format_label(
                "Tra từ & Dịch nhanh (Việt ↔ Anh)",
                &config.hotkey_quick_input,
            ));
            self.ghost_item
                .set_text(format_label("Chế độ Ghost", &config.hotkey_ghost));
            self.ghost_item.set_checked(config.ghost_mode);
            self.set_theme(&config.theme);
        }

        pub fn set_theme(&self, theme: &str) {
            let active = normalize_theme_key(theme);
            self.theme_obsidian_item.set_checked(active == "obsidian");
            self.theme_porcelain_item.set_checked(active == "porcelain");
            self.theme_sakura_item.set_checked(active == "sakura");
        }

        pub fn set_ghost_checked(&self, checked: bool) {
            self.ghost_item.set_checked(checked);
        }

        pub fn set_pet_visible(&self, visible: bool) {
            self.toggle_pet_item.set_text(if visible {
                "Ẩn Pili xuống khay"
            } else {
                "Hiện Pili"
            });
        }

        pub fn update_icon(&self, rgba: Vec<u8>, width: u32, height: u32) {
            if let Some(tray) = &self._tray_icon {
                if let Ok(icon) = Icon::from_rgba(rgba, width, height) {
                    let _ = tray.set_icon(Some(icon));
                }
            }
        }

        pub fn show_context_menu_at_cursor(&self) {
            // Native out-of-window popup is Windows-specific; Linux/macOS use egui's context menu.
        }

        pub fn poll_events(&self) -> Vec<TrayAction> {
            let mut actions = Vec::new();
            if self._tray_icon.is_none() {
                return actions;
            }

            let menu_rx = MenuEvent::receiver();
            while let Ok(event) = menu_rx.try_recv() {
                if let Some(action) = self.action_map.get(event.id()).cloned() {
                    actions.push(action);
                }
            }

            let icon_rx = TrayIconEvent::receiver();
            while let Ok(event) = icon_rx.try_recv() {
                match event {
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                    | TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } => {
                        actions.push(TrayAction::BringPetToFront);
                    }
                    _ => {}
                }
            }

            actions
        }
    }

    fn tray_backend_available() -> bool {
        #[cfg(target_os = "linux")]
        {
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

        let result =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || builder.build()));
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
}

#[cfg(not(target_os = "windows"))]
pub use non_windows_tray::TrayController;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AppConfig;

    #[test]
    fn headless_tray_initializes_safely() {
        let cfg = AppConfig::default();
        let tray = TrayController::new(&cfg, None, true);
        assert!(!tray.is_active());
        assert!(tray.poll_events().is_empty());
        tray.update_from_config(&cfg);
        tray.set_theme("sakura");
        tray.set_theme("porcelain");
        tray.set_theme("obsidian");
        tray.set_ghost_checked(true);
        tray.set_pet_visible(false);
        tray.show_context_menu_at_cursor();
    }
}
