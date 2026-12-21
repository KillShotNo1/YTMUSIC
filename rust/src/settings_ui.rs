//! Native "YTMusic Settings" window (title-bar gear and tray > Settings).
//!
//! It matches the app's custom chrome and dark/light theme, and edits the app's own
//! preferences: auto-continue, startup, updates, global hotkeys and sign-out.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, EndPaint,
    FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HDC, HFONT, InvalidateRect, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, SRCCOPY, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    FillModeWinding, FlushIntentionSync, GdipAddPathArc, GdipClosePathFigure, GdipCreateFromHDC,
    GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics,
    GdipDeletePath, GdipDeletePen, GdipDrawLine, GdipDrawPath, GdipFillEllipse, GdipFillPath,
    GdipFillRectangle, GdipFlush, GdipSetPenLineJoin, GdipSetPixelOffsetMode,
    GdipSetSmoothingMode, GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, GpPath,
    GpPen, GpSolidFill, LineJoinRound, PixelOffsetModeHighQuality, SmoothingModeAntiAlias,
    UnitPixel,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyNameTextW, GetKeyState, MapVirtualKeyW, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE,
    TRACKMOUSEEVENT, TrackMouseEvent, MAPVK_VK_TO_VSC, VK_BACK, VK_CONTROL, VK_DELETE, VK_ESCAPE,
    VK_F4, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DI_NORMAL, DrawIconEx,
    GetClientRect, GetWindowLongPtrW, GetWindowRect, HTCAPTION, HTCLIENT, ICON_BIG, ICON_SMALL,
    IDC_ARROW, IDC_HAND, IMAGE_ICON, IsWindowVisible, LoadCursorW, LoadImageW, MINMAXINFO,
    PostMessageW, RegisterClassExW, SC_CLOSE, SendMessageW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, GWLP_USERDATA, LR_DEFAULTCOLOR, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOZORDER, SWP_NOSIZE, SW_SHOW, WM_APP, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_NCACTIVATE, WM_NCCALCSIZE, WM_NCDESTROY, WM_NCHITTEST, WM_NCPAINT, WM_PAINT,
    WM_SETCURSOR, WM_SETICON, WM_SYSCOMMAND, WM_SYSKEYDOWN, WNDCLASSEXW, WS_CLIPCHILDREN,
    WS_EX_TOOLWINDOW, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

use crate::config;
use crate::hotkeys;
use crate::settings::{self, HotkeyConfig};
use crate::shell;
use crate::state;
use crate::update;
use crate::util;

const CLASS_NAME: &str = "YTMusicSettingsWindow";
const WM_APP_UPDATE: u32 = WM_APP + 10;
const WM_APP_CLOSE: u32 = WM_APP + 11;

// Logical layout (96 DPI pixels); everything is scaled by the window DPI.
const WIN_W: f32 = 600.0;
const WIN_H: f32 = 782.0;
const TITLE_H: f32 = 36.0;
const CLOSE_W: f32 = 46.0;
const PAD: f32 = 20.0;
const INNER: f32 = 20.0;
const CARD_W: f32 = WIN_W - 2.0 * PAD;

const HEAD_Y: f32 = 50.0;
const SUB_Y: f32 = 84.0;

const CARD1_Y: f32 = 112.0;
const CARD1_H: f32 = 72.0;

const CARD_START_Y: f32 = 196.0;
const CARD_START_H: f32 = 72.0;

const CARD2_Y: f32 = 280.0;
const CARD2_H: f32 = 148.0;

const CARD3_Y: f32 = 440.0;
const CARD3_H: f32 = 202.0;

const CARD4_Y: f32 = 654.0;
const CARD4_H: f32 = 60.0;

const FOOTER_Y: f32 = 728.0;

const TOGGLE_W: f32 = 44.0;
const TOGGLE_H: f32 = 24.0;
const TOGGLE_X: f32 = WIN_W - PAD - INNER - TOGGLE_W;

const PILL_W: f32 = 160.0;
const PILL_H: f32 = 26.0;
const PILL_X: f32 = WIN_W - PAD - INNER - PILL_W;
const HOTKEY_Y0: f32 = CARD3_Y + 40.0;
const HOTKEY_ROW_H: f32 = 32.0;

const CHECK_W: f32 = 164.0;
const CHECK_H: f32 = 32.0;
const CHECK_Y: f32 = CARD2_Y + 102.0;

const RESET_W: f32 = 128.0;
const RESET_H: f32 = 24.0;

const SIGNOUT_W: f32 = 104.0;
const SIGNOUT_H: f32 = 30.0;

const DONE_W: f32 = 96.0;
const DONE_H: f32 = 34.0;

const MOD_ALT: u32 = 0x0001;
const MOD_CONTROL: u32 = 0x0002;
const MOD_SHIFT: u32 = 0x0004;
const MOD_WIN: u32 = 0x0008;

const RELEASES_URL: &str = "https://github.com/KillShotNo1/YTMUSIC/releases/latest";

//====================================================================
// Geometry and hit testing
//====================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Hit {
    None,
    Close,
    ToggleAutoContinue,
    ToggleStartWithWindows,
    ToggleAutoUpdate,
    CheckUpdate,
    UpdateLink,
    HotkeyRow(usize),
    ResetHotkeys,
    SignOut,
    Done,
}

fn inside(x: f32, y: f32, rx: f32, ry: f32, rw: f32, rh: f32) -> bool {
    x >= rx && x < rx + rw && y >= ry && y < ry + rh
}

fn hit_test(x: f32, y: f32) -> Hit {
    if inside(x, y, WIN_W - CLOSE_W, 0.0, CLOSE_W, TITLE_H) {
        return Hit::Close;
    }
    if y < TITLE_H {
        return Hit::None;
    }
    if inside(x, y, PAD, CARD1_Y, CARD_W, CARD1_H) {
        return Hit::ToggleAutoContinue;
    }
    if inside(x, y, PAD, CARD_START_Y, CARD_W, CARD_START_H) {
        return Hit::ToggleStartWithWindows;
    }
    if inside(x, y, PAD, CARD2_Y + 38.0, CARD_W, 46.0) {
        return Hit::ToggleAutoUpdate;
    }
    if inside(x, y, PAD + INNER, CHECK_Y, CHECK_W, CHECK_H) {
        return Hit::CheckUpdate;
    }
    let link_x = PAD + INNER + CHECK_W + 10.0;
    let link_w = CARD_W - INNER - CHECK_W - 10.0 - INNER;
    if inside(x, y, link_x, CHECK_Y, link_w, CHECK_H) {
        return Hit::UpdateLink;
    }
    if inside(
        x,
        y,
        WIN_W - PAD - INNER - RESET_W,
        CARD3_Y + 8.0,
        RESET_W,
        RESET_H,
    ) {
        return Hit::ResetHotkeys;
    }
    for index in 0..4 {
        let row_y = HOTKEY_Y0 + HOTKEY_ROW_H * index as f32;
        if inside(x, y, PILL_X, row_y + 3.0, PILL_W, PILL_H) {
            return Hit::HotkeyRow(index);
        }
    }
    if inside(
        x,
        y,
        WIN_W - PAD - INNER - SIGNOUT_W,
        CARD4_Y + (CARD4_H - SIGNOUT_H) / 2.0,
        SIGNOUT_W,
        SIGNOUT_H,
    ) {
        return Hit::SignOut;
    }
    if inside(x, y, WIN_W - PAD - DONE_W, FOOTER_Y, DONE_W, DONE_H) {
        return Hit::Done;
    }
    Hit::None
}

//====================================================================
// Palette
//====================================================================

/// GDI+ colors are `0xAARRGGBB`.
const fn argb(r: u8, g: u8, b: u8) -> u32 {
    0xFF00_0000 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

const fn gdi_color(color: u32) -> u32 {
    ((color & 0xFF) << 16) | (color & 0xFF00) | ((color >> 16) & 0xFF)
}

struct Palette {
    bg: u32,
    card: u32,
    card_border: u32,
    text: u32,
    muted: u32,
    accent: u32,
    accent_hover: u32,
    on_accent: u32,
    toggle_off: u32,
    toggle_off_hover: u32,
    knob: u32,
    pill: u32,
    pill_hover: u32,
    pill_border: u32,
    button: u32,
    button_hover: u32,
    button_border: u32,
    close_hover: u32,
    divider: u32,
    danger_bg: u32,
    danger_hover: u32,
    danger_border: u32,
    danger_text: u32,
    warning: u32,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            bg: argb(18, 18, 18),
            card: argb(31, 31, 31),
            card_border: argb(48, 48, 48),
            text: argb(245, 245, 245),
            muted: argb(165, 165, 165),
            accent: argb(255, 71, 63),
            accent_hover: argb(255, 96, 88),
            on_accent: argb(255, 255, 255),
            toggle_off: argb(72, 72, 72),
            toggle_off_hover: argb(90, 90, 90),
            knob: argb(255, 255, 255),
            pill: argb(42, 42, 42),
            pill_hover: argb(52, 52, 52),
            pill_border: argb(68, 68, 68),
            button: argb(45, 45, 45),
            button_hover: argb(58, 58, 58),
            button_border: argb(72, 72, 72),
            close_hover: argb(232, 17, 35),
            divider: argb(48, 48, 48),
            danger_bg: argb(47, 27, 27),
            danger_hover: argb(62, 33, 33),
            danger_border: argb(98, 49, 49),
            danger_text: argb(255, 138, 128),
            warning: argb(255, 138, 128),
        }
    } else {
        Palette {
            bg: argb(243, 243, 243),
            card: argb(255, 255, 255),
            card_border: argb(224, 224, 224),
            text: argb(17, 17, 17),
            muted: argb(95, 95, 95),
            accent: argb(218, 36, 36),
            accent_hover: argb(190, 28, 28),
            on_accent: argb(255, 255, 255),
            toggle_off: argb(190, 190, 190),
            toggle_off_hover: argb(168, 168, 168),
            knob: argb(255, 255, 255),
            pill: argb(247, 247, 247),
            pill_hover: argb(237, 237, 237),
            pill_border: argb(214, 214, 214),
            button: argb(255, 255, 255),
            button_hover: argb(242, 242, 242),
            button_border: argb(206, 206, 206),
            close_hover: argb(232, 17, 35),
            divider: argb(234, 234, 234),
            danger_bg: argb(255, 244, 244),
            danger_hover: argb(253, 232, 232),
            danger_border: argb(240, 196, 196),
            danger_text: argb(198, 40, 40),
            warning: argb(198, 40, 40),
        }
    }
}

//====================================================================
// State
//====================================================================

enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(String),
    Failed,
}

struct SettingsState {
    hwnd: HWND,
    scale: f32,
    dark: bool,
    hover: Hit,
    pressed: Hit,
    tracking: bool,
    capturing: Option<usize>,
    update: UpdateState,
}

impl SettingsState {
    fn t(&self, tr: &'static str, en: &'static str) -> &'static str {
        config::localize(tr, en)
    }
}

static SETTINGS_HWND: AtomicIsize = AtomicIsize::new(0);
static CLASS_REGISTERED: AtomicBool = AtomicBool::new(false);
static GDIPLUS_TOKEN: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
static UPDATE_RESULT: Mutex<Option<Result<Option<update::Version>, String>>> = Mutex::new(None);

fn ensure_gdiplus() {
    let _ = GDIPLUS_TOKEN.get_or_init(|| {
        let mut input: GdiplusStartupInput = unsafe { zeroed() };
        input.GdiplusVersion = 1;
        let mut token = 0usize;
        let status = unsafe { GdiplusStartup(&mut token, &input, null_mut()) };
        if status == 0 { token } else { 0 }
    });
}

fn invalidate(hwnd: HWND) {
    if !hwnd.is_null() {
        unsafe { InvalidateRect(hwnd, null(), 0) };
    }
}

//====================================================================
// Public API
//====================================================================

/// Show the settings window, or bring the open one to the front.
pub fn open() {
    ensure_gdiplus();
    let existing = SETTINGS_HWND.load(Ordering::SeqCst) as HWND;
    if !existing.is_null() {
        unsafe {
            ShowWindow(existing, SW_SHOW);
            SetForegroundWindow(existing);
            SetFocus(existing);
        }
        return;
    }

    let owner = shell::hwnd();
    let module = unsafe { GetModuleHandleW(null()) };
    let class_name = wide(CLASS_NAME);

    if !CLASS_REGISTERED.swap(true, Ordering::SeqCst) {
        let icon = app_icon(16);
        let mut wc: WNDCLASSEXW = unsafe { zeroed() };
        wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
        wc.style = 0;
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = module;
        wc.hIcon = icon;
        wc.hIconSm = icon;
        wc.hCursor = unsafe { LoadCursorW(null_mut(), IDC_ARROW) };
        wc.hbrBackground = null_mut();
        wc.lpszMenuName = null();
        wc.lpszClassName = class_name.as_ptr();
        unsafe { RegisterClassExW(&wc) };
    }

    let dpi = if !owner.is_null() {
        unsafe { GetDpiForWindow(owner) }
    } else {
        unsafe { GetDpiForSystem() }
    }
    .max(96);
    let scale = dpi as f32 / 96.0;
    let width = (WIN_W * scale).round() as i32;
    let height = (WIN_H * scale).round() as i32;

    // Center over the main window, clamped to the monitor's work area.
    let work = util::work_area(owner);
    let (mut cx, mut cy) = (
        work.left + (work.right - work.left) / 2,
        work.top + (work.bottom - work.top) / 2,
    );
    if !owner.is_null() {
        let mut rc: RECT = unsafe { zeroed() };
        if unsafe { GetWindowRect(owner, &mut rc) } != 0 {
            cx = (rc.left + rc.right) / 2;
            cy = (rc.top + rc.bottom) / 2;
        }
    }
    let x = (cx - width / 2).clamp(work.left, (work.right - width).max(work.left));
    let y = (cy - height / 2).clamp(work.top, (work.bottom - height).max(work.top));

    let title = wide(config::localize("YTMusic Ayarlar", "YTMusic Settings"));

    let style = WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_CLIPCHILDREN;
    let window = unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            style,
            x,
            y,
            width,
            height,
            owner,
            null_mut(),
            module,
            null_mut(),
        )
    };
    if window.is_null() {
        return;
    }

    let state = Box::new(SettingsState {
        hwnd: window,
        scale,
        dark: !util::apps_use_light_theme(),
        hover: Hit::None,
        pressed: Hit::None,
        tracking: false,
        capturing: None,
        update: UpdateState::Idle,
    });
    SETTINGS_HWND.store(window as isize, Ordering::SeqCst);
    unsafe {
        SetWindowLongPtrW(window, GWLP_USERDATA, Box::into_raw(state) as isize);

        // Claim the whole window rectangle as client area (no system frame).
        SetWindowPos(
            window,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );

        let round = DWMWCP_ROUND;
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

        let icon = app_icon(0);
        if !icon.is_null() {
            SendMessageW(window, WM_SETICON, ICON_BIG as WPARAM, icon as isize);
            SendMessageW(window, WM_SETICON, ICON_SMALL as WPARAM, icon as isize);
        }

        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        SetFocus(window);
    }
}

/// Close the settings window if it is open (used when hiding to the tray).
pub fn close() {
    let window = SETTINGS_HWND.load(Ordering::SeqCst) as HWND;
    if !window.is_null() {
        unsafe { PostMessageW(window, WM_APP_CLOSE, 0, 0) };
    }
}

/// True while the settings window exists (used by single-instance wake-up helpers).
pub fn is_open() -> bool {
    let window = SETTINGS_HWND.load(Ordering::SeqCst) as HWND;
    !window.is_null() && unsafe { IsWindowVisible(window) } != 0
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
    let ptr = GetWindowLongPtrW(window, GWLP_USERDATA) as *mut SettingsState;
    if msg == WM_NCDESTROY {
        SetWindowLongPtrW(window, GWLP_USERDATA, 0);
        if !ptr.is_null() {
            drop(Box::from_raw(ptr));
        }
        return DefWindowProcW(window, msg, wparam, lparam);
    }
    if ptr.is_null() {
        return DefWindowProcW(window, msg, wparam, lparam);
    }
    let state = &mut *ptr;

    match msg {
        WM_NCCALCSIZE => 0,
        WM_NCACTIVATE => 1,
        WM_NCPAINT => 0,
        WM_GETMINMAXINFO => {
            // Fixed-size window: block resizing from the system menu as well.
            let info = &mut *(lparam as *mut MINMAXINFO);
            let w = (WIN_W * state.scale).round() as i32;
            let h = (WIN_H * state.scale).round() as i32;
            info.ptMinTrackSize.x = w;
            info.ptMinTrackSize.y = h;
            info.ptMaxTrackSize.x = w;
            info.ptMaxTrackSize.y = h;
            0
        }
        WM_DPICHANGED => {
            let dpi = (wparam & 0xffff) as u32;
            if dpi >= 96 {
                state.scale = dpi as f32 / 96.0;
            }
            let suggested = &*(lparam as *const RECT);
            let w = (WIN_W * state.scale).round() as i32;
            let h = (WIN_H * state.scale).round() as i32;
            SetWindowPos(
                window,
                null_mut(),
                suggested.left,
                suggested.top,
                w,
                h,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            invalidate(window);
            0
        }
        WM_NCHITTEST => {
            let mut point = screen_point(lparam);
            ScreenToClient(window, &mut point);
            let lx = point.x as f32 / state.scale;
            let ly = point.y as f32 / state.scale;
            if ly < TITLE_H && hit_test(lx, ly) != Hit::Close {
                HTCAPTION as LRESULT
            } else {
                HTCLIENT as LRESULT
            }
        }
        WM_ERASEBKGND => 1,
        WM_PAINT => {
            paint(window, state);
            0
        }
        WM_MOUSEMOVE => {
            let (lx, ly) = local_point(lparam, state.scale);
            let hit = active_hit(state, lx, ly);
            if state.hover != hit {
                state.hover = hit;
                invalidate(window);
            }
            if !state.tracking {
                state.tracking = true;
                let mut track: TRACKMOUSEEVENT = zeroed();
                track.cbSize = size_of::<TRACKMOUSEEVENT>() as u32;
                track.dwFlags = TME_LEAVE;
                track.hwndTrack = window;
                TrackMouseEvent(&mut track);
            }
            0
        }
        WM_MOUSELEAVE => {
            state.tracking = false;
            if state.hover != Hit::None {
                state.hover = Hit::None;
                invalidate(window);
            }
            0
        }
        WM_LBUTTONDOWN => {
            let (lx, ly) = local_point(lparam, state.scale);
            let hit = active_hit(state, lx, ly);
            state.pressed = hit;
            state.hover = hit;
            if hit != Hit::None {
                SetCapture(window);
                SetFocus(window);
            }
            invalidate(window);
            0
        }
        WM_LBUTTONUP => {
            let (lx, ly) = local_point(lparam, state.scale);
            let pressed = std::mem::replace(&mut state.pressed, Hit::None);
            if pressed != Hit::None {
                ReleaseCapture();
                let released = active_hit(state, lx, ly);
                if released == pressed {
                    match pressed {
                        Hit::Close | Hit::Done => {
                            DestroyWindow(window);
                            return 0;
                        }
                        Hit::SignOut => {
                            shell::sign_out();
                            DestroyWindow(window);
                            return 0;
                        }
                        other => activate(state, other),
                    }
                }
            }
            invalidate(window);
            0
        }
        WM_CAPTURECHANGED => {
            state.pressed = Hit::None;
            invalidate(window);
            0
        }
        WM_SETCURSOR => {
            if (lparam & 0xffff) as u32 == HTCLIENT {
                let cursor = if state.hover != Hit::None {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(null_mut(), cursor));
                1
            } else {
                DefWindowProcW(window, msg, wparam, lparam)
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as u32;
            if state.capturing.is_some() {
                handle_capture(state, vk);
                invalidate(window);
                0
            } else if vk == VK_ESCAPE as u32 {
                DestroyWindow(window);
                0
            } else {
                DefWindowProcW(window, msg, wparam, lparam)
            }
        }
        WM_APP_UPDATE => {
            let result = UPDATE_RESULT.lock().ok().and_then(|mut slot| slot.take());
            if let Some(result) = result {
                state.update = match result {
                    Ok(Some(version)) => UpdateState::Available(version.to_string()),
                    Ok(None) => UpdateState::UpToDate,
                    Err(_) => UpdateState::Failed,
                };
                invalidate(window);
            }
            0
        }
        WM_SYSCOMMAND => {
            if (wparam & 0xfff0) == SC_CLOSE as usize {
                DestroyWindow(window);
                0
            } else {
                DefWindowProcW(window, msg, wparam, lparam)
            }
        }
        WM_APP_CLOSE => {
            DestroyWindow(window);
            0
        }
        // An external close request (Task Manager "End task", taskkill) must end
        // the whole app, not just this window.
        WM_CLOSE => {
            shell::request_exit();
            0
        }
        WM_DESTROY => {
            // Closing the window while a hotkey field is capturing must put
            // the global hotkeys back.
            resume_hotkeys();
            SETTINGS_HWND.store(0, Ordering::SeqCst);
            0
        }
        _ => DefWindowProcW(window, msg, wparam, lparam),
    }
}

fn local_point(lparam: LPARAM, scale: f32) -> (f32, f32) {
    let x = (lparam & 0xffff) as i16 as f32;
    let y = ((lparam >> 16) & 0xffff) as i16 as f32;
    (x / scale, y / scale)
}

fn screen_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam & 0xffff) as i16 as i32,
        y: ((lparam >> 16) & 0xffff) as i16 as i32,
    }
}

/// Hit under the pointer, ignoring the update link unless a new version is offered.
fn active_hit(state: &SettingsState, lx: f32, ly: f32) -> Hit {
    let hit = hit_test(lx, ly);
    if hit == Hit::UpdateLink && !matches!(state.update, UpdateState::Available(_)) {
        Hit::None
    } else {
        hit
    }
}

fn activate(state: &mut SettingsState, hit: Hit) {
    match hit {
        Hit::ToggleAutoContinue => {
            let next = state::with_state_ref(|s| !s.config.auto_continue);
            shell::set_auto_continue(next);
        }
        Hit::ToggleStartWithWindows => {
            let enabled = state::with_state(|s| {
                s.config.start_with_windows = !s.config.start_with_windows;
                let _ = settings::save_app_config(&s.config);
                s.config.start_with_windows
            });
            util::set_autorun(enabled);
        }
        Hit::ToggleAutoUpdate => {
            state::with_state(|s| {
                s.config.auto_update = !s.config.auto_update;
                let _ = settings::save_app_config(&s.config);
            });
        }
        Hit::CheckUpdate => start_update_check(state.hwnd),
        Hit::UpdateLink => {
            if matches!(state.update, UpdateState::Available(_)) {
                util::shell_open(RELEASES_URL);
            }
        }
        Hit::HotkeyRow(index) => {
            if state.capturing == Some(index) {
                state.capturing = None;
                resume_hotkeys();
            } else {
                // Release registered global hotkeys while recording a new one;
                // otherwise pressing an already registered combo (for example
                // Alt+M) would trigger the old action instead of being captured.
                state.capturing = Some(index);
                suspend_hotkeys();
            }
        }
        Hit::ResetHotkeys => {
            state.capturing = None;
            reset_hotkeys();
        }
        _ => {}
    }
    invalidate(state.hwnd);
}

//====================================================================
// Update check and hotkeys
//====================================================================

fn start_update_check(hwnd: HWND) {
    let already = SETTINGS_HWND.load(Ordering::SeqCst) as HWND;
    if already.is_null() {
        return;
    }
    if let Ok(mut slot) = UPDATE_RESULT.lock() {
        *slot = None;
    }
    let target = hwnd as isize;
    std::thread::spawn(move || {
        let result = update::check_now();
        if let Ok(mut slot) = UPDATE_RESULT.lock() {
            *slot = Some(result);
        }
        unsafe { PostMessageW(target as HWND, WM_APP_UPDATE, 0, 0) };
    });
}

fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

fn handle_capture(state: &mut SettingsState, vk: u32) {
    let Some(index) = state.capturing else {
        return;
    };
    if is_modifier_vk(vk) {
        return;
    }
    // Esc (and Backspace/Delete) removes the shortcut instead of keeping it.
    if vk == VK_ESCAPE as u32 || vk == VK_BACK as u32 || vk == VK_DELETE as u32 {
        set_hotkey(index, 0, 0);
        state.capturing = None;
        return;
    }

    let mut mods = 0u32;
    unsafe {
        if GetKeyState(VK_CONTROL as i32) < 0 {
            mods |= MOD_CONTROL;
        }
        if GetKeyState(VK_MENU as i32) < 0 {
            mods |= MOD_ALT;
        }
        if GetKeyState(VK_SHIFT as i32) < 0 {
            mods |= MOD_SHIFT;
        }
        if GetKeyState(VK_LWIN as i32) < 0 || GetKeyState(VK_RWIN as i32) < 0 {
            mods |= MOD_WIN;
        }
    }

    // Keep Alt+F4 free: it must always close the app.
    if vk == VK_F4 as u32 && (mods & MOD_ALT) != 0 {
        return;
    }

    let key = vk & 0xff;

    // Like the old settings window, require a modifier so a plain letter
    // hotkey cannot steal typing from the player. Function keys work alone.
    let is_function_key = (0x70..=0x87).contains(&vk);
    if mods == 0 && !is_function_key {
        return;
    }

    set_hotkey(index, mods, key);
    state.capturing = None;
}

fn hotkey_of(config: &HotkeyConfig, index: usize) -> (u32, u32) {
    match index {
        0 => (config.play_pause_mod, config.play_pause_vk),
        1 => (config.next_mod, config.next_vk),
        2 => (config.prev_mod, config.prev_vk),
        _ => (config.mute_mod, config.mute_vk),
    }
}

fn set_hotkey_field(config: &mut HotkeyConfig, index: usize, modifiers: u32, key: u32) {
    match index {
        0 => {
            config.play_pause_mod = modifiers;
            config.play_pause_vk = key;
        }
        1 => {
            config.next_mod = modifiers;
            config.next_vk = key;
        }
        2 => {
            config.prev_mod = modifiers;
            config.prev_vk = key;
        }
        _ => {
            config.mute_mod = modifiers;
            config.mute_vk = key;
        }
    }
}

fn apply_hotkeys(config: &HotkeyConfig) {
    let shell_window = shell::hwnd();
    if !shell_window.is_null() {
        hotkeys::register(shell_window, config);
    }
}

/// Temporarily release the global hotkeys while a hotkey field records a new combo.
fn suspend_hotkeys() {
    let shell_window = shell::hwnd();
    if !shell_window.is_null() {
        hotkeys::unregister(shell_window);
    }
}

/// Re-register the saved global hotkeys (idempotent).
fn resume_hotkeys() {
    let shell_window = shell::hwnd();
    if !shell_window.is_null() {
        let config = state::with_state_ref(|s| s.hotkeys);
        hotkeys::register(shell_window, &config);
    }
}

fn set_hotkey(index: usize, modifiers: u32, key: u32) {
    let config = state::with_state(|s| {
        set_hotkey_field(&mut s.hotkeys, index, modifiers, key);
        let _ = settings::save_hotkeys(&s.hotkeys);
        s.hotkeys
    });
    apply_hotkeys(&config);
}

fn reset_hotkeys() {
    let config = HotkeyConfig::default();
    state::with_state(|s| {
        s.hotkeys = config;
        let _ = settings::save_hotkeys(&s.hotkeys);
    });
    apply_hotkeys(&config);
}

fn key_name(vk: u32) -> String {
    if vk == 0 {
        return String::new();
    }
    unsafe {
        let scan = MapVirtualKeyW(vk, MAPVK_VK_TO_VSC);
        if scan != 0 {
            let mut lparam = ((scan & 0xff) << 16) | 1;
            if matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x90) {
                lparam |= 1 << 24;
            }
            let mut buffer = [0u16; 64];
            let len = GetKeyNameTextW(lparam as i32, buffer.as_mut_ptr(), buffer.len() as i32);
            if len > 0 {
                let name = String::from_utf16_lossy(&buffer[..len as usize]);
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    return if trimmed.chars().count() == 1 {
                        trimmed.to_uppercase()
                    } else {
                        trimmed.to_string()
                    };
                }
            }
        }
    }
    format!("0x{vk:02X}")
}

fn hotkey_text(config: &HotkeyConfig, index: usize) -> String {
    let (mods, key) = hotkey_of(config, index);
    if key == 0 {
        return crate::locale::localize("Kapalı", "Off").to_string();
    }
    let mut parts: Vec<String> = Vec::new();
    if mods & MOD_CONTROL != 0 {
        parts.push("Ctrl".to_string());
    }
    if mods & MOD_ALT != 0 {
        parts.push("Alt".to_string());
    }
    if mods & MOD_SHIFT != 0 {
        parts.push("Shift".to_string());
    }
    if mods & MOD_WIN != 0 {
        parts.push("Win".to_string());
    }
    parts.push(key_name(key));
    parts.join(" + ")
}

//====================================================================
// Painting
//====================================================================

struct Canvas {
    graphics: *mut GpGraphics,
    scale: f32,
}

impl Canvas {
    fn new(hdc: HDC, scale: f32) -> Option<Self> {
        let mut graphics: *mut GpGraphics = null_mut();
        unsafe {
            if GdipCreateFromHDC(hdc, &mut graphics) != 0 || graphics.is_null() {
                return None;
            }
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHighQuality);
        }
        Some(Self { graphics, scale })
    }

    fn fill_round(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32) {
        let s = self.scale;
        let path = rounded_path(x * s, y * s, w * s, h * s, radius * s);
        if path.is_null() {
            return;
        }
        let mut brush: *mut GpSolidFill = null_mut();
        unsafe {
            if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.graphics, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    fn stroke_round(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32, width: f32) {
        let s = self.scale;
        let path = rounded_path(x * s, y * s, w * s, h * s, radius * s);
        if path.is_null() {
            return;
        }
        let mut pen: *mut GpPen = null_mut();
        unsafe {
            if GdipCreatePen1(color, width * s, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipSetPenLineJoin(pen, LineJoinRound);
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
            GdipDeletePath(path);
        }
    }

    fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let s = self.scale;
        let mut brush: *mut GpSolidFill = null_mut();
        unsafe {
            if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                GdipFillRectangle(
                    self.graphics,
                    brush as *mut GpBrush,
                    x * s,
                    y * s,
                    w * s,
                    h * s,
                );
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    fn fill_ellipse(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        let s = self.scale;
        let mut brush: *mut GpSolidFill = null_mut();
        unsafe {
            if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                GdipFillEllipse(
                    self.graphics,
                    brush as *mut GpBrush,
                    x * s,
                    y * s,
                    w * s,
                    h * s,
                );
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        let s = self.scale;
        let mut pen: *mut GpPen = null_mut();
        unsafe {
            if GdipCreatePen1(color, width * s, UnitPixel, &mut pen) == 0 && !pen.is_null() {
                GdipDrawLine(self.graphics, pen, x1 * s, y1 * s, x2 * s, y2 * s);
                GdipDeletePen(pen);
            }
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipFlush(self.graphics, FlushIntentionSync);
            GdipDeleteGraphics(self.graphics);
        }
    }
}

fn rounded_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    if unsafe { GdipCreatePath(FillModeWinding, &mut path) } != 0 || path.is_null() {
        return null_mut();
    }
    let d = (radius * 2.0).min(w).min(h).max(0.0);
    unsafe {
        GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
        GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
        GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
        GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

fn paint(window: HWND, state: &SettingsState) {
    let mut ps: PAINTSTRUCT = unsafe { zeroed() };
    let hdc = unsafe { BeginPaint(window, &mut ps) };
    if hdc.is_null() {
        return;
    }
    let mut rc: RECT = unsafe { zeroed() };
    unsafe { GetClientRect(window, &mut rc) };
    let (w, h) = (rc.right.max(1), rc.bottom.max(1));

    let mem = unsafe { CreateCompatibleDC(hdc) };
    let bmp = if mem.is_null() {
        null_mut()
    } else {
        unsafe { CreateCompatibleBitmap(hdc, w, h) }
    };

    if !mem.is_null() && !bmp.is_null() {
        let old = unsafe { SelectObject(mem, bmp) };
        paint_content(mem, state);
        unsafe {
            BitBlt(hdc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
    } else {
        if !bmp.is_null() {
            unsafe { DeleteObject(bmp) };
        }
        if !mem.is_null() {
            unsafe { DeleteDC(mem) };
        }
        paint_content(hdc, state);
    }

    unsafe { EndPaint(window, &ps) };
}

fn paint_content(hdc: HDC, state: &SettingsState) {
    let pal = palette(state.dark);
    let s = state.scale;
    let t = |tr: &'static str, en: &'static str| state.t(tr, en);

    let auto_continue = state::with_state_ref(|s| s.config.auto_continue);
    let start_with_windows = state::with_state_ref(|s| s.config.start_with_windows);
    let auto_update = state::with_state_ref(|s| s.config.auto_update);
    let hotkeys_config = state::with_state_ref(|s| s.hotkeys);
    let pending = state::with_state_ref(|s| s.pending_update);

    // ---- shapes + text drawn together per section (shapes flushed before GDI text) ----
    if let Some(canvas) = Canvas::new(hdc, s) {
        // Background and title bar.
        canvas.fill_rect(0.0, 0.0, WIN_W, WIN_H, pal.bg);
        if state.hover == Hit::Close || state.pressed == Hit::Close {
            canvas.fill_rect(WIN_W - CLOSE_W, 0.0, CLOSE_W, TITLE_H, pal.close_hover);
        }
        canvas.line(PAD, TITLE_H, WIN_W - PAD, TITLE_H, pal.divider, 1.0);

        // Card 1: playback / auto-continue.
        card(&canvas, &pal, CARD1_Y, CARD1_H);
        toggle(&canvas, &pal, TOGGLE_X, CARD1_Y + (CARD1_H - TOGGLE_H) / 2.0, auto_continue, state.hover == Hit::ToggleAutoContinue);

        // Card 1b: Windows sign-in startup.
        card(&canvas, &pal, CARD_START_Y, CARD_START_H);
        toggle(&canvas, &pal, TOGGLE_X, CARD_START_Y + (CARD_START_H - TOGGLE_H) / 2.0, start_with_windows, state.hover == Hit::ToggleStartWithWindows);

        // Card 2: updates.
        card(&canvas, &pal, CARD2_Y, CARD2_H);
        toggle(&canvas, &pal, TOGGLE_X, CARD2_Y + 38.0 + 11.0, auto_update, state.hover == Hit::ToggleAutoUpdate);
        canvas.line(
            PAD + INNER,
            CARD2_Y + 92.0,
            WIN_W - PAD - INNER,
            CARD2_Y + 92.0,
            pal.divider,
            1.0,
        );
        secondary_button(
            &canvas,
            &pal,
            PAD + INNER,
            CHECK_Y,
            CHECK_W,
            CHECK_H,
            matches!(state.hover, Hit::CheckUpdate) || state.pressed == Hit::CheckUpdate,
            8.0,
        );

        // Card 3: hotkeys.
        card(&canvas, &pal, CARD3_Y, CARD3_H);
        if matches!(state.hover, Hit::ResetHotkeys) || state.pressed == Hit::ResetHotkeys {
            canvas.fill_round(
                WIN_W - PAD - INNER - RESET_W,
                CARD3_Y + 8.0,
                RESET_W,
                RESET_H,
                6.0,
                pal.pill_hover,
            );
        }
        for index in 0..4 {
            let row_y = HOTKEY_Y0 + HOTKEY_ROW_H * index as f32;
            let hovered = state.hover == Hit::HotkeyRow(index);
            let capturing = state.capturing == Some(index);
            canvas.fill_round(
                PILL_X,
                row_y + 3.0,
                PILL_W,
                PILL_H,
                8.0,
                if hovered { pal.pill_hover } else { pal.pill },
            );
            canvas.stroke_round(
                PILL_X,
                row_y + 3.0,
                PILL_W,
                PILL_H,
                8.0,
                if capturing { pal.accent } else { pal.pill_border },
                if capturing { 1.6 } else { 1.0 },
            );
        }

        // Card 4: account.
        card(&canvas, &pal, CARD4_Y, CARD4_H);
        let signout_hover =
            state.hover == Hit::SignOut || state.pressed == Hit::SignOut;
        let sx = WIN_W - PAD - INNER - SIGNOUT_W;
        let sy = CARD4_Y + (CARD4_H - SIGNOUT_H) / 2.0;
        canvas.fill_round(
            sx,
            sy,
            SIGNOUT_W,
            SIGNOUT_H,
            8.0,
            if signout_hover { pal.danger_hover } else { pal.danger_bg },
        );
        canvas.stroke_round(sx, sy, SIGNOUT_W, SIGNOUT_H, 8.0, pal.danger_border, 1.0);

        // Footer primary button.
        let done_hover = state.hover == Hit::Done || state.pressed == Hit::Done;
        canvas.fill_round(
            WIN_W - PAD - DONE_W,
            FOOTER_Y,
            DONE_W,
            DONE_H,
            8.0,
            if done_hover { pal.accent_hover } else { pal.accent },
        );

        // App icon in the title bar.
        draw_icon(hdc, 14.0, 10.0, 16.0, s);
    }

    // ---- text ----
    let title = t("YTMusic  /  Ayarlar", "YTMusic  /  Settings");
    draw_text(hdc, s, 38.0, 0.0, 360.0, TITLE_H, title, pal.muted, 12.5, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    let close_color = if state.hover == Hit::Close || state.pressed == Hit::Close {
        argb(255, 255, 255)
    } else {
        pal.muted
    };
    draw_text(
        hdc,
        s,
        WIN_W - CLOSE_W,
        0.0,
        CLOSE_W,
        TITLE_H,
        "\u{E8BB}",
        close_color,
        10.0,
        FW_NORMAL,
        "Segoe MDL2 Assets",
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );

    // Header.
    draw_text(hdc, s, PAD, HEAD_Y, WIN_W - 2.0 * PAD, 34.0, t("Ayarlar", "Settings"), pal.text, 24.0, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, PAD, SUB_Y, WIN_W - 2.0 * PAD, 18.0, t("Uygulama tercihlerini yönetin.", "Manage the desktop app preferences."), pal.muted, 12.5, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    // Card 1 text.
    let inner_x = PAD + INNER;
    let inner_w = CARD_W - 2.0 * INNER;
    let text_w = inner_w - TOGGLE_W - 16.0;
    draw_text(hdc, s, inner_x, CARD1_Y + 12.0, text_w, 20.0, t("Liste bitince devam et", "Continue when the list ends"), pal.text, 14.5, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, inner_x, CARD1_Y + 34.0, text_w, 20.0, t("Çalma listesi bittiğinde ana sayfadaki başka bir listeyle devam eder.", "Starts another playlist from the home page when the current list ends."), pal.muted, 12.0, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    // Card 1b text.
    draw_text(hdc, s, inner_x, CARD_START_Y + 12.0, text_w, 20.0, t("Windows ile başlat", "Start with Windows"), pal.text, 14.5, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, inner_x, CARD_START_Y + 34.0, text_w, 20.0, t("Windows oturum açtığında YTMusic otomatik başlar.", "Launches YTMusic automatically when you sign in to Windows."), pal.muted, 12.0, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    // Card 2 text.
    draw_text(hdc, s, inner_x, CARD2_Y + 11.0, inner_w, 18.0, t("Güncellemeler", "Updates"), pal.muted, 12.5, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, inner_x, CARD2_Y + 38.0 + 5.0, text_w, 20.0, t("Otomatik güncelle", "Automatic updates"), pal.text, 14.0, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, inner_x, CARD2_Y + 38.0 + 24.0, text_w, 17.0, t("Yeni sürüm çıktığında arka planda indirilir.", "Downloads new versions in the background."), pal.muted, 12.0, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    draw_text(hdc, s, inner_x, CHECK_Y, CHECK_W, CHECK_H, t("Güncellemeleri denetle", "Check for updates"), pal.text, 12.5, FW_SEMIBOLD, "Segoe UI", DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    // Update status text (right of the button).
    let status_x = inner_x + CHECK_W + 14.0;
    let status_w = WIN_W - PAD - INNER - status_x;
    let (status_text, status_color): (String, u32) = match &state.update {
        UpdateState::Checking => (t("Denetleniyor...", "Checking...").to_string(), pal.muted),
        UpdateState::UpToDate => (t("Güncel sürümü kullanıyorsunuz.", "You are up to date.").to_string(), pal.muted),
        UpdateState::Available(version) => {
            let version = version.to_string();
            (
                config::format_localized(
                    "Yeni sürüm: {} — indir",
                    "New version: {} — download",
                    &[version.as_str()],
                ),
                pal.accent,
            )
        }
        UpdateState::Failed => (t("Denetlenemedi. Bağlantınızı kontrol edin.", "Check failed. Check your connection.").to_string(), pal.warning),
        UpdateState::Idle => {
            if let Some(version) = pending {
                let version = version.to_string();
                (
                    config::format_localized(
                        "Sürüm {} indirildi; yeniden başlatınca kurulur.",
                        "Version {} is ready and installs on restart.",
                        &[version.as_str()],
                    ),
                    pal.muted,
                )
            } else {
                (
                    config::format_localized("Sürüm {}", "Version {}", &[config::VERSION]),
                    pal.muted,
                )
            }
        }
    };
    let link_active = matches!(state.update, UpdateState::Available(_));
    let status_color = if link_active && (state.hover == Hit::UpdateLink || state.pressed == Hit::UpdateLink) {
        pal.accent_hover
    } else {
        status_color
    };
    draw_text(hdc, s, status_x, CHECK_Y, status_w, CHECK_H, &status_text, status_color, 12.0, if link_active { FW_SEMIBOLD } else { FW_NORMAL }, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    // Card 3 text.
    draw_text(hdc, s, inner_x, CARD3_Y + 11.0, 300.0, 18.0, t("Klavye kısayolları", "Keyboard shortcuts"), pal.muted, 12.5, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, WIN_W - PAD - INNER - RESET_W, CARD3_Y + 8.0, RESET_W, RESET_H, t("Varsayılanlar", "Reset to defaults"), pal.accent, 12.0, FW_SEMIBOLD, "Segoe UI", DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    let labels: [(&'static str, &'static str); 4] = [
        ("Oynat / Duraklat", "Play / Pause"),
        ("Sonraki parça", "Next track"),
        ("Önceki parça", "Previous track"),
        ("Sesi aç / kapat", "Mute / unmute"),
    ];
    for index in 0..4 {
        let row_y = HOTKEY_Y0 + HOTKEY_ROW_H * index as f32;
        let label = config::localize(labels[index].0, labels[index].1);
        draw_text(hdc, s, inner_x, row_y, PILL_X - inner_x - 12.0, HOTKEY_ROW_H, label, pal.text, 13.0, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

        let (pill_text, pill_color) = if state.capturing == Some(index) {
            (t("Bir tuşa basın...", "Press a key...").to_string(), pal.accent)
        } else {
            let (_, key) = hotkey_of(&hotkeys_config, index);
            let color = if key == 0 { pal.muted } else { pal.text };
            (hotkey_text(&hotkeys_config, index), color)
        };
        draw_text(hdc, s, PILL_X + 6.0, row_y + 3.0, PILL_W - 12.0, PILL_H, &pill_text, pill_color, 12.0, FW_SEMIBOLD, "Segoe UI", DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
    }
    draw_text(hdc, s, inner_x, HOTKEY_Y0 + 128.0 + 4.0, inner_w, 16.0, t("Bir kısayola tıklayıp yeni tuş birleşimine basın. Kaldırmak için Esc.", "Click a shortcut and press a new key combination. Press Esc to remove it."), pal.muted, 11.5, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);

    // Card 4 text.
    let sx = WIN_W - PAD - INNER - SIGNOUT_W;
    let sy = CARD4_Y + (CARD4_H - SIGNOUT_H) / 2.0;
    draw_text(hdc, s, inner_x, CARD4_Y + 9.0, 400.0, 20.0, t("Hesaptan çıkış yap", "Sign out"), pal.text, 13.5, FW_SEMIBOLD, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, inner_x, CARD4_Y + 28.0, 400.0, 18.0, t("Bu cihazdaki Google hesabının oturumunu kapatır.", "Signs out of the Google account on this device."), pal.muted, 12.0, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX);
    draw_text(hdc, s, sx, sy, SIGNOUT_W, SIGNOUT_H, t("Çıkış yap", "Sign out"), pal.danger_text, 12.5, FW_SEMIBOLD, "Segoe UI", DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);

    // Footer.
    let note = config::format_localized(
        "YTMusic {} · Değişiklikler anında kaydedilir.",
        "YTMusic {} · Changes are saved instantly.",
        &[config::VERSION],
    );
    draw_text(hdc, s, PAD, FOOTER_Y + 9.0, 400.0, 18.0, &note, pal.muted, 11.5, FW_NORMAL, "Segoe UI", DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
    draw_text(hdc, s, WIN_W - PAD - DONE_W, FOOTER_Y, DONE_W, DONE_H, t("Kapat", "Close"), pal.on_accent, 13.0, FW_SEMIBOLD, "Segoe UI", DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
}

fn card(canvas: &Canvas, pal: &Palette, y: f32, h: f32) {
    canvas.fill_round(PAD, y, CARD_W, h, 12.0, pal.card);
    canvas.stroke_round(PAD, y, CARD_W, h, 12.0, pal.card_border, 1.0);
}

fn toggle(canvas: &Canvas, pal: &Palette, x: f32, y: f32, on: bool, hovered: bool) {
    let track = if on {
        if hovered { pal.accent_hover } else { pal.accent }
    } else if hovered {
        pal.toggle_off_hover
    } else {
        pal.toggle_off
    };
    canvas.fill_round(x, y, TOGGLE_W, TOGGLE_H, TOGGLE_H / 2.0, track);
    let knob = TOGGLE_H - 6.0;
    let knob_x = if on { x + TOGGLE_W - 3.0 - knob } else { x + 3.0 };
    canvas.fill_ellipse(knob_x, y + 3.0, knob, knob, pal.knob);
}

fn secondary_button(
    canvas: &Canvas,
    pal: &Palette,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    hovered: bool,
    radius: f32,
) {
    canvas.fill_round(
        x,
        y,
        w,
        h,
        radius,
        if hovered { pal.button_hover } else { pal.button },
    );
    canvas.stroke_round(x, y, w, h, radius, pal.button_border, 1.0);
}

fn draw_icon(hdc: HDC, x: f32, y: f32, size: f32, scale: f32) {
    let px = (size * scale).round() as i32;
    let icon = app_icon(px);
    if icon.is_null() {
        return;
    }
    unsafe {
        DrawIconEx(
            hdc,
            (x * scale).round() as i32,
            (y * scale).round() as i32,
            icon,
            px,
            px,
            0,
            null_mut(),
            DI_NORMAL,
        );
        DestroyIcon(icon);
    }
}

fn app_icon(size: i32) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
    unsafe {
        LoadImageW(
            GetModuleHandleW(null()),
            1 as *const u16,
            IMAGE_ICON,
            size,
            size,
            LR_DEFAULTCOLOR,
        ) as _
    }
}

//====================================================================
// Text helpers (GDI, cached fonts)
//====================================================================

static FONT_CACHE: Mutex<Vec<((i32, u32, u32, &'static str), isize)>> = Mutex::new(Vec::new());

fn cached_font(size: f32, weight: u32, face: &'static str, scale: f32) -> HFONT {
    let dpi = (scale * 96.0).round() as u32;
    let key = ((size * 10.0).round() as i32, weight, dpi, face);
    if let Ok(mut cache) = FONT_CACHE.lock() {
        if let Some((_, font)) = cache.iter().find(|(k, _)| *k == key) {
            return *font as HFONT;
        }
        let height = -((size * scale).round() as i32).max(1);
        let face_wide = wide(face);
        let font = unsafe {
            CreateFontW(
                height,
                0,
                0,
                0,
                weight as i32,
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
        return font;
    }
    null_mut()
}

#[allow(clippy::too_many_arguments)]
fn draw_text(
    hdc: HDC,
    scale: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    text: &str,
    color: u32,
    size: f32,
    weight: u32,
    face: &'static str,
    flags: u32,
) {
    if text.is_empty() {
        return;
    }
    let font = cached_font(size, weight, face, scale);
    if font.is_null() {
        return;
    }
    let mut rect = RECT {
        left: (x * scale).round() as i32,
        top: (y * scale).round() as i32,
        right: ((x + w) * scale).round() as i32,
        bottom: ((y + h) * scale).round() as i32,
    };
    let wide_text: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let old = SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, gdi_color(color));
        DrawTextW(
            hdc,
            wide_text.as_ptr(),
            wide_text.len() as i32,
            &mut rect,
            flags,
        );
        SelectObject(hdc, old);
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}
