//! Native Win32 shell window with the custom YTMusic title bar.
//!
//! The embedded CEF browser is created as a child window of this shell. The
//! shell owns the top-level window, paints the title bar (logo, navigation,
//! title, settings/mute and window controls) and forwards the button actions
//! to the browser.

use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicUsize, Ordering};
use std::sync::OnceLock;

use cef::{Browser, CefString, Frame, ImplBrowser, ImplBrowserHost, ImplFrame};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, FF_DONTCARE, FillRect, FW_NORMAL, GetMonitorInfoW,
    InvalidateRect, MONITORINFO, MONITOR_DEFAULTTONEAREST, MonitorFromWindow,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, SRCCOPY, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DI_NORMAL, DefWindowProcW, DestroyIcon,
    DestroyWindow, DrawIconEx, GetClientRect, HTCAPTION, HTCLIENT, HTBOTTOM, HTBOTTOMLEFT,
    HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, ICON_BIG, ICON_SMALL, IDC_ARROW,
    IMAGE_ICON, IsIconic, IsWindow, IsZoomed, LR_DEFAULTCOLOR, LoadCursorW, LoadImageW, MINMAXINFO, RegisterClassExW,
    SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SW_SHOW, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SendMessageW, PostMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, WM_ACTIVATE, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCACTIVATE, WM_NCCALCSIZE,
    WM_NCHITTEST, WM_NCPAINT, WM_PAINT, WM_QUERYENDSESSION, WM_ENDSESSION, WM_SETFOCUS,
    WM_SETCURSOR, WM_SETICON, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOLORCHANGE, WM_THEMECHANGED,
    WNDCLASSEXW, WS_CLIPCHILDREN,
    WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU,
    WS_THICKFRAME,
};

use crate::config;
use crate::scripts;
use crate::help;
use crate::hotkeys::{self, Action};
use crate::tray;
use crate::session;
use crate::settings;
use crate::state;
use crate::update;
use crate::util;
use crate::settings_ui;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    SC_CLOSE, SW_HIDE, WM_COMMAND, WM_HOTKEY, WM_SYSCOMMAND,
};
use windows_sys::Win32::UI::WindowsAndMessaging::RegisterWindowMessageW;

const CLASS_NAME: &str = "YTMusicShellWindow";

const BTN_BACK: usize = 0;
const BTN_HOME: usize = 1;
const BTN_FORWARD: usize = 2;
const BTN_SETTINGS: usize = 3;
const BTN_MUTE: usize = 4;
const BTN_MIN: usize = 5;
const BTN_MAX: usize = 6;
const BTN_CLOSE: usize = 7;
const BTN_HELP: usize = 8;
const BTN_NONE: usize = usize::MAX;

static SHELL_HWND: AtomicIsize = AtomicIsize::new(0);
static BROWSER_ID: AtomicI32 = AtomicI32::new(0);
static BROWSER_HWND: AtomicIsize = AtomicIsize::new(0);
static HOVER_BUTTON: AtomicUsize = AtomicUsize::new(BTN_NONE);
static PRESSED_BUTTON: AtomicUsize = AtomicUsize::new(BTN_NONE);
static DARK_THEME: AtomicBool = AtomicBool::new(true);
static THEME_FROM_PAGE: AtomicBool = AtomicBool::new(false);
static CAN_GO_BACK: AtomicBool = AtomicBool::new(false);
static CAN_GO_FORWARD: AtomicBool = AtomicBool::new(false);
static MUTED: AtomicBool = AtomicBool::new(false);
static PAGE_HIDDEN: AtomicBool = AtomicBool::new(false);
static CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
/// True while the mouse is inside the window and `TrackMouseEvent` is armed.
static TRACKING: AtomicBool = AtomicBool::new(false);
/// Posted from any thread to restore the window on the UI thread.
const WM_RESTORE: u32 = windows_sys::Win32::UI::WindowsAndMessaging::WM_APP + 2;

/// Get the native shell window handle.
pub fn hwnd() -> HWND {
    SHELL_HWND.load(Ordering::SeqCst) as HWND
}

/// Bounds of the area below the custom title bar, in shell client pixels.
pub fn content_bounds() -> cef::Rect {
    let shell = hwnd();
    if shell.is_null() {
        return cef::Rect {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
        };
    }
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(shell, &mut rc) };
    let top = title_height(shell);
    cef::Rect {
        x: 0,
        y: top,
        width: rc.right.max(0),
        height: (rc.bottom - top).max(0),
    }
}

/// Create the native shell window. Call once, on the CEF UI thread.
pub fn create() -> bool {
    let existing = hwnd();
    if !existing.is_null() {
        return true;
    }

    DARK_THEME.store(!util::apps_use_light_theme(), Ordering::SeqCst);

    let module = unsafe { GetModuleHandleW(std::ptr::null()) };
    let instance = module;
    let class_name = wide(CLASS_NAME);
    let title = wide(config::MEDIA_NAME);

    if !CLASS_REGISTERED.swap(true, Ordering::SeqCst) {
        let icon = load_app_icon();
        let mut wc: WNDCLASSEXW = unsafe { std::mem::zeroed() };
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = instance;
        wc.hIcon = icon;
        wc.hIconSm = icon;
        wc.hCursor = unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) };
        wc.hbrBackground = std::ptr::null_mut();
        wc.lpszMenuName = std::ptr::null();
        wc.lpszClassName = class_name.as_ptr();
        unsafe { RegisterClassExW(&wc) };
    }

    let dpi = unsafe { GetDpiForSystem() }.max(96);
    let work = util::primary_work_area();
    let work_w = (work.right - work.left).max(1);
    let work_h = (work.bottom - work.top).max(1);

    let wanted_w = scale(1200, dpi);
    let wanted_h = scale(800, dpi);
    let width = wanted_w.min((work_w as f64 * 0.80) as i32).max(scale(800, dpi));
    let height = wanted_h
        .min((work_h as f64 * 0.85) as i32)
        .max(scale(500, dpi));
    let x = work.left + (work_w - width) / 2;
    let y = work.top + (work_h - height) / 2;

    let style = WS_POPUP
        | WS_THICKFRAME
        | WS_MINIMIZEBOX
        | WS_MAXIMIZEBOX
        | WS_SYSMENU
        | WS_CLIPCHILDREN
        | WS_CLIPSIBLINGS;

    let window = unsafe {
        CreateWindowExW(
            WS_EX_APPWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            instance,
            std::ptr::null_mut(),
        )
    };

    if window.is_null() {
        return false;
    }

    SHELL_HWND.store(window as isize, Ordering::SeqCst);

    // Claim the whole window rectangle as client area right away. Without this
    // frame recalculation the standard 8px resize border stays visible until
    // the window is resized for the first time.
    unsafe {
        SetWindowPos(
            window,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }

    // Rounded window corners on Windows 11; ignored on older versions.
    let round = DWMWCP_ROUND;
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &round as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
        let border = DWMWA_COLOR_NONE;
        DwmSetWindowAttribute(
            window,
            DWMWA_BORDER_COLOR as u32,
            &border as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
    }

    let icon = load_app_icon();
    if !icon.is_null() {
        unsafe {
            SendMessageW(window, WM_SETICON, ICON_BIG as WPARAM, icon as isize);
            SendMessageW(window, WM_SETICON, ICON_SMALL as WPARAM, icon as isize);
        }
    }

    // Hotkeys and the tray icon live as long as the shell window.
    let hotkey_config = crate::state::with_state_ref(|s| s.hotkeys);
    hotkeys::register(window, &hotkey_config);
    tray::add(window);

    // The window stays hidden until the first page load; see `show_ready`.
    true
}

/// Destroy the shell window, if it exists.
pub fn destroy() {
    let window = hwnd();
    if !window.is_null() {
        unsafe { DestroyWindow(window) };
    }
}

/// Attach the CEF child browser to the shell and place it below the title bar.
pub fn attach_browser(browser: &mut Browser) {
    BROWSER_ID.store(browser.identifier(), Ordering::SeqCst);

    if let Some(host) = browser.host() {
        let raw = host.window_handle().0 as isize;
        BROWSER_HWND.store(raw, Ordering::SeqCst);
        MUTED.store(host.is_audio_muted() != 0, Ordering::SeqCst);
        host.set_focus(1);
    }

    sync_navigation(browser);
    layout_browser();
    invalidate(hwnd());
}

/// Clear the browser references and close the shell. Called from
/// `LifeSpanHandler::on_before_close`.
pub fn on_browser_closed() {
    BROWSER_ID.store(0, Ordering::SeqCst);
    BROWSER_HWND.store(0, Ordering::SeqCst);
    destroy();
}

/// Keep the back/forward button state in sync with the browser.
pub fn sync_navigation(browser: &Browser) {
    set_navigation_state(
        browser.can_go_back() != 0,
        browser.can_go_forward() != 0,
    );
}

/// Update the enabled state of the back/forward buttons.
pub fn set_navigation_state(can_back: bool, can_forward: bool) {
    let old_back = CAN_GO_BACK.swap(can_back, Ordering::SeqCst);
    let old_forward = CAN_GO_FORWARD.swap(can_forward, Ordering::SeqCst);
    if old_back != can_back || old_forward != can_forward {
        invalidate(hwnd());
    }
}

/// Match the title bar to the theme YouTube Music currently uses. The page
/// reports its theme from the injected `THEME_REPORTER` script.
pub fn set_page_theme(dark: bool) {
    THEME_FROM_PAGE.store(true, Ordering::SeqCst);
    if DARK_THEME.swap(dark, Ordering::SeqCst) != dark {
        invalidate(hwnd());
    }
}

/// Resize the CEF child window so it fills everything below the title bar.
pub fn layout_browser() {
    let shell = hwnd();
    let browser = BROWSER_HWND.load(Ordering::SeqCst) as HWND;
    if shell.is_null() || browser.is_null() {
        return;
    }

    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(shell, &mut rc) };
    let top = title_height(shell);
    let width = rc.right.max(0);
    let height = (rc.bottom - top).max(0);

    unsafe {
        SetWindowPos(
            browser,
            std::ptr::null_mut(),
            0,
            top,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }

    if let Some(browser) = current_browser() {
        if let Some(host) = browser.host() {
            host.was_resized();
        }
    }
}

//====================================================================
// Window procedure
//====================================================================

unsafe extern "system" fn wndproc(
    window: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCCALCSIZE => 0,
        // The window keeps WS_THICKFRAME for native resizing/snap, but it has no
        // system frame. On every activation change DefWindowProc would otherwise
        // paint the standard resize border (a white/grey strip) inside the window.
        // Answer WM_NCACTIVATE/WM_NCPAINT ourselves so that never happens.
        WM_NCACTIVATE => 1,
        WM_NCPAINT => 0,
        WM_NCHITTEST => unsafe { hit_test(window, lparam) },
        WM_GETMINMAXINFO => {
            apply_min_max_info(window, lparam);
            0
        }
        WM_SIZE => {
            if wparam == windows_sys::Win32::UI::WindowsAndMessaging::SIZE_MINIMIZED as usize {
                // Minimized windows are treated as hidden so Chromium stops
                // painting and throttles animation/timer work.
                set_page_hidden(true);
            } else {
                set_page_hidden(false);
                layout_browser();
                invalidate(window);
            }
            0
        }
        WM_DPICHANGED => {
            let suggested = unsafe { &*(lparam as *const RECT) };
            unsafe {
                SetWindowPos(
                    window,
                    std::ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    suggested.right - suggested.left,
                    suggested.bottom - suggested.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
            }
            layout_browser();
            invalidate(window);
            0
        }
        WM_PAINT => {
            paint(window);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            on_mouse_move(window, lparam);
            0
        }
        WM_MOUSELEAVE => {
            TRACKING.store(false, Ordering::SeqCst);
            if HOVER_BUTTON.swap(BTN_NONE, Ordering::SeqCst) != BTN_NONE {
                invalidate(window);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let point = client_point(lparam);
            if let Some(index) = button_at(window, point) {
                PRESSED_BUTTON.store(index, Ordering::SeqCst);
                HOVER_BUTTON.store(index, Ordering::SeqCst);
                unsafe { SetCapture(window) };
                invalidate(window);
            }
            0
        }
        WM_LBUTTONUP => {
            let point = client_point(lparam);
            let pressed = PRESSED_BUTTON.swap(BTN_NONE, Ordering::SeqCst);
            if pressed != BTN_NONE {
                unsafe { ReleaseCapture() };
                if button_at(window, point) == Some(pressed) {
                    perform_action(pressed);
                }
                invalidate(window);
            }
            0
        }
        WM_SETCURSOR => {
            // Let DefWindowProc pick the resize arrows for the border.
            unsafe { DefWindowProcW(window, msg, wparam, lparam) }
        }
        WM_SETFOCUS | WM_ACTIVATE => {
            if msg != WM_ACTIVATE || (wparam & 0xffff) as u32 != 0 {
                focus_content();
            }
            0
        }
        // Alt+F4, the system menu's Close and any external WM_CLOSE quit the app.
        WM_SYSCOMMAND => {
            if (wparam & 0xfff0) == SC_CLOSE as usize {
                request_exit();
                0
            } else {
                unsafe { DefWindowProcW(window, msg, wparam, lparam) }
            }
        }
        WM_CLOSE => {
            close_app(window);
            0
        }
        // Windows shutdown, restart or sign-out: let it proceed and close at once.
        WM_QUERYENDSESSION => 1,
        WM_ENDSESSION => {
            if wparam != 0 {
                close_app(window);
            }
            0
        }
        WM_SETTINGCHANGE | WM_SYSCOLORCHANGE | WM_THEMECHANGED => {
            if !THEME_FROM_PAGE.load(Ordering::SeqCst) {
                let dark = !util::apps_use_light_theme();
                if DARK_THEME.swap(dark, Ordering::SeqCst) != dark {
                    invalidate(window);
                }
            }
            0
        }
        WM_DESTROY => {
            tray::remove(window);
            SHELL_HWND.store(0, Ordering::SeqCst);
            BROWSER_HWND.store(0, Ordering::SeqCst);
            0
        }
        WM_HOTKEY => {
            if let Some(action) = hotkeys::action_for(wparam) {
                perform_hotkey(action);
            }
            0
        }
        WM_RESTORE => {
            restore_now(window);
            0
        }
        tray::WM_TRAY => {
            tray::on_callback(window, lparam);
            0
        }
        WM_COMMAND => {
            on_command(wparam);
            0
        }
        _ => {
            // Explorer restarted: put the notification-area icon back.
            if msg == taskbar_created() {
                tray::add(window);
                return 0;
            }
            unsafe { DefWindowProcW(window, msg, wparam, lparam) }
        }
    }
}

/// Message Explorer broadcasts after it (re)starts.
fn taskbar_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe {
        let name = wide("TaskbarCreated");
        RegisterWindowMessageW(name.as_ptr())
    })
}

unsafe fn hit_test(window: HWND, lparam: LPARAM) -> LRESULT {
    let point = screen_point(lparam);
    let mut client = point;
    unsafe { ScreenToClient(window, &mut client) };

    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(window, &mut rc) };

    let dpi = dpi_of(window);
    if unsafe { IsZoomed(window) } == 0 {
        let edge = scale(6, dpi);
        let top_edge = scale(4, dpi);
        let left = client.x < edge;
        let right = client.x >= rc.right - edge;
        let top = client.y < top_edge;
        let bottom = client.y >= rc.bottom - edge;

        if top && left {
            return HTTOPLEFT as LRESULT;
        }
        if top && right {
            return HTTOPRIGHT as LRESULT;
        }
        if bottom && left {
            return HTBOTTOMLEFT as LRESULT;
        }
        if bottom && right {
            return HTBOTTOMRIGHT as LRESULT;
        }
        if left {
            return HTLEFT as LRESULT;
        }
        if right {
            return HTRIGHT as LRESULT;
        }
        if top {
            return HTTOP as LRESULT;
        }
        if bottom {
            return HTBOTTOM as LRESULT;
        }
    }

    if client.y < title_height(window) {
        if button_at(window, client).is_some() {
            HTCLIENT as LRESULT
        } else {
            HTCAPTION as LRESULT
        }
    } else {
        HTCLIENT as LRESULT
    }
}

fn apply_min_max_info(window: HWND, lparam: LPARAM) {
    let info_ptr = lparam as *mut MINMAXINFO;
    if info_ptr.is_null() {
        return;
    }

    let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let mut monitor_info: MONITORINFO = unsafe { std::mem::zeroed() };
    monitor_info.cbSize = size_of::<MONITORINFO>() as u32;
    if monitor.is_null() || unsafe { GetMonitorInfoW(monitor, &mut monitor_info) } == 0 {
        return;
    }

    let work = monitor_info.rcWork;
    let screen = monitor_info.rcMonitor;
    let dpi = dpi_of(window);

    unsafe {
        (*info_ptr).ptMaxPosition.x = (work.left - screen.left).abs();
        (*info_ptr).ptMaxPosition.y = (work.top - screen.top).abs();
        (*info_ptr).ptMaxSize.x = work.right - work.left;
        (*info_ptr).ptMaxSize.y = work.bottom - work.top;
        (*info_ptr).ptMinTrackSize.x = scale(800, dpi);
        (*info_ptr).ptMinTrackSize.y = scale(500, dpi);
    }
}

fn on_mouse_move(window: HWND, lparam: LPARAM) {
    let point = client_point(lparam);
    let hover = button_at(window, point).unwrap_or(BTN_NONE);
    if HOVER_BUTTON.swap(hover, Ordering::SeqCst) != hover {
        invalidate(window);
    }

    // Arm WM_MOUSELEAVE once per enter, not on every move.
    if !TRACKING.swap(true, Ordering::SeqCst) {
        let mut track: TRACKMOUSEEVENT = unsafe { std::mem::zeroed() };
        track.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
        track.dwFlags = TME_LEAVE;
        track.hwndTrack = window;
        track.dwHoverTime = 0;
        unsafe { TrackMouseEvent(&mut track) };
    }
}

fn perform_action(index: usize) {
    match index {
        BTN_BACK => {
            let _ = with_browser(|browser| {
                if browser.can_go_back() != 0 {
                    browser.go_back();
                }
            });
            focus_content();
        }
        BTN_HOME => {
            let _ = with_browser(|browser| {
                if let Some(frame) = browser.main_frame() {
                    exec_js(&frame, scripts::HOME);
                }
            });
            focus_content();
        }
        BTN_FORWARD => {
            let _ = with_browser(|browser| {
                if browser.can_go_forward() != 0 {
                    browser.go_forward();
                }
            });
            focus_content();
        }
        BTN_SETTINGS => settings_ui::open(),
        BTN_MUTE => {
            toggle_mute();
            focus_content();
        }
        BTN_MIN => {
            let window = hwnd();
            if !window.is_null() {
                unsafe { ShowWindow(window, SW_MINIMIZE) };
            }
        }
        BTN_MAX => {
            let window = hwnd();
            if !window.is_null() {
                let command = if unsafe { IsZoomed(window) } != 0 {
                    SW_RESTORE
                } else {
                    SW_MAXIMIZE
                };
                unsafe { ShowWindow(window, command) };
            }
        }
        BTN_HELP => help::show_menu(hwnd()),
        BTN_CLOSE => {
            let window = hwnd();
            if !window.is_null() {
                hide_to_tray(window);
            }
        }
        // BTN_HELP opens the native help menu (see above).
        _ => {}
    }
}

/// Close the app: destroys the shell window (and with it the CEF child window).
/// The life-span handler then stops the message loop so shutdown is clean.
fn close_app(window: HWND) {
    // Silence the page right away. CEF teardown takes a moment, and without
    // this the current song keeps playing until the process exits.
    let _ = with_browser(|browser| {
        if let Some(host) = browser.host() {
            host.set_audio_muted(1);
        }
    });
    exec_on_page(
        "(function(){document.querySelectorAll('video,audio').forEach(function(m){try{m.pause();m.muted=true;}catch(e){}});})();",
    );

    session::save_now();
    destroy();
    // No browser means no `on_before_close` callback to stop the loop.
    if BROWSER_ID.load(Ordering::SeqCst) == 0 {
        cef::quit_message_loop();
    }
    let _ = window;
}

fn toggle_mute() {
    let next = with_browser(|browser| {
        if let Some(host) = browser.host() {
            let muted = host.is_audio_muted() != 0;
            host.set_audio_muted(if muted { 0 } else { 1 });
            !muted
        } else {
            !MUTED.load(Ordering::SeqCst)
        }
    })
    .unwrap_or_else(|| !MUTED.load(Ordering::SeqCst));

    MUTED.store(next, Ordering::SeqCst);
    invalidate(hwnd());
}

fn focus_content() {
    let browser = BROWSER_HWND.load(Ordering::SeqCst) as HWND;
    if !browser.is_null() {
        unsafe { SetFocus(browser) };
    }
}

fn current_browser() -> Option<Browser> {
    let id = BROWSER_ID.load(Ordering::SeqCst);
    if id <= 0 {
        return None;
    }
    cef::browser_host_get_browser_by_identifier(id)
}

fn with_browser<R>(f: impl FnOnce(&Browser) -> R) -> Option<R> {
    current_browser().map(|browser| f(&browser))
}

fn exec_js(frame: &Frame, code: &str) {
    let code = CefString::from(code);
    frame.execute_java_script(Some(&code), None, 0);
}

//====================================================================
// Painting
//====================================================================

fn paint(window: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let hdc = unsafe { BeginPaint(window, &mut ps) };
    if hdc.is_null() {
        return;
    }

    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(window, &mut rc) };

    // Only the title bar is painted here; the browser child covers the rest.
    rc.bottom = title_height(window);

    if rc.right <= 0 || rc.bottom <= 0 {
        unsafe { EndPaint(window, &ps) };
        return;
    }

    let memory = unsafe { CreateCompatibleDC(hdc) };
    let bitmap = if memory.is_null() {
        std::ptr::null_mut()
    } else {
        unsafe { CreateCompatibleBitmap(hdc, rc.right, rc.bottom) }
    };

    if !memory.is_null() && !bitmap.is_null() {
        let old = unsafe { SelectObject(memory, bitmap) };
        draw_title_bar(memory, window, &rc);
        unsafe {
            BitBlt(hdc, 0, 0, rc.right, rc.bottom, memory, 0, 0, SRCCOPY);
            SelectObject(memory, old);
            DeleteObject(bitmap);
            DeleteDC(memory);
        }
    } else {
        if !bitmap.is_null() {
            unsafe { DeleteObject(bitmap) };
        }
        if !memory.is_null() {
            unsafe { DeleteDC(memory) };
        }
        draw_title_bar(hdc, window, &rc);
    }

    unsafe { EndPaint(window, &ps) };
}

fn draw_title_bar(hdc: *mut c_void, window: HWND, rc: &RECT) {
    let dpi = dpi_of(window);
    let height = title_height(window);
    let width = rc.right;
    let palette = palette();

    fill_rect(
        hdc,
        RECT {
            left: 0,
            top: 0,
            right: rc.right,
            bottom: rc.bottom,
        },
        palette.background,
    );

    // App logo / icon.
    let icon_size = scale(16, dpi);
    let icon = unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as *const u16,
            IMAGE_ICON,
            icon_size,
            icon_size,
            LR_DEFAULTCOLOR,
        ) as *mut c_void
    };
    if !icon.is_null() {
        unsafe {
            DrawIconEx(
                hdc,
                scale(12, dpi),
                (height - icon_size) / 2,
                icon,
                icon_size,
                icon_size,
                0,
                std::ptr::null_mut(),
                DI_NORMAL,
            );
            DestroyIcon(icon);
        }
    }

    let maximized = unsafe { IsZoomed(window) } != 0;
    let rects = button_rects(width, height, dpi);
    for (index, rect) in rects {
        let enabled = match index {
            BTN_BACK => CAN_GO_BACK.load(Ordering::SeqCst),
            BTN_FORWARD => CAN_GO_FORWARD.load(Ordering::SeqCst),
            _ => true,
        };
        let active = (HOVER_BUTTON.load(Ordering::SeqCst) == index
            || PRESSED_BUTTON.load(Ordering::SeqCst) == index)
            && enabled;

        let background = if active {
            if index == BTN_CLOSE {
                palette.close_hover
            } else {
                palette.hover
            }
        } else {
            palette.background
        };
        fill_rect(hdc, rect, background);

        let glyph = match index {
            BTN_BACK => "\u{E72B}",
            BTN_HOME => "\u{E80F}",
            BTN_FORWARD => "\u{E72A}",
            BTN_SETTINGS => "\u{E713}",
            BTN_MUTE => {
                if MUTED.load(Ordering::SeqCst) {
                    "\u{E74F}"
                } else {
                    "\u{E767}"
                }
            }
            BTN_MIN => "\u{E921}",
            BTN_MAX => {
                if maximized {
                    "\u{E923}"
                } else {
                    "\u{E922}"
                }
            }
            BTN_CLOSE => "\u{E8BB}",
            BTN_HELP => "\u{E897}",
            _ => "",
        };

        let foreground = if !enabled {
            blend(palette.foreground, background, 4)
        } else if active && index == BTN_CLOSE {
            rgb(255, 255, 255)
        } else {
            palette.foreground
        };

        let mut glyph_rect = rect;
        draw_text(
            hdc,
            &mut glyph_rect,
            glyph,
            foreground,
            dpi,
            10,
            "Segoe MDL2 Assets",
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
    }

    // Window title, painted by us instead of Windows.
    let left = scale(36, dpi) + 4 * scale(40, dpi) + scale(8, dpi);
    let right = width - 5 * scale(46, dpi) - scale(8, dpi);
    if right > left {
        let mut rect = RECT {
            left,
            top: 0,
            right,
            bottom: height,
        };
        draw_text(
            hdc,
            &mut rect,
            config::MEDIA_NAME,
            palette.foreground,
            dpi,
            9,
            "Segoe UI",
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
    }
}

/// Fonts are created once per size and reused; they are never deleted while the app runs.
static FONT_CACHE: std::sync::Mutex<Vec<((i32, u32, String), isize)>> = std::sync::Mutex::new(Vec::new());

fn cached_font(points: i32, dpi: u32, face: &str) -> *mut c_void {
    let key = (points, dpi, face.to_string());
    let mut cache = FONT_CACHE.lock().expect("font cache locked");
    if let Some((_, font)) = cache.iter().find(|(k, _)| *k == key) {
        return *font as *mut c_void;
    }

    let height = -((points * dpi as i32) / 72);
    let face_wide = wide(face);
    let font = unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            FW_NORMAL as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face_wide.as_ptr(),
        )
    };
    cache.push((key, font as isize));
    font
}

fn draw_text(
    hdc: *mut c_void,
    rect: &mut RECT,
    text: &str,
    color: u32,
    dpi: u32,
    points: i32,
    face: &str,
    flags: u32,
) {
    if text.is_empty() {
        return;
    }

    let font = cached_font(points, dpi, face);
    if font.is_null() {
        return;
    }

    let text = wide(text);
    unsafe {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, color);
        DrawTextW(hdc, text.as_ptr(), (text.len() - 1) as i32, rect, flags);
        SelectObject(hdc, old);
    }
}

fn fill_rect(hdc: *mut c_void, rect: RECT, color: u32) {
    let brush = unsafe { CreateSolidBrush(color) };
    if brush.is_null() {
        return;
    }
    unsafe {
        FillRect(hdc, &rect, brush);
        DeleteObject(brush);
    }
}

struct Palette {
    background: u32,
    foreground: u32,
    hover: u32,
    close_hover: u32,
}

fn palette() -> Palette {
    if DARK_THEME.load(Ordering::SeqCst) {
        Palette {
            background: rgb(18, 18, 18),
            foreground: rgb(255, 255, 255),
            hover: rgb(58, 58, 58),
            close_hover: rgb(232, 17, 35),
        }
    } else {
        Palette {
            background: rgb(255, 255, 255),
            foreground: rgb(0, 0, 0),
            hover: rgb(229, 229, 229),
            close_hover: rgb(232, 17, 35),
        }
    }
}

/// Blend `foreground` into `background`; 4/10 foreground matches the old app.
fn blend(foreground: u32, background: u32, foreground_weight: u32) -> u32 {
    let total = 10;
    let background_weight = total - foreground_weight;
    let fg_r = foreground & 0xff;
    let fg_g = (foreground >> 8) & 0xff;
    let fg_b = (foreground >> 16) & 0xff;
    let bg_r = background & 0xff;
    let bg_g = (background >> 8) & 0xff;
    let bg_b = (background >> 16) & 0xff;

    let r = (fg_r * foreground_weight + bg_r * background_weight) / total;
    let g = (fg_g * foreground_weight + bg_g * background_weight) / total;
    let b = (fg_b * foreground_weight + bg_b * background_weight) / total;
    r | (g << 8) | (b << 16)
}

//====================================================================
// Geometry helpers
//====================================================================

fn button_rects(width: i32, height: i32, dpi: u32) -> [(usize, RECT); 9] {
    let control = scale(46, dpi);
    let nav = scale(40, dpi);
    let left = scale(36, dpi);

    let cell = |x: i32, w: i32| RECT {
        left: x,
        top: 0,
        right: x + w,
        bottom: height,
    };

    [
        (BTN_BACK, cell(left, nav)),
        (BTN_HOME, cell(left + nav, nav)),
        (BTN_FORWARD, cell(left + 2 * nav, nav)),
        (BTN_HELP, cell(left + 3 * nav, nav)),
        (BTN_SETTINGS, cell(width - 4 * control, control)),
        (BTN_MUTE, cell(width - 5 * control, control)),
        (BTN_MIN, cell(width - 3 * control, control)),
        (BTN_MAX, cell(width - 2 * control, control)),
        (BTN_CLOSE, cell(width - control, control)),
    ]
}

fn button_at(window: HWND, point: POINT) -> Option<usize> {
    if point.y < 0 || point.y >= title_height(window) {
        return None;
    }
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(window, &mut rc) };
    let dpi = dpi_of(window);
    let rects = button_rects(rc.right, title_height(window), dpi);
    for (index, rect) in rects {
        if point.x >= rect.left && point.x < rect.right && point.y < rect.bottom {
            return Some(index);
        }
    }
    None
}

fn title_height(window: HWND) -> i32 {
    scale(34, dpi_of(window))
}

fn dpi_of(window: HWND) -> u32 {
    if window.is_null() {
        return 96;
    }
    let dpi = unsafe { GetDpiForWindow(window) };
    if dpi == 0 { 96 } else { dpi }
}

fn scale(value: i32, dpi: u32) -> i32 {
    ((value as f64) * (dpi as f64) / 96.0).round() as i32
}

fn empty_rect() -> RECT {
    RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    }
}

fn client_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam as i32 & 0xffff) as i16 as i32,
        y: ((lparam >> 16) as i32 & 0xffff) as i16 as i32,
    }
}

fn screen_point(lparam: LPARAM) -> POINT {
    client_point(lparam)
}

fn invalidate(window: HWND) {
    if window.is_null() {
        return;
    }
    let mut rc: RECT = unsafe { std::mem::zeroed() };
    unsafe { GetClientRect(window, &mut rc) };
    rc.bottom = title_height(window);
    unsafe { InvalidateRect(window, &rc, 0) };
}

fn load_app_icon() -> *mut c_void {
    unsafe {
        LoadImageW(
            GetModuleHandleW(std::ptr::null()),
            1 as *const u16,
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTCOLOR,
        )
    }
}

/// `COLORREF` is `0x00BBGGRR`.
fn rgb(red: u8, green: u8, blue: u8) -> u32 {
    (red as u32) | ((green as u32) << 8) | ((blue as u32) << 16)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Bring the shell window to the front. Safe to call from any thread.
pub fn restore() {
    let window = hwnd();
    if window.is_null() {
        return;
    }
    // Always handle activation and CEF visibility on the UI thread.
    unsafe {
        PostMessageW(window, WM_RESTORE, 0, 0);
    }
}

fn restore_now(window: HWND) {
    if window.is_null() {
        return;
    }
    set_page_hidden(false);
    unsafe {
        if IsIconic(window) != 0 {
            ShowWindow(window, SW_RESTORE);
        } else {
            ShowWindow(window, SW_SHOW);
        }
        SetForegroundWindow(window);
    }
}

/// Tell CEF whether the page is hidden so Chromium can stop painting and
/// throttle background work while the window is in the tray or minimized.
fn set_page_hidden(hidden: bool) {
    if PAGE_HIDDEN.swap(hidden, Ordering::SeqCst) == hidden {
        return;
    }
    let _ = with_browser(|browser| {
        if let Some(host) = browser.host() {
            host.was_hidden(if hidden { 1 } else { 0 });
        }
    });
}

/// Ask the shell to close (same path as the title-bar close button). Safe from any thread.
pub fn request_close() {
    request_exit();
}

/// Show the main window after the first page load.
pub fn show_ready() {
    let window = hwnd();
    if !window.is_null() && unsafe { IsWindow(window) } != 0 {
        unsafe {
            ShowWindow(window, SW_SHOW);
            SetForegroundWindow(window);
        }
    }
}

/// Quit for real: save the session and destroy the shell window (from any thread).
pub fn request_exit() {
    session::save_now();
    let window = hwnd();
    if window.is_null() {
        cef::quit_message_loop();
        return;
    }
    unsafe { PostMessageW(window, WM_CLOSE, 0, 0) };
}

/// Title-bar X: hide the window in the notification area. Alt+F4 and tray Exit quit.
fn hide_to_tray(window: HWND) {
    settings_ui::close();
    set_page_hidden(true);
    unsafe { ShowWindow(window, SW_HIDE) };
    tray::show_hint_once(window);
}

fn on_command(wparam: WPARAM) {
    match wparam & 0xffff {
        tray::CMD_SHOW => restore(),
        tray::CMD_PLAY_PAUSE => perform_hotkey(Action::PlayPause),
        tray::CMD_NEXT => perform_hotkey(Action::Next),
        tray::CMD_PREVIOUS => perform_hotkey(Action::Previous),
        tray::CMD_EXIT => request_exit(),
        tray::CMD_FEEDBACK => util::shell_open(config::URL_FEEDBACK),
        tray::CMD_SETTINGS => settings_ui::open(),
        tray::CMD_UPDATE => {
            if update::restart_to_update() {
                request_exit();
            }
        }
        id if help::is_command(id) => help::open(id),
        _ => {}
    }
}

/// Run a media action on the page (or toggle mute on the host).
fn perform_hotkey(action: Action) {
    match action {
        Action::PlayPause => exec_on_page(scripts::PLAY_PAUSE),
        Action::Next => exec_on_page(scripts::NEXT),
        Action::Previous => exec_on_page(scripts::PREVIOUS),
        Action::Mute => toggle_mute(),
    }
}

fn exec_on_page(code: &str) {
    let _ = with_browser(|browser| {
        if let Some(frame) = browser.main_frame() {
            exec_js(&frame, code);
        }
    });
}

/// Sign out immediately: remove the sign-in cookies, flush the store and return to
/// the signed-out home page. Settings, the last track and its position are kept.
pub fn sign_out() {
    session::save_now();
    if !session::clear_sign_in() {
        // The cookie manager is not ready yet: at least return to the home page.
        reload_home();
    }
}

/// Called on the CEF UI thread once the sign-in cookies are gone.
pub fn on_signed_out() {
    reload_home();
    let text = config::localize("Hesabınızdan çıkış yapıldı.", "You have been signed out.");
    tray::balloon(hwnd(), config::MEDIA_NAME, text);
}

fn reload_home() {
    let _ = with_browser(|browser| {
        if let Some(frame) = browser.main_frame() {
            let url = CefString::from(config::START_URL);
            frame.load_url(Some(&url));
        }
    });
}

/// Save the auto-continue preference and apply it to the open page at once.
pub fn set_auto_continue(enabled: bool) {
    state::with_state(|s| {
        s.config.auto_continue = enabled;
        let _ = settings::save_app_config(&s.config);
    });
    let value = if enabled { "true" } else { "false" };
    exec_on_page(&format!("window.__ytmAutoContinueEnabled={value};"));
}
