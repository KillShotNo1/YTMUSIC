//! Account logout and playback memory.
//!
//! Logout clears only the browser's cookies (the sign-in). The last track and its position
//! are kept in their own settings file, so they survive logout, updates and restarts.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use cef::rc::Rc as _;
use cef::{
    DeleteCookiesCallback, ImplCookieManager, ImplDeleteCookiesCallback, WrapDeleteCookiesCallback,
};
use serde::Deserialize;

use crate::settings;
use crate::state;

const WATCH_PREFIX: &str = "https://music.youtube.com/watch?v=";
/// Positions are saved at most this often while the track stays the same.
const SAVE_EVERY: Duration = Duration::from_secs(30);

static RESTORE_PENDING: AtomicBool = AtomicBool::new(false);
static LAST_SAVE: Mutex<Option<Instant>> = Mutex::new(None);

#[derive(Deserialize)]
struct Report {
    url: String,
    pos: f64,
}

/// Call once after `state::load_settings`. Decides whether the saved track is resumed.
pub fn init() {
    let saved = state::with_state_ref(|s| s.playback_state.clone());
    if saved.url.starts_with(WATCH_PREFIX) && saved.position_seconds >= 5.0 {
        RESTORE_PENDING.store(true, Ordering::SeqCst);
    }
}

/// The saved track to open on startup, if any.
pub fn startup_track() -> Option<String> {
    if !RESTORE_PENDING.load(Ordering::SeqCst) {
        return None;
    }
    state::with_state_ref(|s| Some(s.playback_state.url.clone()))
}

/// Position to seek to once, after the first page load of the resumed track.
pub fn take_restore_position() -> Option<f64> {
    if RESTORE_PENDING.swap(false, Ordering::SeqCst) {
        Some(state::with_state_ref(|s| s.playback_state.position_seconds))
    } else {
        None
    }
}

/// Handle a `__YTM_PLAYBACK__:` message from the page (sent every few seconds while a track plays).
pub fn report(json: &str) {
    let Ok(report) = serde_json::from_str::<Report>(json) else {
        return;
    };
    if !report.url.starts_with(WATCH_PREFIX) || !report.pos.is_finite() || report.pos < 0.0 {
        return;
    }

    let track_changed = state::with_state(|s| {
        let changed = s.playback_state.url != report.url;
        s.playback_state.url = report.url.clone();
        s.playback_state.position_seconds = report.pos;
        changed
    });

    let due = match LAST_SAVE.lock() {
        Ok(last) => last.map_or(true, |t| t.elapsed() >= SAVE_EVERY),
        Err(_) => false,
    };
    if track_changed || due {
        save_now();
    }
}

/// Write the current track and position to disk.
pub fn save_now() {
    let playback = state::with_state_ref(|s| s.playback_state.clone());
    if playback.url.is_empty() {
        return;
    }
    let _ = settings::save_playback(&playback);
    if let Ok(mut last) = LAST_SAVE.lock() {
        *last = Some(Instant::now());
    }
}

// Called on the CEF UI thread once every cookie has been removed.
cef::wrap_delete_cookies_callback! {
    struct SignOutCallback {}
    impl DeleteCookiesCallback {
        fn on_complete(&self, _num_deleted: i32) {
            crate::shell::on_signed_out();
        }
    }
}

/// Remove every cookie (the Google sign-in). Once the deletion completes, the shell
/// reloads the home page and the app is signed out. Settings, the last track, its
/// position and the cache stay untouched.
pub fn clear_sign_in() -> bool {
    let Some(manager) = cef::cookie_manager_get_global_manager(None) else {
        return false;
    };
    let mut callback = SignOutCallback::new();
    let queued = manager.delete_cookies(None, None, Some(&mut callback)) != 0;
    if queued {
        // Queue the flush right behind the deletion so the removal survives a restart.
        let _ = manager.flush_store(None);
    }
    queued
}
