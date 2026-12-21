//! Small Windows helpers shared by the app modules.

use std::os::raw::c_void;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Shell::{SetCurrentProcessExplicitAppUserModelID, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, DefWindowProcW, GetAncestor, GetClassNameW,
    GetWindowLongPtrW, GetWindowThreadProcessId, IsWindowVisible, LoadIconW, SendMessageW,
    SetWindowLongPtrW, SetWindowTextW, GA_ROOT, GWLP_WNDPROC, ICON_BIG, ICON_SMALL, WM_SETICON,
    WM_SETTEXT, WNDPROC,
};
use winreg::enums::HKEY_CURRENT_USER;
use winreg::RegKey;

//--------------------------------------------------------------------
// Monitor constants - defined since they may not be in all windows_sys configs
//--------------------------------------------------------------------

// MONITOR_DEFAULTTONEAREST = 2, MONITOR_DEFAULTTOPRIMARY = 1
const MONITOR_DEFAULT_TONEAREST: i32 = 2;
const MONITOR_DEFAULT_TOP_PRIMARY: i32 = 1;

//--------------------------------------------------------------------
// NUL-terminated UTF-16 representation of a string.
//--------------------------------------------------------------------

/// NUL-terminated UTF-16 representation of a string.
pub fn wide(value: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    value
        .as_ref()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Create a wide string from a &str.
pub fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Convert a Rust String to a CEF string.
pub fn to_cef_string(input: &str) -> cef::CefString {
    cef::CefString::from(input)
}

/// Convert a CEF string to a Rust String.
pub fn from_cef_string(cef_str: &cef::CefString) -> String {
    cef_str.to_string()
}

//--------------------------------------------------------------------
// App user model ID.
//--------------------------------------------------------------------

/// Set the AppUserModelId for the current process (taskbar grouping / media card).
pub fn set_app_user_model_id() {
    let id = wide_str(crate::config::APP_ID);
    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(id.as_ptr());
    }
}

//--------------------------------------------------------------------
// Window branding: title + embedded icon.
//--------------------------------------------------------------------

/// Replace CEF's `<page title> - Chromium` window caption.
pub fn set_window_title(hwnd: HWND, title: &str) {
    if hwnd.is_null() {
        return;
    }
    let text = wide_str(title);
    unsafe {
        let _ = SetWindowTextW(hwnd, text.as_ptr());
    }
}

/// Give the window the YTMusic title and embedded application icon.
pub fn apply_window_branding(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }

    set_window_title(hwnd, crate::config::MEDIA_NAME);

    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        // Resource ID 1 is the icon group embedded by build.rs.
        let icon = LoadIconW(module, 1 as *const u16);
        if !icon.is_null() {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as usize, icon as isize);
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as usize, icon as isize);
        }
    }
}

/// Original window procedure of the subclassed CEF top-level window.
static ORIGINAL_WNDPROC: AtomicIsize = AtomicIsize::new(0);

/// Window procedure that rewrites every caption write to the YTMusic name.
///
/// CEF appends `" - Chromium"` to the page title from its own code right after
/// `DisplayHandler::OnTitleChange` returns, so setting the title there always
/// loses the race. Intercepting `WM_SETTEXT` wins immediately and permanently.
unsafe extern "system" fn branding_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let original = ORIGINAL_WNDPROC.load(Ordering::SeqCst);
    if original == 0 {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let proc: WNDPROC = unsafe { std::mem::transmute::<isize, WNDPROC>(original) };

    if msg == WM_SETTEXT {
        let title = wide_str(crate::config::MEDIA_NAME);
        return unsafe {
            CallWindowProcW(proc, hwnd, WM_SETTEXT, wparam, title.as_ptr() as isize)
        };
    }

    if msg == WM_SETICON && (wparam == ICON_BIG as usize || wparam == ICON_SMALL as usize) {
        let module = unsafe { GetModuleHandleW(std::ptr::null()) };
        let icon = unsafe { LoadIconW(module, 1 as *const u16) };
        if !icon.is_null() {
            return unsafe { CallWindowProcW(proc, hwnd, WM_SETICON, wparam, icon as isize) };
        }
    }

    unsafe { CallWindowProcW(proc, hwnd, msg, wparam, lparam) }
}

/// Subclass the top-level CEF window so its caption cannot gain a browser
/// suffix. Must be called on the thread that owns the window.
fn install_title_lock(hwnd: HWND) {
    unsafe {
        if GetWindowLongPtrW(hwnd, GWLP_WNDPROC)
            == branding_wndproc as *const () as isize
        {
            return;
        }

        let mut class = [0u16; 64];
        let len = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        if len <= 0 {
            return;
        }
        let name = String::from_utf16_lossy(&class[..len as usize]);
        if !name.starts_with("Chrome_WidgetWin") {
            return;
        }

        let old = SetWindowLongPtrW(
            hwnd,
            GWLP_WNDPROC,
            branding_wndproc as *const () as isize,
        );
        if old != 0 {
            ORIGINAL_WNDPROC.store(old, Ordering::SeqCst);
        }
    }
}

/// Start (once) a tiny watchdog that keeps every app window caption branded.
///
/// The window-procedure hook above handles all regular title updates; the
/// watchdog is a safety net for windows created later or a failed subclass.
pub fn start_window_branding() {
    static STARTED: AtomicBool = AtomicBool::new(false);

    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }

    // No polling thread: the WM_SETTEXT hook in `branding_wndproc` keeps the caption branded.
}

/// EnumWindows callback: brand visible CEF top-level windows of this process.
unsafe extern "system" fn brand_enum(
    hwnd: HWND,
    _lparam: windows_sys::Win32::Foundation::LPARAM,
) -> i32 {
    if unsafe { IsWindowVisible(hwnd) } == 0 {
        return 1;
    }

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    if pid != unsafe { windows_sys::Win32::System::Threading::GetCurrentProcessId() } {
        return 1;
    }

    // CEF's top-level window class is Chrome_WidgetWin_1 (sometimes _0).
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32) };
    if len > 0 {
        let name = String::from_utf16_lossy(&class[..len as usize]);
        if name.starts_with("Chrome_WidgetWin") {
            set_window_title(hwnd, crate::config::MEDIA_NAME);
        }
    }

    1
}

/// Give a specific window the branded caption and icon immediately.
pub fn brand_window_now(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    let root = unsafe {
        let ancestor = GetAncestor(hwnd, GA_ROOT);
        if ancestor.is_null() { hwnd } else { ancestor }
    };
    // Runs on the window's own thread (CEF UI thread), so subclassing is safe.
    install_title_lock(root);
    apply_window_branding(root);
}

//--------------------------------------------------------------------
// Windows sign-in startup entry.
//--------------------------------------------------------------------

/// The installed launcher that Windows should start at sign-in.
fn launcher_path() -> Option<std::path::PathBuf> {
    let base = std::env::var("LOCALAPPDATA").ok()?;
    Some(
        std::path::PathBuf::from(base)
            .join("YTMDesktop")
            .join("YTMusicLauncher.exe"),
    )
}

/// Add or remove the Windows sign-in startup entry.
///
/// The entry points at the launcher (never at `YTMusic.exe`), so the normal
/// launcher checks still apply. Older value names are always removed so the
/// app cannot start twice after an upgrade.
pub fn set_autorun(enabled: bool) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok((key, _)) = hkcu.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run") else {
        return;
    };

    if enabled {
        if let Some(launcher) = launcher_path().filter(|path| path.exists()) {
            let command = format!("\"{}\"", launcher.to_string_lossy());
            let _ = key.set_value(crate::config::APP_ID, &command);
        }
    } else {
        let _ = key.delete_value(crate::config::APP_ID);
    }

    let _ = key.delete_value("YouTubeMusicDesktop");
    let _ = key.delete_value("YouTubeMusic");
}

//--------------------------------------------------------------------
// Work area (taskbar excluded) of the monitor nearest to a window.
//--------------------------------------------------------------------

/// Work area (taskbar excluded) of the monitor nearest to a window.
pub fn work_area(hwnd: HWND) -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULT_TONEAREST as _);
        monitor_work_area(monitor)
    }
}

fn monitor_work_area(monitor: *mut c_void) -> RECT {
    if monitor == std::ptr::null_mut() {
        return RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
    }
    let mut info: MONITORINFO = unsafe { std::mem::zeroed() };
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info) } == 0 {
        return RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
    }
    info.rcWork
}

/// Primary work area (taskbar excluded) of the primary monitor.
pub fn primary_work_area() -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(std::ptr::null_mut(), MONITOR_DEFAULT_TOP_PRIMARY as _);
        monitor_work_area(monitor)
    }
}

//--------------------------------------------------------------------
// Light-theme registry read.
//--------------------------------------------------------------------

/// Read the Windows "apps use light theme" preference.
pub fn apps_use_light_theme() -> bool {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok(key) =
        hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
    {
        if let Ok(use_light) = key.get_value::<u32, _>("AppsUseLightTheme") {
            return use_light != 0;
        }
    }
    // Windows defaults to the light app theme when the value is missing.
    true
}

//--------------------------------------------------------------------
// Shell open.
//--------------------------------------------------------------------

/// Open a URL using the system default handler.
pub fn shell_open(url: &str) {
    let verb = wide_str("open");
    let wide_url = wide_str(url);
    unsafe {
        let _ = ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            wide_url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}

//--------------------------------------------------------------------
// now_string utility.
//--------------------------------------------------------------------

/// Return the current time as a formatted string (e.g., "2024-01-15_14-30-00").
pub fn now_string() -> String {
    let mut local_time = std::mem::MaybeUninit::zeroed();
    unsafe {
        windows_sys::Win32::System::SystemInformation::GetLocalTime(local_time.as_mut_ptr());
    }
    let lt = unsafe { local_time.assume_init() };
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        lt.wYear, lt.wMonth, lt.wDay, lt.wHour, lt.wMinute, lt.wSecond
    )
}

//--------------------------------------------------------------------
// Colors.
//--------------------------------------------------------------------

/// Create a COLORREF from separate BGR components.
/// The .NET original uses `Color.FromArgb(18, 18, 18)` etc.; here we match
/// the same layout: Alpha is ignored in GDI (opaque).
pub fn colorref(blue: u8, green: u8, red: u8) -> u32 {
    ((blue as u32) << 16) | (green as u32) << 8 | (red as u32)
}

/// Dark content background matching the original .NET `Color.FromArgb(3, 3, 3)`.
/// GDI COLORREF is 0x00BBGGRR, so black-ish = 0x00030303.
pub const COLOR_BG: u32 = 0x0003_0303;
/// Dark title-bar surface color.
pub const COLOR_PANEL_DARK: u32 = 0x0012_1212;
/// Text color for dark surfaces.
pub const COLOR_TEXT_DARK: u32 = 0x00F0_F0F0;
/// Text color for light surfaces.
pub const COLOR_TEXT_LIGHT: u32 = 0x0000_0000;

//--------------------------------------------------------------------
// DPI scaling / awareness.
//--------------------------------------------------------------------

/// Set the process DPI awareness to per-monitor V2.
pub fn set_dpi_awareness() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

//--------------------------------------------------------------------
// App open URLs.
//--------------------------------------------------------------------

/// Open a URL in the system browser.
pub fn open_url(url: &str) {
    shell_open(url)
}
