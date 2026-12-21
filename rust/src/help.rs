//! Help menu: the title-bar "?" button and the items added to the browser's right-click menu.

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, SetForegroundWindow, TrackPopupMenu,
    MF_SEPARATOR, MF_STRING, TPM_RIGHTBUTTON,
};

use crate::config;
use crate::util;

/// Menu entries: (label, address). The last entry is the feedback link.
pub fn items() -> [(&'static str, &'static str); 4] {
    [
        (config::localize("Şartlar", "Terms"), config::URL_TERMS),
        (config::localize("Gizlilik", "Privacy"), config::URL_PRIVACY),
        (config::localize("Yardım", "Help"), config::URL_HELP),
        (
            config::localize("Geri bildirim gönder", "Send feedback"),
            config::URL_FEEDBACK,
        ),
    ]
}

/// WM_COMMAND ids of the title-bar menu.
pub const CMD_BASE: usize = 6001;

/// Browser context-menu ids. CEF reserves ids from MENU_ID_USER_FIRST (26500) upward.
pub const CEF_CMD_BASE: i32 = 26500;

pub fn is_command(id: usize) -> bool {
    url_for_command(id).is_some()
}

pub fn url_for_command(id: usize) -> Option<&'static str> {
    id.checked_sub(CMD_BASE)
        .and_then(|i| items().get(i).map(|(_, url)| *url))
}

pub fn url_for_cef(id: i32) -> Option<&'static str> {
    let index = usize::try_from(id.checked_sub(CEF_CMD_BASE)?).ok()?;
    items().get(index).map(|(_, url)| *url)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Open the help menu at the mouse position.
pub fn show_menu(window: HWND) {
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }

    let items = items();
    for (index, (label, _)) in items.iter().enumerate() {
        if index == items.len() - 1 {
            unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()) };
        }
        let text = wide(label);
        unsafe { AppendMenuW(menu, MF_STRING, CMD_BASE + index, text.as_ptr()) };
    }

    let mut point: POINT = unsafe { std::mem::zeroed() };
    unsafe {
        GetCursorPos(&mut point);
        SetForegroundWindow(window);
        TrackPopupMenu(menu, TPM_RIGHTBUTTON, point.x, point.y, 0, window, std::ptr::null());
        DestroyMenu(menu);
    }
}

/// Open the address for a menu command in the default browser.
pub fn open(id: usize) {
    if let Some(url) = url_for_command(id) {
        util::shell_open(url);
    }
}
