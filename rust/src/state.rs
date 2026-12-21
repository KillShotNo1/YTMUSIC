//! Global application state shared across CEF and Win32 message loops.

use std::sync::atomic::AtomicBool;
use std::sync::Mutex;
use std::sync::OnceLock;

use crate::settings::{self, AppConfig, HotkeyConfig};
use crate::update::Version;
use serde::{Deserialize, Serialize};

#[derive(Debug, Default)]
pub struct AppState {
    pub config: AppConfig,
    pub hotkeys: HotkeyConfig,
    pub window_settings: WindowSettings,
    pub playback_state: PlaybackState,
    /// Version downloaded and waiting for a restart.
    pub pending_update: Option<Version>,
    pub minimized_to_tray: AtomicBool,
}

#[derive(Debug, Clone, Default)]
pub struct WindowSettings {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct PlaybackState {
    pub url: String,
    pub position_seconds: f64,
}

pub fn init_state() -> &'static Mutex<AppState> {
    static STATE: OnceLock<Mutex<AppState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(AppState::default()))
}

/// Load persisted settings into the shared state. Call once at startup.
pub fn load_settings() {
    with_state(|s| {
        s.config = settings::load_app_config();
        s.hotkeys = settings::load_hotkeys();
        s.playback_state = settings::load_playback();
    });
}

pub fn with_state<R>(f: impl FnOnce(&mut AppState) -> R) -> R {
    let state = init_state();
    let mut guard = state.lock().expect("state mutex locked");
    f(&mut *guard)
}

pub fn with_state_ref<R>(f: impl FnOnce(&AppState) -> R) -> R {
    let state = init_state();
    let guard = state.lock().expect("state mutex locked");
    f(&*guard)
}

pub fn clamp(val: f64, min: f64, max: f64) -> f64 {
    val.max(min).min(max)
}

pub fn format_seconds(pos: f64) -> String {
    let total = pos.round() as u32;
    let min = total / 60;
    let sec = total % 60;
    format!("{:02}:{:02}", min, sec)
}
