//! Windows 11 style graphical installer and uninstaller.
//!
//! The window is painted with GDI+ shapes and GDI text. Installation itself
//! runs on a worker thread so the window stays responsive and the progress bar
//! can animate while the payload is extracted.

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::thread;

use anyhow::{anyhow, Result};
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_BORDER_COLOR, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateFontW, CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_END_ELLIPSIS,
    DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_TOP, DT_VCENTER, DT_WORDBREAK, DeleteDC,
    DeleteObject, DrawTextW, FF_DONTCARE, HBRUSH, HDC, HFONT, OUT_DEFAULT_PRECIS, RDW_ERASE,
    RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT, UpdateWindow,
};
use windows_sys::Win32::Graphics::GdiPlus::{
    FillModeWinding, FlushIntentionSync, GdipAddPathArc, GdipAddPathLine, GdipClosePathFigure,
    GdipCreateFromHDC, GdipCreatePath, GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush,
    GdipDeleteGraphics, GdipDeletePath, GdipDeletePen, GdipDisposeImage, GdipDrawImageRectI,
    GdipDrawLine, GdipDrawPath, GdipFillEllipse, GdipFillPath, GdipFillRectangle, GdipFlush,
    GdipLoadImageFromStream, GdipSetPenEndCap, GdipSetPenLineJoin, GdipSetPenStartCap,
    GdipSetPixelOffsetMode, GdipSetSmoothingMode, GdiplusShutdown, GdiplusStartup,
    GdiplusStartupInput, GpBrush, GpGraphics, GpImage, GpPath, GpPen,
    GpSolidFill, LineCapRound, LineJoinRound, PixelOffsetModeHighQuality, SmoothingModeAntiAlias,
    UnitPixel,
};
use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::Shell::SHCreateMemStream;
use windows_sys::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem,
    GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
    VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetWindowLongPtrW, HICON,
    HTCLIENT, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, KillTimer, LoadCursorW, MB_ICONERROR,
    MB_ICONWARNING, MB_OK, MSG, MessageBoxW, PostMessageW, PostQuitMessage, PrivateExtractIconsW,
    RegisterClassExW, SPI_GETWORKAREA,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW, SendMessageW,
    SetCursor, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW, ShowWindow,
    SystemParametersInfoW, TranslateMessage, WNDCLASSEXW, WM_APP,
    WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN,
    WM_KILLFOCUS, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETFOCUS, WM_SETCURSOR,
    WM_SETICON, WM_TIMER, WNDCLASS_STYLES, WS_CAPTION, WS_EX_APPWINDOW, WS_MINIMIZEBOX,
    WS_OVERLAPPED, WS_SYSMENU,
};

use crate::{InstallOptions, Phase};

const CLASS_NAME: &str = "YTMusicSetupWindow";

/// The application icon, embedded so the header logo can be decoded straight
/// from its PNG frame with a real alpha channel. (`GdipCreateBitmapFromHICON`
/// drops alpha, which leaves a black square behind the round logo.)
static ICON_BYTES: &[u8] = include_bytes!("../../../ytmusic.ico");
const TIMER_ID: usize = 1;
const WM_PROGRESS: u32 = WM_APP + 1;
const WM_DONE: u32 = WM_APP + 2;
const WM_APP_CLOSE: u32 = WM_APP + 3;

const LOGICAL_W: f32 = 560.0;
const LOGICAL_H: f32 = 540.0;
const MARGIN: f32 = 28.0;
const CARD_Y: f32 = 104.0;
const CARD_H: f32 = 300.0;
const CARD_W: f32 = LOGICAL_W - MARGIN * 2.0;
const INNER: f32 = 24.0;
const ROW_H: f32 = 32.0;
const ROWS_Y: f32 = 306.0;

const BG: u32 = 0xFFF3F3F3;
const CARD: u32 = 0xFFFFFFFF;
const BORDER: u32 = 0xFFE0E0E0;
const BORDER_DARK: u32 = 0xFFC8C8C8;
const TEXT: u32 = 0xFF1A1A1A;
const TEXT2: u32 = 0xFF5F5F5F;
const TEXT3: u32 = 0xFF7A7A7A;
const ACCENT: u32 = 0xFF0F6CBD;
const ACCENT_HOVER: u32 = 0xFF115EA3;
const ACCENT_PRESSED: u32 = 0xFF0C3B5E;
const DANGER: u32 = 0xFFC42B1C;
const DANGER_HOVER: u32 = 0xFFA4261D;
const DANGER_PRESSED: u32 = 0xFF8E2019;
const DISABLED_BG: u32 = 0xFFE7E7E7;
const DISABLED_FG: u32 = 0xFF9B9B9B;
const WHITE: u32 = 0xFFFFFFFF;
const SUCCESS_BG: u32 = 0xFFDFF6DD;
const SUCCESS: u32 = 0xFF0F7B0F;
const ERROR_BG: u32 = 0xFFFDE7E9;
const TRACK: u32 = 0xFFE5E5E5;
const INPUT_BG: u32 = 0xFFF7F7F7;

static LAST_ERROR: Mutex<Option<String>> = Mutex::new(None);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum View {
    Setup,
    Confirm,
    Busy,
    Done,
    Error,
    Info,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    None,
    Primary,
    Secondary,
    Desktop,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Install,
    Update,
    Repair,
    Keep,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum DoneKind {
    Install,
    Update,
    Repair,
    Keep,
    Uninstall,
}

#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    fn to_win(self) -> RECT {
        RECT {
            left: self.x.round() as i32,
            top: self.y.round() as i32,
            right: (self.x + self.w).round() as i32,
            bottom: (self.y + self.h).round() as i32,
        }
    }
}

struct Fonts {
    display: HFONT,
    heading: HFONT,
    body: HFONT,
    body_bold: HFONT,
    small: HFONT,
    button: HFONT,
}

impl Fonts {
    fn new(scale: f32) -> Self {
        Self {
            display: make_font(scale, 23.0, 600, "Segoe UI Variable Display"),
            heading: make_font(scale, 18.0, 600, "Segoe UI Variable Display"),
            body: make_font(scale, 13.5, 400, "Segoe UI Variable Text"),
            body_bold: make_font(scale, 13.5, 600, "Segoe UI Variable Text"),
            small: make_font(scale, 11.5, 400, "Segoe UI Variable Text"),
            button: make_font(scale, 14.0, 600, "Segoe UI Variable Text"),
        }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            for font in [
                self.display,
                self.heading,
                self.body,
                self.body_bold,
                self.small,
                self.button,
            ] {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}

fn make_font(scale: f32, size: f32, weight: i32, face: &str) -> HFONT {
    let height = -(size * scale).round() as i32;
    let face = wide(face);
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }
}

struct Canvas {
    graphics: *mut GpGraphics,
}

impl Canvas {
    fn new(hdc: HDC) -> Option<Self> {
        let mut graphics: *mut GpGraphics = null_mut();
        let status = unsafe { GdipCreateFromHDC(hdc, &mut graphics) };
        if status != 0 || graphics.is_null() {
            return None;
        }
        unsafe {
            GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(graphics, PixelOffsetModeHighQuality);
        }
        Some(Self { graphics })
    }

    fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, color: u32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let mut brush: *mut GpSolidFill = null_mut();
        if unsafe { GdipCreateSolidFill(color, &mut brush) } != 0 || brush.is_null() {
            return;
        }
        unsafe {
            GdipFillRectangle(self.graphics, brush as *mut GpBrush, x, y, w, h);
            GdipDeleteBrush(brush as *mut GpBrush);
        }
    }

    fn fill_round(&self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: u32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let path = rounded_path(x, y, w, h, radius);
        if path.is_null() {
            return;
        }
        let mut brush: *mut GpSolidFill = null_mut();
        if unsafe { GdipCreateSolidFill(color, &mut brush) } == 0 && !brush.is_null() {
            unsafe {
                GdipFillPath(self.graphics, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
        unsafe { GdipDeletePath(path) };
    }

    fn stroke_round(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: u32,
        width: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let path = rounded_path(x, y, w, h, radius);
        if path.is_null() {
            return;
        }
        let pen = create_pen(color, width);
        if !pen.is_null() {
            unsafe {
                GdipDrawPath(self.graphics, pen, path);
                GdipDeletePen(pen);
            }
        }
        unsafe { GdipDeletePath(path) };
    }

    fn fill_circle(&self, x: f32, y: f32, diameter: f32, color: u32) {
        if diameter <= 0.0 {
            return;
        }
        let mut brush: *mut GpSolidFill = null_mut();
        if unsafe { GdipCreateSolidFill(color, &mut brush) } != 0 || brush.is_null() {
            return;
        }
        unsafe {
            GdipFillEllipse(
                self.graphics,
                brush as *mut GpBrush,
                x,
                y,
                diameter,
                diameter,
            );
            GdipDeleteBrush(brush as *mut GpBrush);
        }
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: u32, width: f32) {
        let pen = create_pen(color, width);
        if pen.is_null() {
            return;
        }
        unsafe {
            GdipSetPenStartCap(pen, LineCapRound);
            GdipSetPenEndCap(pen, LineCapRound);
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawLine(self.graphics, pen, x1, y1, x2, y2);
            GdipDeletePen(pen);
        }
    }

    fn checkmark(&self, x: f32, y: f32, size: f32, color: u32) {
        let width = (size / 8.5).max(1.8);
        self.line(
            x + size * 0.22,
            y + size * 0.52,
            x + size * 0.42,
            y + size * 0.72,
            color,
            width,
        );
        self.line(
            x + size * 0.42,
            y + size * 0.72,
            x + size * 0.79,
            y + size * 0.29,
            color,
            width,
        );
    }

    fn triangle(&self, points: [(f32, f32); 3], color: u32) {
        let mut path: *mut GpPath = null_mut();
        if unsafe { GdipCreatePath(FillModeWinding, &mut path) } != 0 || path.is_null() {
            return;
        }
        unsafe {
            GdipAddPathLine(
                path,
                points[0].0,
                points[0].1,
                points[1].0,
                points[1].1,
            );
            GdipAddPathLine(
                path,
                points[1].0,
                points[1].1,
                points[2].0,
                points[2].1,
            );
            GdipAddPathLine(
                path,
                points[2].0,
                points[2].1,
                points[0].0,
                points[0].1,
            );
            GdipClosePathFigure(path);
            let mut brush: *mut GpSolidFill = null_mut();
            if GdipCreateSolidFill(color, &mut brush) == 0 && !brush.is_null() {
                GdipFillPath(self.graphics, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            GdipDeletePath(path);
        }
    }

    fn bitmap(&self, image: *mut GpImage, x: f32, y: f32, size: f32) {
        if image.is_null() {
            return;
        }
        unsafe {
            GdipDrawImageRectI(
                self.graphics,
                image,
                x.round() as i32,
                y.round() as i32,
                size.round() as i32,
                size.round() as i32,
            );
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

fn create_pen(color: u32, width: f32) -> *mut GpPen {
    let mut pen: *mut GpPen = null_mut();
    if unsafe { GdipCreatePen1(color, width.max(0.5), UnitPixel, &mut pen) } != 0 {
        null_mut()
    } else {
        pen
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

struct AppState {
    hwnd: HWND,
    dpi: u32,
    scale: f32,
    uninstall: bool,
    view: View,
    action: Action,
    options: InstallOptions,
    hover: Control,
    pressed: Control,
    focus: Control,
    keyboard: bool,
    tracking: bool,
    progress: f32,
    progress_target: f32,
    phase: u8,
    done_kind: DoneKind,
    error: Option<String>,
    fonts: Fonts,
    icon: *mut GpImage,
    window_icons: Vec<HICON>,
}

impl AppState {
    fn new(hwnd: HWND, uninstall: bool) -> Self {
        let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96);
        let scale = dpi as f32 / 96.0;
        let current = version_parts(env!("CARGO_PKG_VERSION"));
        let installed = crate::installed_version();
        let action = match &installed {
            None => Action::Install,
            Some(version) if version_parts(version) < current => Action::Update,
            Some(version) if version_parts(version) == current => Action::Repair,
            Some(_) => Action::Keep,
        };

        let view = if uninstall {
            if crate::is_installed() {
                View::Confirm
            } else {
                View::Info
            }
        } else {
            View::Setup
        };

        let mut state = Self {
            hwnd,
            dpi,
            scale,
            uninstall,
            view,
            action,
            options: InstallOptions::default(),
            hover: Control::None,
            pressed: Control::None,
            focus: Control::Primary,
            keyboard: false,
            tracking: false,
            progress: 0.0,
            progress_target: 0.0,
            phase: Phase::Preparing as u8,
            done_kind: DoneKind::Install,
            error: None,
            fonts: Fonts::new(scale),
            icon: null_mut(),
            window_icons: Vec::new(),
        };
        state.load_icons();
        state
    }

    fn load_icons(&mut self) {
        if let Ok(exe) = std::env::current_exe() {
            let path = wide(&exe.to_string_lossy());
            self.icon = load_header_icon();

            for (size, id) in [(32, ICON_BIG), (16, ICON_SMALL)] {
                if let Some(icon) = extract_icon(&path, size) {
                    unsafe {
                        SendMessageW(self.hwnd, WM_SETICON, id as usize, icon as isize);
                    }
                    self.window_icons.push(icon);
                }
            }
        }
    }

    fn p(&self, value: f32) -> f32 {
        value * self.scale
    }

    fn w(&self) -> f32 {
        self.p(LOGICAL_W)
    }

    fn h(&self) -> f32 {
        self.p(LOGICAL_H)
    }

    fn tr(&self, tr: &'static str, en: &'static str) -> &'static str {
        crate::locale::localize(tr, en)
    }

    fn window_title(&self) -> &'static str {
        if self.uninstall {
            self.tr("YouTube Music Kaldırma", "YouTube Music Uninstall")
        } else {
            self.tr("YouTube Music Kurulumu", "YouTube Music Setup")
        }
    }

    fn primary_rect(&self) -> Rect {
        let w = self.p(136.0);
        let h = self.p(42.0);
        Rect::new(
            self.w() - self.p(MARGIN) - w,
            self.h() - self.p(66.0),
            w,
            h,
        )
    }

    fn secondary_rect(&self) -> Rect {
        let w = self.p(104.0);
        let h = self.p(42.0);
        let primary = self.primary_rect();
        Rect::new(
            primary.x - self.p(12.0) - w,
            self.h() - self.p(66.0),
            w,
            h,
        )
    }

    fn row_rect(&self, index: usize) -> Rect {
        let w = self.p(CARD_W - INNER * 2.0);
        let h = self.p(28.0);
        let x = self.p(MARGIN + INNER);
        let y = self.p(ROWS_Y + ROW_H * index as f32) - self.p(2.0);
        Rect::new(x, y, w, h)
    }

    fn shows_primary(&self) -> bool {
        self.view != View::Busy
    }

    fn shows_secondary(&self) -> bool {
        match self.view {
            View::Setup | View::Confirm | View::Error => true,
            _ => false,
        }
    }

    fn primary_label(&self) -> &'static str {
        match self.view {
            View::Setup => match self.action {
                Action::Install => self.tr("Yükle", "Install"),
                Action::Update => self.tr("Güncelle", "Update"),
                Action::Repair => self.tr("Onar", "Repair"),
                Action::Keep => self.tr("Kapat", "Close"),
            },
            View::Confirm => self.tr("Kaldır", "Remove"),
            View::Done => self.tr("Kapat", "Close"),
            View::Error => self.tr("Tekrar dene", "Try again"),
            View::Info => self.tr("Kapat", "Close"),
            View::Busy => "",
        }
    }

    fn secondary_label(&self) -> &'static str {
        match self.view {
            View::Setup | View::Confirm => self.tr("İptal", "Cancel"),
            View::Done | View::Error => self.tr("Kapat", "Close"),
            _ => "",
        }
    }

    fn primary_danger(&self) -> bool {
        self.view == View::Confirm
    }

    fn primary_enabled(&self) -> bool {
        !matches!(self.view, View::Busy)
    }

    fn secondary_enabled(&self) -> bool {
        !matches!(self.view, View::Busy)
    }

    fn hit_test(&self, x: f32, y: f32) -> Control {
        match self.view {
            View::Setup => {
                if self.primary_rect().contains(x, y) {
                    return Control::Primary;
                }
                if self.secondary_rect().contains(x, y) {
                    return Control::Secondary;
                }
                if self.row_rect(0).contains(x, y) {
                    return Control::Desktop;
                }
                Control::None
            }
            View::Confirm | View::Done | View::Error | View::Info => {
                if self.shows_primary() && self.primary_rect().contains(x, y) {
                    return Control::Primary;
                }
                if self.shows_secondary() && self.secondary_rect().contains(x, y) {
                    return Control::Secondary;
                }
                Control::None
            }
            View::Busy => Control::None,
        }
    }

    fn is_clickable(&self, control: Control) -> bool {
        match control {
            Control::None => false,
            Control::Primary => self.shows_primary() && self.primary_enabled(),
            Control::Secondary => self.shows_secondary() && self.secondary_enabled(),
            Control::Desktop => self.view == View::Setup,
        }
    }

    fn hover_clickable(&self) -> bool {
        self.is_clickable(self.hover)
    }

    fn focusable(&self) -> Vec<Control> {
        match self.view {
            View::Setup => vec![Control::Primary, Control::Secondary, Control::Desktop],
            View::Confirm | View::Error => vec![Control::Primary, Control::Secondary],
            View::Done => vec![Control::Primary],
            View::Info => vec![Control::Primary],
            View::Busy => Vec::new(),
        }
    }

    fn cycle_focus(&mut self, backwards: bool) {
        let controls = self.focusable();
        if controls.is_empty() {
            return;
        }
        let current = controls
            .iter()
            .position(|control| *control == self.focus)
            .unwrap_or(0);
        let next = if backwards {
            (current + controls.len() - 1) % controls.len()
        } else {
            (current + 1) % controls.len()
        };
        self.focus = controls[next];
        self.keyboard = true;
    }

    fn mouse_move(&mut self, hwnd: HWND, x: f32, y: f32) {
        let hover = self.hit_test(x, y);
        if hover != self.hover {
            self.hover = hover;
            unsafe {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
            }
        }
        if !self.tracking {
            self.tracking = true;
            let mut track = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                TrackMouseEvent(&mut track);
            }
        }
    }

    fn mouse_leave(&mut self, hwnd: HWND) {
        self.tracking = false;
        if self.hover != Control::None {
            self.hover = Control::None;
            unsafe {
                windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
            }
        }
    }

    fn mouse_down(&mut self, hwnd: HWND, x: f32, y: f32) {
        let control = self.hit_test(x, y);
        self.pressed = control;
        self.hover = control;
        self.keyboard = false;
        if control != Control::None {
            self.focus = control;
        }
        unsafe {
            SetCapture(hwnd);
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }
    }

    fn mouse_up(&mut self, hwnd: HWND, x: f32, y: f32) {
        let control = self.hit_test(x, y);
        let pressed = self.pressed;
        self.pressed = Control::None;
        unsafe {
            ReleaseCapture();
        }
        if control == pressed && self.is_clickable(control) {
            self.activate(hwnd, control);
        }
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }
    }

    fn key_down(&mut self, hwnd: HWND, key: u16) {
        match key {
            VK_TAB => {
                let backwards = unsafe { GetKeyState(VK_SHIFT as i32) } < 0;
                self.cycle_focus(backwards);
                unsafe {
                    windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
                }
            }
            VK_RETURN => {
                let control = if self.is_clickable(self.focus) {
                    self.focus
                } else {
                    Control::Primary
                };
                if self.is_clickable(control) {
                    self.activate(hwnd, control);
                }
            }
            VK_SPACE => {
                if self.is_clickable(self.focus) {
                    self.activate(hwnd, self.focus);
                }
            }
            VK_ESCAPE => {
                if self.view != View::Busy {
                    self.close(hwnd);
                }
            }
            _ => {}
        }
    }

    fn activate(&mut self, hwnd: HWND, control: Control) {
        match control {
            Control::Primary => match self.view {
                View::Setup => {
                    if self.action == Action::Keep {
                        self.close(hwnd);
                    } else {
                        self.start_install(hwnd);
                    }
                }
                View::Confirm => self.start_uninstall(hwnd),
                View::Done => self.close(hwnd),
                View::Error => {
                    self.error = None;
                    self.progress = 0.0;
                    self.progress_target = 0.0;
                    self.phase = Phase::Preparing as u8;
                    self.view = if self.uninstall {
                        View::Confirm
                    } else {
                        View::Setup
                    };
                    self.focus = Control::Primary;
                    unsafe {
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
                    }
                }
                View::Info => self.close(hwnd),
                View::Busy => {}
            },
            Control::Secondary => {
                if self.view != View::Busy {
                    self.close(hwnd);
                }
            }
            Control::Desktop => {
                if self.view == View::Setup {
                    self.options.desktop_shortcut = !self.options.desktop_shortcut;
                    unsafe {
                        windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
                    }
                }
            }
            Control::None => {}
        }
    }

    fn close(&self, hwnd: HWND) {
        if self.view == View::Busy {
            unsafe {
                MessageBeep(MB_ICONWARNING);
            }
            return;
        }
        // Handle the close after returning from this method so the state
        // object stays alive for the rest of the caller.
        unsafe {
            PostMessageW(hwnd, WM_APP_CLOSE, 0, 0);
        }
    }

    fn start_install(&mut self, hwnd: HWND) {
        if self.view == View::Busy {
            return;
        }
        self.view = View::Busy;
        self.error = None;
        self.progress = 0.0;
        self.progress_target = 0.0;
        self.phase = Phase::Preparing as u8;
        self.done_kind = match self.action {
            Action::Install => DoneKind::Install,
            Action::Update => DoneKind::Update,
            Action::Repair => DoneKind::Repair,
            Action::Keep => DoneKind::Keep,
        };
        unsafe {
            SetTimer(hwnd, TIMER_ID, 33, None);
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }

        let hwnd_value = hwnd as usize;
        let options = self.options;
        let panic_message = crate::locale::localize(
            "Kurulum sırasında beklenmeyen bir hata oluştu.",
            "An unexpected error occurred during installation.",
        );
        thread::spawn(move || {
            let mut last_percent = 255u8;
            let mut last_phase = 0u8;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::run_install(options, |progress| {
                    let phase = progress.phase as u8;
                    if progress.percent != last_percent || phase != last_phase {
                        last_percent = progress.percent;
                        last_phase = phase;
                        post_progress(hwnd_value, progress.percent, phase);
                    }
                })
            }));

            let success = finish_result(result, panic_message);
            unsafe {
                PostMessageW(
                    hwnd_value as HWND,
                    WM_DONE,
                    success as usize,
                    0,
                );
            }
        });
    }

    fn start_uninstall(&mut self, hwnd: HWND) {
        if self.view == View::Busy {
            return;
        }
        self.view = View::Busy;
        self.error = None;
        self.progress = 0.0;
        self.progress_target = 0.0;
        self.phase = Phase::Preparing as u8;
        self.done_kind = DoneKind::Uninstall;
        unsafe {
            SetTimer(hwnd, TIMER_ID, 33, None);
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }

        let hwnd_value = hwnd as usize;
        let panic_message = crate::locale::localize(
            "Kaldırma sırasında beklenmeyen bir hata oluştu.",
            "An unexpected error occurred during uninstallation.",
        );
        thread::spawn(move || {
            let mut last_percent = 255u8;
            let mut last_phase = 0u8;
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                crate::uninstall_with(|progress| {
                    let phase = progress.phase as u8;
                    if progress.percent != last_percent || phase != last_phase {
                        last_percent = progress.percent;
                        last_phase = phase;
                        post_progress(hwnd_value, progress.percent, phase);
                    }
                })
            }));

            let success = finish_result(result, panic_message);
            unsafe {
                PostMessageW(
                    hwnd_value as HWND,
                    WM_DONE,
                    success as usize,
                    0,
                );
            }
        });
    }

    fn on_progress(&mut self, percent: u8, phase: u8) {
        self.progress_target = percent as f32;
        self.phase = phase;
    }

    fn on_done(&mut self, hwnd: HWND, success: bool) {
        unsafe {
            KillTimer(hwnd, TIMER_ID);
        }
        if success {
            self.progress = 100.0;
            self.progress_target = 100.0;
            self.view = View::Done;
            self.focus = Control::Primary;
        } else {
            self.error = LAST_ERROR
                .lock()
                .ok()
                .and_then(|mut value| value.take());
            self.view = View::Error;
            self.focus = Control::Primary;
        }
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }
    }

    fn on_timer(&mut self, hwnd: HWND) {
        if self.view != View::Busy {
            unsafe {
                KillTimer(hwnd, TIMER_ID);
            }
            return;
        }
        let diff = self.progress_target - self.progress;
        if diff.abs() > 0.05 {
            self.progress += diff * 0.18;
        } else {
            self.progress = self.progress_target;
        }
        unsafe {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }
    }

    fn on_dpi_changed(&mut self, hwnd: HWND, wparam: WPARAM, lparam: LPARAM) {
        self.dpi = (wparam & 0xFFFF) as u32;
        self.scale = (self.dpi.max(96) as f32) / 96.0;
        self.fonts = Fonts::new(self.scale);
        let rect = unsafe { &*(lparam as *const RECT) };
        unsafe {
            SetWindowPos(
                hwnd,
                null_mut(),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
        }
    }

    fn paint(&self, hwnd: HWND) {
        let mut ps = unsafe { zeroed() };
        let hdc = unsafe { windows_sys::Win32::Graphics::Gdi::BeginPaint(hwnd, &mut ps) };
        let mut client: RECT = unsafe { zeroed() };
        unsafe { GetClientRect(hwnd, &mut client) };
        let width = client.right as f32;
        let height = client.bottom as f32;
        let pixel_w = client.right.max(1);
        let pixel_h = client.bottom.max(1);

        // Paint the whole frame into an off-screen bitmap and copy it to the
        // window in one BitBlt. Drawing GDI+ shapes straight to the window DC
        // made every hover repaint sweep across the screen like a refresh.
        let memory = unsafe { CreateCompatibleDC(hdc) };
        let bitmap = if memory.is_null() {
            null_mut()
        } else {
            unsafe { CreateCompatibleBitmap(hdc, pixel_w, pixel_h) }
        };
        let target = if !memory.is_null() && !bitmap.is_null() {
            unsafe { SelectObject(memory, bitmap as _) };
            memory
        } else {
            hdc
        };

        {
            let canvas = Canvas::new(target);
            if let Some(canvas) = canvas {
                self.paint_shapes(&canvas, width, height);
            }
        }
        self.paint_text(target, width, height);

        if !memory.is_null() && !bitmap.is_null() {
            unsafe {
                BitBlt(hdc, 0, 0, pixel_w, pixel_h, memory, 0, 0, SRCCOPY);
                SelectObject(memory, target);
                DeleteObject(bitmap as _);
                DeleteDC(memory);
            }
        }

        unsafe {
            windows_sys::Win32::Graphics::Gdi::EndPaint(hwnd, &ps);
        }
    }

    fn paint_shapes(&self, canvas: &Canvas, width: f32, height: f32) {
        canvas.fill_rect(0.0, 0.0, width, height, BG);

        let icon_x = self.p(MARGIN);
        let icon_y = self.p(26.0);
        let icon_size = self.p(52.0);

        let chip_w = self.p(72.0);
        let chip_h = self.p(26.0);
        let chip_x = self.w() - self.p(MARGIN) - chip_w;
        let chip_y = self.p(38.0);
        canvas.fill_round(chip_x, chip_y, chip_w, chip_h, chip_h / 2.0, WHITE);
        canvas.stroke_round(
            chip_x,
            chip_y,
            chip_w,
            chip_h,
            chip_h / 2.0,
            BORDER,
            1.0,
        );

        let card_x = self.p(MARGIN);
        let card_y = self.p(CARD_Y);
        let card_w = self.p(CARD_W);
        let card_h = self.p(CARD_H);
        canvas.fill_round(card_x, card_y, card_w, card_h, self.p(14.0), CARD);
        canvas.stroke_round(card_x, card_y, card_w, card_h, self.p(14.0), BORDER, 1.0);

        self.paint_header_icon(canvas, icon_x, icon_y, icon_size);

        match self.view {
            View::Setup => {
                let input = Rect::new(
                    card_x + self.p(INNER),
                    card_y + self.p(102.0),
                    card_w - self.p(INNER * 2.0),
                    self.p(40.0),
                );
                canvas.fill_round(input.x, input.y, input.w, input.h, self.p(8.0), INPUT_BG);
                canvas.stroke_round(
                    input.x,
                    input.y,
                    input.w,
                    input.h,
                    self.p(8.0),
                    BORDER,
                    1.0,
                );
                self.paint_folder(canvas, input.x + self.p(14.0), input.y + self.p(11.0));

                let divider_y = card_y + self.p(160.0);
                canvas.fill_rect(
                    card_x + self.p(INNER),
                    divider_y,
                    card_w - self.p(INNER * 2.0),
                    self.p(1.0),
                    BORDER,
                );

                let row = self.row_rect(0);
                let control = Control::Desktop;
                if self.hover == control {
                    canvas.fill_round(
                        row.x - self.p(6.0),
                        row.y,
                        row.w + self.p(12.0),
                        row.h,
                        self.p(5.0),
                        0x08000000,
                    );
                }
                let size = self.p(20.0);
                let box_x = row.x + self.p(2.0);
                let box_y = row.y + (row.h - size) / 2.0;
                if self.options.desktop_shortcut {
                    canvas.fill_round(box_x, box_y, size, size, self.p(5.0), ACCENT);
                    canvas.checkmark(box_x, box_y, size, WHITE);
                } else {
                    canvas.fill_round(box_x, box_y, size, size, self.p(5.0), WHITE);
                    canvas.stroke_round(
                        box_x,
                        box_y,
                        size,
                        size,
                        self.p(5.0),
                        if self.hover == control { ACCENT } else { BORDER_DARK },
                        if self.hover == control { 1.6 } else { 1.2 },
                    );
                }
            }
            View::Confirm => {
                let dot = self.p(4.0);
                for (index, _) in [0, 1, 2].iter().enumerate() {
                    let y = card_y + self.p(112.0 + 28.0 * index as f32);
                    canvas.fill_circle(
                        card_x + self.p(INNER) + self.p(3.0),
                        y + self.p(7.0),
                        dot,
                        TEXT3,
                    );
                }
            }
            View::Busy => {
                let track_x = card_x + self.p(INNER);
                let track_y = card_y + self.p(164.0);
                let track_w = card_w - self.p(INNER * 2.0);
                let track_h = self.p(8.0);
                canvas.fill_round(
                    track_x,
                    track_y,
                    track_w,
                    track_h,
                    track_h / 2.0,
                    TRACK,
                );
                let fill_w = (track_w * (self.progress / 100.0)).clamp(0.0, track_w);
                if fill_w > 0.0 {
                    canvas.fill_round(
                        track_x,
                        track_y,
                        fill_w.max(track_h),
                        track_h,
                        track_h / 2.0,
                        ACCENT,
                    );
                }
            }
            View::Done => {
                let diameter = self.p(56.0);
                let x = self.w() / 2.0 - diameter / 2.0;
                let y = card_y + self.p(46.0);
                canvas.fill_circle(x, y, diameter, SUCCESS_BG);
                canvas.checkmark(x, y, diameter, SUCCESS);
            }
            View::Error => {
                let diameter = self.p(56.0);
                let x = self.w() / 2.0 - diameter / 2.0;
                let y = card_y + self.p(46.0);
                canvas.fill_circle(x, y, diameter, ERROR_BG);
                canvas.line(
                    x + diameter / 2.0,
                    y + self.p(16.0),
                    x + diameter / 2.0,
                    y + self.p(31.0),
                    DANGER,
                    self.p(3.0),
                );
                canvas.fill_circle(
                    x + diameter / 2.0 - self.p(1.6),
                    y + self.p(37.0),
                    self.p(3.2),
                    DANGER,
                );
            }
            View::Info => {
                let diameter = self.p(56.0);
                let x = self.w() / 2.0 - diameter / 2.0;
                let y = card_y + self.p(46.0);
                canvas.fill_circle(x, y, diameter, 0xFFEDF2FA);
                canvas.line(
                    x + diameter / 2.0,
                    y + self.p(20.0),
                    x + diameter / 2.0,
                    y + self.p(32.0),
                    ACCENT,
                    self.p(3.0),
                );
                canvas.fill_circle(
                    x + diameter / 2.0 - self.p(1.6),
                    y + self.p(38.0),
                    self.p(3.2),
                    ACCENT,
                );
            }
        }

        self.paint_buttons(canvas);
    }

    fn paint_header_icon(&self, canvas: &Canvas, x: f32, y: f32, size: f32) {
        if !self.icon.is_null() {
            canvas.bitmap(self.icon, x, y, size);
            return;
        }
        canvas.fill_round(x, y, size, size, self.p(12.0), 0xFFFF0033);
        let d = size * 0.52;
        canvas.fill_circle(x + (size - d) / 2.0, y + (size - d) / 2.0, d, WHITE);
        let cx = x + size / 2.0;
        let cy = y + size / 2.0;
        let t = size * 0.10;
        canvas.triangle(
            [
                (cx - t * 0.7, cy - t),
                (cx - t * 0.7, cy + t),
                (cx + t, cy),
            ],
            0xFFFF0033,
        );
    }

    fn paint_folder(&self, canvas: &Canvas, x: f32, y: f32) {
        canvas.fill_round(x, y + self.p(2.0), self.p(8.0), self.p(5.0), self.p(1.5), TEXT3);
        canvas.fill_round(
            x,
            y + self.p(4.0),
            self.p(18.0),
            self.p(13.0),
            self.p(2.5),
            TEXT3,
        );
        canvas.fill_rect(
            x + self.p(3.0),
            y + self.p(7.0),
            self.p(12.0),
            self.p(7.0),
            0xFFF7F7F7,
        );
    }

    fn paint_buttons(&self, canvas: &Canvas) {
        if self.shows_secondary() {
            let rect = self.secondary_rect();
            let hovered = self.hover == Control::Secondary && self.secondary_enabled();
            let pressed = self.pressed == Control::Secondary && hovered;
            let fill = if pressed {
                0xFFEDEDED
            } else if hovered {
                0xFFF5F5F5
            } else {
                WHITE
            };
            canvas.fill_round(rect.x, rect.y, rect.w, rect.h, self.p(9.0), fill);
            canvas.stroke_round(
                rect.x,
                rect.y,
                rect.w,
                rect.h,
                self.p(9.0),
                BORDER_DARK,
                1.0,
            );
            if self.keyboard && self.focus == Control::Secondary {
                self.focus_ring(canvas, rect);
            }
        }

        if self.shows_primary() {
            let rect = self.primary_rect();
            let enabled = self.primary_enabled();
            let base = if self.primary_danger() { DANGER } else { ACCENT };
            let hover_color = if self.primary_danger() {
                DANGER_HOVER
            } else {
                ACCENT_HOVER
            };
            let pressed_color = if self.primary_danger() {
                DANGER_PRESSED
            } else {
                ACCENT_PRESSED
            };
            let hovered = self.hover == Control::Primary && enabled;
            let pressed = self.pressed == Control::Primary && hovered;
            let fill = if !enabled {
                DISABLED_BG
            } else if pressed {
                pressed_color
            } else if hovered {
                hover_color
            } else {
                base
            };
            canvas.fill_round(rect.x, rect.y, rect.w, rect.h, self.p(9.0), fill);
            if self.keyboard && self.focus == Control::Primary && enabled {
                self.focus_ring(canvas, rect);
            }
        }
    }

    fn focus_ring(&self, canvas: &Canvas, rect: Rect) {
        canvas.stroke_round(
            rect.x - self.p(3.0),
            rect.y - self.p(3.0),
            rect.w + self.p(6.0),
            rect.h + self.p(6.0),
            self.p(12.0),
            TEXT,
            self.p(1.5),
        );
        canvas.stroke_round(
            rect.x - self.p(5.0),
            rect.y - self.p(5.0),
            rect.w + self.p(10.0),
            rect.h + self.p(10.0),
            self.p(14.0),
            BG,
            self.p(1.5),
        );
    }

    fn paint_text(&self, hdc: HDC, width: f32, _height: f32) {
        let _ = width;

        draw_text(
            hdc,
            self.fonts.display,
            TEXT,
            Rect::new(
                self.p(92.0),
                self.p(28.0),
                self.w() - self.p(180.0),
                self.p(34.0),
            ),
            "YouTube Music",
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_text(
            hdc,
            self.fonts.body,
            TEXT2,
            Rect::new(
                self.p(92.0),
                self.p(62.0),
                self.w() - self.p(180.0),
                self.p(20.0),
            ),
            if self.uninstall {
                self.tr("Uygulamayı kaldır", "Uninstall the app")
            } else {
                self.tr(
                    "Windows için masaüstü uygulaması",
                    "The desktop app for Windows",
                )
            },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        draw_text(
            hdc,
            self.fonts.small,
            TEXT2,
            Rect::new(
                self.w() - self.p(MARGIN) - self.p(72.0),
                self.p(38.0),
                self.p(72.0),
                self.p(26.0),
            ),
            &format!("v{}", env!("CARGO_PKG_VERSION")),
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );

        let card_x = self.p(MARGIN);
        let card_y = self.p(CARD_Y);
        let card_w = self.p(CARD_W);
        let inner_x = card_x + self.p(INNER);
        let inner_w = card_w - self.p(INNER * 2.0);

        match self.view {
            View::Setup => {
                draw_text(
                    hdc,
                    self.fonts.heading,
                    TEXT,
                    Rect::new(inner_x, card_y + self.p(18.0), inner_w, self.p(28.0)),
                    self.action_title(),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(48.0), inner_w, self.p(20.0)),
                    &self.action_subtitle(),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_text(
                    hdc,
                    self.fonts.small,
                    TEXT2,
                    Rect::new(
                        inner_x,
                        card_y + self.p(84.0),
                        inner_w,
                        self.p(16.0),
                    ),
                    self.tr("KURULUM KONUMU", "INSTALL LOCATION"),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                let path = crate::install_dir()
                    .map(|dir| dir.to_string_lossy().to_string())
                    .unwrap_or_default();
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT,
                    Rect::new(
                        inner_x + self.p(42.0),
                        card_y + self.p(102.0),
                        inner_w - self.p(56.0),
                        self.p(40.0),
                    ),
                    &path,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                let row = self.row_rect(0);
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT,
                    Rect::new(
                        row.x + self.p(32.0),
                        row.y,
                        row.w - self.p(32.0),
                        row.h,
                    ),
                    self.tr("Masaüstü kısayolu oluştur", "Create a desktop shortcut"),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
            View::Confirm => {
                draw_text(
                    hdc,
                    self.fonts.heading,
                    TEXT,
                    Rect::new(inner_x, card_y + self.p(18.0), inner_w, self.p(30.0)),
                    self.tr("YTMusic kaldırılacak", "YTMusic will be removed"),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(54.0), inner_w, self.p(22.0)),
                    self.tr(
                        "Uygulama ve verileri bu bilgisayardan silinecek.",
                        "The app and its data will be removed from this PC.",
                    ),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                for (index, line) in [
                    self.tr(
                        "Uygulama dosyaları ve kısayollar silinecek.",
                        "App files and shortcuts will be deleted.",
                    ),
                    self.tr(
                        "Ayarlar, önbellek ve indirilen müzikler silinecek.",
                        "Settings, cache and downloaded music will be deleted.",
                    ),
                    self.tr(
                        "Kayıt defteri kayıtları temizlenecek.",
                        "Registry entries will be cleaned up.",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    draw_text(
                        hdc,
                        self.fonts.body,
                        TEXT2,
                        Rect::new(
                            inner_x + self.p(20.0),
                            card_y + self.p(108.0 + 28.0 * index as f32),
                            inner_w - self.p(20.0),
                            self.p(22.0),
                        ),
                        line,
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
                draw_text(
                    hdc,
                    self.fonts.small,
                    DANGER,
                    Rect::new(
                        inner_x + self.p(20.0),
                        card_y + self.p(200.0),
                        inner_w - self.p(20.0),
                        self.p(20.0),
                    ),
                    self.tr("Bu işlem geri alınamaz.", "This cannot be undone."),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                );
            }
            View::Busy => {
                draw_text(
                    hdc,
                    self.fonts.heading,
                    TEXT,
                    Rect::new(inner_x, card_y + self.p(44.0), inner_w, self.p(36.0)),
                    self.busy_title(),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(84.0), inner_w, self.p(22.0)),
                    self.tr(
                        "Bu işlem birkaç dakika sürebilir.",
                        "This may take a few minutes.",
                    ),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text(
                    hdc,
                    self.fonts.small,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(182.0), inner_w, self.p(20.0)),
                    self.phase_text(),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                draw_text(
                    hdc,
                    self.fonts.small,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(182.0), inner_w, self.p(20.0)),
                    &format!("{}%", self.progress.round() as i32),
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text(
                    hdc,
                    self.fonts.small,
                    TEXT3,
                    Rect::new(
                        inner_x,
                        card_y + self.p(224.0),
                        inner_w,
                        self.p(20.0),
                    ),
                    self.tr(
                        "Kurulum tamamlanana kadar bu pencereyi kapatmayın.",
                        "Please keep this window open until setup finishes.",
                    ),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
            View::Done => {
                draw_text(
                    hdc,
                    self.fonts.heading,
                    TEXT,
                    Rect::new(inner_x, card_y + self.p(118.0), inner_w, self.p(32.0)),
                    self.done_title(),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(154.0), inner_w, self.p(22.0)),
                    &self.done_subtitle(),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
                if self.done_kind != DoneKind::Uninstall {
                    let path = crate::install_dir()
                        .map(|dir| dir.to_string_lossy().to_string())
                        .unwrap_or_default();
                    draw_text(
                        hdc,
                        self.fonts.small,
                        TEXT3,
                        Rect::new(inner_x, card_y + self.p(184.0), inner_w, self.p(20.0)),
                        &format!("{}: {}", self.tr("Kurulum konumu", "Install location"), path),
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    );
                }
                draw_text(
                    hdc,
                    self.fonts.small,
                    TEXT3,
                    Rect::new(inner_x, card_y + self.p(226.0), inner_w, self.p(20.0)),
                    self.tr(
                        "YouTube Music'i kullanmak için internet bağlantısı gerekir.",
                        "An internet connection is required to use YouTube Music.",
                    ),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }
            View::Error => {
                draw_text(
                    hdc,
                    self.fonts.heading,
                    TEXT,
                    Rect::new(inner_x, card_y + self.p(118.0), inner_w, self.p(32.0)),
                    self.tr("İşlem tamamlanamadı", "Something went wrong"),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                let message = self
                    .error
                    .clone()
                    .unwrap_or_else(|| self.tr("Bilinmeyen bir hata oluştu.", "An unknown error occurred.").to_string());
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(158.0), inner_w, self.p(96.0)),
                    &message,
                    DT_CENTER | DT_WORDBREAK | DT_TOP,
                );
            }
            View::Info => {
                draw_text(
                    hdc,
                    self.fonts.heading,
                    TEXT,
                    Rect::new(inner_x, card_y + self.p(118.0), inner_w, self.p(32.0)),
                    self.tr("YTMusic yüklü değil", "YTMusic is not installed"),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
                draw_text(
                    hdc,
                    self.fonts.body,
                    TEXT2,
                    Rect::new(inner_x, card_y + self.p(154.0), inner_w, self.p(22.0)),
                    self.tr(
                        "Kaldırılacak bir kurulum bulunamadı.",
                        "There is no installation to remove.",
                    ),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }

        if self.shows_secondary() {
            let rect = self.secondary_rect();
            draw_text(
                hdc,
                self.fonts.button,
                TEXT,
                rect,
                self.secondary_label(),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }
        if self.shows_primary() {
            let rect = self.primary_rect();
            draw_text(
                hdc,
                self.fonts.button,
                if self.primary_enabled() {
                    WHITE
                } else {
                    DISABLED_FG
                },
                rect,
                self.primary_label(),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        draw_text(
            hdc,
            self.fonts.small,
            TEXT3,
            Rect::new(
                self.p(MARGIN),
                self.h() - self.p(98.0),
                self.p(LOGICAL_W - MARGIN * 2.0),
                self.p(18.0),
            ),
            self.tr(
                "YouTube Music, Google LLC'nin ticari markasıdır.",
                "YouTube Music is a trademark of Google LLC.",
            ),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    fn action_title(&self) -> &'static str {
        match self.action {
            Action::Install => self.tr("YTMusic yüklenecek", "YTMusic will be installed"),
            Action::Update => self.tr("Güncelleme hazır", "Update ready"),
            Action::Repair => self.tr("Onarım hazır", "Repair ready"),
            Action::Keep => self.tr("YTMusic zaten yüklü", "YTMusic is already installed"),
        }
    }

    fn action_subtitle(&self) -> String {
        match self.action {
            Action::Install => self
                .tr(
                    "Uygulama dosyaları bu bilgisayara kopyalanacak.",
                    "The app files will be copied to this PC.",
                )
                .to_string(),
            Action::Update => {
                let installed = crate::installed_version().unwrap_or_default();
                crate::locale::format_localized(
                    "Mevcut sürüm {} → {} olarak güncellenecek.",
                    "Version {} will be updated to {}.",
                    &[installed.as_str(), env!("CARGO_PKG_VERSION")],
                )
            }
            Action::Repair => self
                .tr(
                    "Dosyalar doğrulanacak ve eksik olanlar onarılacak.",
                    "Files will be verified and repaired where needed.",
                )
                .to_string(),
            Action::Keep => self
                .tr(
                    "Daha yeni bir sürüm yüklü; değişiklik yapılmayacak.",
                    "A newer version is installed; nothing will be changed.",
                )
                .to_string(),
        }
    }

    fn busy_title(&self) -> &'static str {
        if self.done_kind == DoneKind::Uninstall {
            self.tr("YTMusic kaldırılıyor...", "Removing YTMusic...")
        } else {
            match self.action {
                Action::Update => self.tr("Güncelleme yükleniyor...", "Installing update..."),
                Action::Repair => self.tr("YTMusic onarılıyor...", "Repairing YTMusic..."),
                _ => self.tr("YTMusic yükleniyor...", "Installing YTMusic..."),
            }
        }
    }

    fn phase_text(&self) -> &'static str {
        match self.phase {
            x if x == Phase::Extracting as u8 => {
                self.tr("Dosyalar çıkarılıyor...", "Extracting files...")
            }
            x if x == Phase::Registering as u8 => {
                self.tr("Kayıt defteri ayarlanıyor...", "Updating the registry...")
            }
            x if x == Phase::Shortcuts as u8 => {
                self.tr("Kısayollar oluşturuluyor...", "Creating shortcuts...")
            }
            x if x == Phase::Finishing as u8 => {
                self.tr("Son kontroller yapılıyor...", "Finishing up...")
            }
            x if x == Phase::Removing as u8 => {
                self.tr("Uygulama kaldırılıyor...", "Removing the app...")
            }
            _ => self.tr("Kurulum hazırlanıyor...", "Preparing setup..."),
        }
    }

    fn done_title(&self) -> &'static str {
        match self.done_kind {
            DoneKind::Install => self.tr("Kurulum tamamlandı", "Installation complete"),
            DoneKind::Update => self.tr("Güncelleme tamamlandı", "Update complete"),
            DoneKind::Repair => self.tr("Onarım tamamlandı", "Repair complete"),
            DoneKind::Keep => self.tr("YTMusic zaten güncel", "YTMusic is up to date"),
            DoneKind::Uninstall => self.tr("YTMusic kaldırıldı", "YTMusic has been removed"),
        }
    }

    fn done_subtitle(&self) -> String {
        match self.done_kind {
            DoneKind::Uninstall => self
                .tr(
                    "Uygulama ve verileri bu bilgisayardan silindi.",
                    "The app and its data have been removed from this PC.",
                )
                .to_string(),
            DoneKind::Keep => self
                .tr(
                    "Yeni bir kurulum yapılmadı.",
                    "Nothing was changed on this PC.",
                )
                .to_string(),
            _ => {
                let version = crate::installed_version()
                    .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_string());
                crate::locale::format_localized(
                    "YTMusic {} kullanıma hazır.",
                    "YTMusic {} is ready to use.",
                    &[version.as_str()],
                )
            }
        }
    }
}

impl Drop for AppState {
    fn drop(&mut self) {
        unsafe {
            if !self.icon.is_null() {
                GdipDisposeImage(self.icon as *mut GpImage);
            }
            for icon in &self.window_icons {
                DestroyIcon(*icon);
            }
        }
    }
}

fn draw_text(hdc: HDC, font: HFONT, color: u32, rect: Rect, text: &str, flags: u32) {
    if text.is_empty() || font.is_null() {
        return;
    }
    let mut rc = rect.to_win();
    let text: Vec<u16> = text.encode_utf16().collect();
    unsafe {
        let old = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, font);
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, to_colorref(color));
        DrawTextW(
            hdc,
            text.as_ptr(),
            text.len() as i32,
            &mut rc,
            flags | DT_NOPREFIX,
        );
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old);
    }
}

fn to_colorref(argb: u32) -> COLORREF {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    r | (g << 8) | (b << 16)
}

fn version_parts(version: &str) -> Vec<u32> {
    version
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0))
        .collect()
}

fn post_progress(hwnd: usize, percent: u8, phase: u8) {
    unsafe {
        PostMessageW(
            hwnd as HWND,
            WM_PROGRESS,
            percent as WPARAM,
            phase as LPARAM,
        );
    }
}

fn finish_result<T>(
    result: std::thread::Result<Result<T>>,
    panic_message: &str,
) -> bool {
    match result {
        Ok(Ok(_)) => true,
        Ok(Err(error)) => {
            if let Ok(mut value) = LAST_ERROR.lock() {
                *value = Some(format!("{error:#}"));
            }
            false
        }
        Err(_) => {
            if let Ok(mut value) = LAST_ERROR.lock() {
                *value = Some(panic_message.to_string());
            }
            false
        }
    }
}

/// Load the logo from the embedded ICO at full quality with transparency.
fn load_header_icon() -> *mut GpImage {
    let bytes = ICON_BYTES;
    if bytes.len() < 6 {
        return null_mut();
    }
    let count = u16::from_le_bytes([bytes[4], bytes[5]]) as usize;
    let mut best: Option<(u32, usize, usize)> = None;
    for index in 0..count {
        let entry = 6 + index * 16;
        if entry + 16 > bytes.len() {
            break;
        }
        let width = if bytes[entry] == 0 { 256 } else { bytes[entry] as u32 };
        let height = if bytes[entry + 1] == 0 { 256 } else { bytes[entry + 1] as u32 };
        let len = u32::from_le_bytes([
            bytes[entry + 8],
            bytes[entry + 9],
            bytes[entry + 10],
            bytes[entry + 11],
        ]) as usize;
        let offset = u32::from_le_bytes([
            bytes[entry + 12],
            bytes[entry + 13],
            bytes[entry + 14],
            bytes[entry + 15],
        ]) as usize;
        if len < 8 || offset.checked_add(len).map_or(true, |end| end > bytes.len()) {
            continue;
        }
        let is_png = &bytes[offset..offset + 8] == b"\x89PNG\r\n\x1a\n";
        // PNG frames carry an alpha channel; otherwise take the largest frame.
        let score = (if is_png { 1_000_000 } else { 0 }) + width * height;
        if best.map_or(true, |(current, _, _)| score > current) {
            best = Some((score, offset, len));
        }
    }
    let Some((_, offset, len)) = best else {
        return null_mut();
    };
    unsafe {
        let stream = SHCreateMemStream(bytes.as_ptr().add(offset), len as u32);
        if stream.is_null() {
            return null_mut();
        }
        let mut image: *mut GpImage = null_mut();
        let status = GdipLoadImageFromStream(stream, &mut image);
        // IStream::Release
        let vtable = *(stream as *const *const *const c_void);
        let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtable.add(2));
        release(stream);
        if status == 0 {
            image
        } else {
            null_mut()
        }
    }
}

fn background_brush() -> HBRUSH {
    use std::sync::OnceLock;
    static BRUSH: OnceLock<isize> = OnceLock::new();
    *BRUSH.get_or_init(|| unsafe { CreateSolidBrush(to_colorref(BG)) } as isize) as HBRUSH
}

fn extract_icon(path: &[u16], size: i32) -> Option<HICON> {
    let mut icon: HICON = null_mut();
    let count = unsafe {
        PrivateExtractIconsW(
            path.as_ptr(),
            0,
            size,
            size,
            &mut icon,
            null_mut(),
            1,
            0,
        )
    };
    if count == 0 || icon.is_null() {
        None
    } else {
        Some(icon)
    }
}

fn apply_window_chrome(hwnd: HWND) {
    unsafe {
        let round = DWMWCP_ROUND;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            &round as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
        let dark: i32 = 0;
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            &dark as *const _ as *const c_void,
            size_of::<i32>() as u32,
        );
        let caption = to_colorref(BG);
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR as u32,
            &caption as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
        let text = to_colorref(TEXT);
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR as u32,
            &text as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
        let border = to_colorref(BORDER);
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            &border as *const _ as *const c_void,
            size_of::<u32>() as u32,
        );
    }
}

pub fn run(uninstall: bool) -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let mut startup: GdiplusStartupInput = unsafe { zeroed() };
    startup.GdiplusVersion = 1;
    let mut token = 0usize;
    let status = unsafe { GdiplusStartup(&mut token, &startup, null_mut()) };
    if status != 0 {
        return Err(anyhow!(crate::locale::localize(
            "GDI+ başlatılamadı",
            "GDI+ could not be started",
        )));
    }

    let result = unsafe { create_window(uninstall) };
    unsafe {
        GdiplusShutdown(token);
    }
    result
}

unsafe fn create_window(uninstall: bool) -> Result<()> {
    let instance = GetModuleHandleW(null());
    let class_name = wide(CLASS_NAME);
    let mut wc: WNDCLASSEXW = zeroed();
    wc.cbSize = size_of::<WNDCLASSEXW>() as u32;
    wc.style = (CS_HREDRAW | CS_VREDRAW) as WNDCLASS_STYLES;
    wc.lpfnWndProc = Some(wndproc);
    wc.hInstance = instance;
    wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
    wc.hbrBackground = background_brush();
    wc.lpszClassName = class_name.as_ptr();
    if RegisterClassExW(&wc) == 0 {
        return Err(anyhow!(crate::locale::localize(
            "Kurulum penceresi kaydedilemedi",
            "could not register the setup window",
        )));
    }

    let dpi = GetDpiForSystem().max(96);
    let scale = dpi as f32 / 96.0;
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let exstyle = WS_EX_APPWINDOW;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: (LOGICAL_W * scale).round() as i32,
        bottom: (LOGICAL_H * scale).round() as i32,
    };
    AdjustWindowRectExForDpi(&mut rect, style, 0, exstyle, dpi);

    let mut work: RECT = zeroed();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work as *mut _ as *mut c_void, 0);
    if work.right <= work.left || work.bottom <= work.top {
        work = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
    }

    let window_w = rect.right - rect.left;
    let window_h = rect.bottom - rect.top;
    let x = work.left + ((work.right - work.left) - window_w).max(0) / 2;
    let y = work.top + ((work.bottom - work.top) - window_h).max(0) / 2;

    let title = wide(if uninstall {
        crate::locale::localize("YouTube Music Kaldırma", "YouTube Music Uninstall")
    } else {
        crate::locale::localize("YouTube Music Kurulumu", "YouTube Music Setup")
    });

    let hwnd = CreateWindowExW(
        exstyle,
        class_name.as_ptr(),
        title.as_ptr(),
        style,
        x,
        y,
        window_w,
        window_h,
        null_mut(),
        null_mut(),
        instance,
        null(),
    );
    if hwnd.is_null() {
        return Err(anyhow!(crate::locale::localize(
            "Kurulum penceresi oluşturulamadı",
            "could not create the setup window",
        )));
    }

    let state = Box::new(AppState::new(hwnd, uninstall));
    SetWindowLongPtrW(
        hwnd,
        GWLP_USERDATA,
        Box::into_raw(state) as isize,
    );

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if !state_ptr.is_null() {
        let title = wide((*state_ptr).window_title());
        SetWindowTextW(hwnd, title.as_ptr());
    }

    apply_window_chrome(hwnd);
    // Paint once while still hidden so the first frame the user sees is the
    // finished layout, never a blank white window.
    RedrawWindow(
        hwnd,
        null(),
        null_mut(),
        RDW_ERASE | RDW_INVALIDATE | RDW_UPDATENOW,
    );
    ShowWindow(hwnd, SW_SHOW);
    UpdateWindow(hwnd);
    SetFocus(hwnd);

    let mut message: MSG = zeroed();
    let result = loop {
        let code = GetMessageW(&mut message, null_mut(), 0, 0);
        if code <= 0 {
            break code;
        }
        TranslateMessage(&message);
        DispatchMessageW(&message);
    };
    let _ = result;
    Ok(())
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_DESTROY {
        let pointer = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
        if !pointer.is_null() {
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
            drop(Box::from_raw(pointer));
        }
        KillTimer(hwnd, TIMER_ID);
        PostQuitMessage(0);
        return 0;
    }

    let state_ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut AppState;
    if state_ptr.is_null() {
        return DefWindowProcW(hwnd, message, wparam, lparam);
    }
    let state = &mut *state_ptr;

    match message {
        WM_PAINT => {
            state.paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            state.close(hwnd);
            0
        }
        WM_APP_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_KEYDOWN => {
            state.key_down(hwnd, wparam as u16);
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_position(lparam);
            state.mouse_down(hwnd, x, y);
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_position(lparam);
            state.mouse_up(hwnd, x, y);
            0
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_position(lparam);
            state.mouse_move(hwnd, x, y);
            0
        }
        WM_MOUSELEAVE => {
            state.mouse_leave(hwnd);
            0
        }
        WM_CAPTURECHANGED => {
            state.pressed = Control::None;
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_TIMER => {
            state.on_timer(hwnd);
            0
        }
        WM_SETCURSOR => {
            if ((lparam as u32) & 0xFFFF) == HTCLIENT && state.hover_clickable() {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                1
            } else {
                DefWindowProcW(hwnd, message, wparam, lparam)
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_DPICHANGED => {
            state.on_dpi_changed(hwnd, wparam, lparam);
            0
        }
        WM_PROGRESS => {
            state.on_progress(wparam as u8, lparam as u8);
            windows_sys::Win32::Graphics::Gdi::InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_DONE => {
            state.on_done(hwnd, wparam != 0);
            0
        }
        _ => DefWindowProcW(hwnd, message, wparam, lparam),
    }
}

fn mouse_position(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam & 0xFFFF) as u16 as i16 as f32;
    let y = ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32;
    (x, y)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn fatal_error(message: &str) {
    let text = wide(message);
    let caption = wide(crate::locale::localize("YTMusic Kurulumu", "YTMusic Setup"));
    unsafe {
        MessageBoxW(
            null_mut(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
