//! Notification-area icon with a context menu and the one-time "still playing" hint.

use std::mem::{size_of, zeroed};

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE,
    NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, LoadImageW, SetForegroundWindow,
    TrackPopupMenu, IMAGE_ICON, LR_DEFAULTCOLOR, MF_STRING, TPM_RIGHTBUTTON,
    WM_APP, WM_LBUTTONUP, WM_RBUTTONUP,
};

use crate::config;
use crate::settings;
use crate::shell;
use crate::state;

/// Callback message sent by the notification area to our window.
pub const WM_TRAY: u32 = WM_APP + 1;

pub const CMD_SHOW: usize = 5001;
pub const CMD_PLAY_PAUSE: usize = 5002;
pub const CMD_NEXT: usize = 5003;
pub const CMD_PREVIOUS: usize = 5004;
pub const CMD_EXIT: usize = 5005;
pub const CMD_UPDATE: usize = 5006;
pub const CMD_FEEDBACK: usize = 5007;
pub const CMD_SETTINGS: usize = 5009;

const ICON_ID: u32 = 1;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_into(target: &mut [u16], text: &str) {
    let source = wide(text);
    let len = source.len().min(target.len());
    target[..len].copy_from_slice(&source[..len]);
    if let Some(last) = target.last_mut() {
        *last = 0;
    }
}

fn app_icon() -> *mut std::ffi::c_void {
    unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as *const u16,
            IMAGE_ICON,
            16,
            16,
            LR_DEFAULTCOLOR,
        ) as *mut std::ffi::c_void
    }
}

fn base_data(window: HWND) -> NOTIFYICONDATAW {
    let mut data: NOTIFYICONDATAW = unsafe { zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = ICON_ID;
    data
}

/// Add the tray icon. Call once the shell window exists.
pub fn add(window: HWND) {
    let mut data = base_data(window);
    data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    data.uCallbackMessage = WM_TRAY;
    data.hIcon = app_icon() as _;
    copy_into(&mut data.szTip, "YTMusic");
    unsafe { Shell_NotifyIconW(NIM_ADD, &data) };
}

pub fn remove(window: HWND) {
    let data = base_data(window);
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data) };
}

/// Show a balloon in the notification area.
pub fn balloon(window: HWND, title: &str, text: &str) {
    let mut data = base_data(window);
    data.uFlags = NIF_INFO;
    copy_into(&mut data.szInfo, text);
    copy_into(&mut data.szInfoTitle, title);
    data.dwInfoFlags = NIIF_INFO;
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };
}

/// Show a balloon once, the first time the window is hidden to the tray.
pub fn show_hint_once(window: HWND) {
    let already = state::with_state_ref(|s| s.config.tray_hint_shown);
    if already {
        return;
    }

    let mut data = base_data(window);
    data.uFlags = NIF_INFO;
    let text = config::localize(
        "YTMusic arka planda çalmaya devam ediyor. Göstermek için bildirim alanındaki simgeye tıklayın.",
        "YTMusic is still playing in the background. Click the tray icon to show it.",
    );
    copy_into(&mut data.szInfo, text);
    copy_into(&mut data.szInfoTitle, "YTMusic");
    data.dwInfoFlags = NIIF_INFO;
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) };

    state::with_state(|s| {
        s.config.tray_hint_shown = true;
        let _ = settings::save_app_config(&s.config);
    });
}

/// Handle a `WM_TRAY` callback (the mouse message is in `lparam`).
pub fn on_callback(window: HWND, lparam: isize) {
    match (lparam as u32) & 0xffff {
        WM_LBUTTONUP => shell::restore(),
        WM_RBUTTONUP => show_menu(window),
        _ => {}
    }
}

fn show_menu(window: HWND) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }

    if state::with_state_ref(|s| s.pending_update.is_some()) {
        let text = wide(config::localize(
            "Şimdi güncelle (yeniden başlat)",
            "Update now (restart)",
        ));
        unsafe { AppendMenuW(menu, MF_STRING, CMD_UPDATE, text.as_ptr()) };
    }

    let items = [
        (CMD_SHOW, config::localize("Göster", "Show")),
        (
            CMD_PLAY_PAUSE,
            config::localize("Oynat / Duraklat", "Play / Pause"),
        ),
        (CMD_NEXT, config::localize("Sonraki", "Next")),
        (CMD_PREVIOUS, config::localize("Önceki", "Previous")),
    ];
    for (id, label) in items {
        let text = wide(label);
        unsafe { AppendMenuW(menu, MF_STRING, id, text.as_ptr()) };
    }
    let settings_label = wide(config::localize("Ayarlar", "Settings"));
    unsafe { AppendMenuW(menu, MF_STRING, CMD_SETTINGS, settings_label.as_ptr()) };
    // Feedback opens the GitHub issues page; Exit stays the last item.
    let feedback = wide(config::localize("Geri bildirim gönder", "Send feedback"));
    unsafe { AppendMenuW(menu, MF_STRING, CMD_FEEDBACK, feedback.as_ptr()) };
    let exit = wide(config::localize("Çıkış", "Exit"));
    unsafe { AppendMenuW(menu, MF_STRING, CMD_EXIT, exit.as_ptr()) };

    let mut point: POINT = unsafe { zeroed() };
    unsafe {
        GetCursorPos(&mut point);
        // Required so the menu dismisses when the user clicks elsewhere.
        SetForegroundWindow(window);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, window, std::ptr::null());
        DestroyMenu(menu);
    }
}
