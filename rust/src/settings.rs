//! Persisted settings: app preferences and global hotkeys.
//! Field names are PascalCase so the stored data matches the C# version.

use crate::hotkeys::{is_safe_combination, ALL_MODIFIERS, MOD_ALT};
use crate::secure_store;
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct AppConfig {
    /// Install new versions automatically on startup.
    pub auto_update: bool,
    /// Last version an automatic update was attempted for (prevents retry loops).
    pub last_update_attempt: Option<String>,
    /// Notification-area hint shown only once.
    pub tray_hint_shown: bool,
    /// When the current list ends, continue with a playlist from the home page.
    pub auto_continue: bool,
    /// Start YTMusic automatically when the user signs in to Windows.
    pub start_with_windows: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            auto_update: true,
            last_update_attempt: None,
            tray_hint_shown: false,
            auto_continue: true,
            start_with_windows: true,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
pub struct HotkeyConfig {
    pub play_pause_mod: u32,
    pub play_pause_vk: u32,
    pub next_mod: u32,
    pub next_vk: u32,
    pub prev_mod: u32,
    pub prev_vk: u32,
    pub mute_mod: u32,
    pub mute_vk: u32,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            play_pause_mod: MOD_ALT,
            play_pause_vk: 0x20, // Space
            next_mod: MOD_ALT,
            next_vk: 0x45, // E
            prev_mod: MOD_ALT,
            prev_vk: 0x51, // Q
            mute_mod: MOD_ALT,
            mute_vk: 0x4D, // M
        }
    }
}

impl HotkeyConfig {
    /// Keep only supported modifier bits and turn any unsafe modifier-less
    /// binding (for example a plain `M`) into "Off", so a stale or edited
    /// config can never steal normal key presses while the app is open.
    /// Returns true when something was repaired.
    pub fn sanitize(&mut self) -> bool {
        let mut changed = false;
        let fields = [
            (&mut self.play_pause_mod, &mut self.play_pause_vk),
            (&mut self.next_mod, &mut self.next_vk),
            (&mut self.prev_mod, &mut self.prev_vk),
            (&mut self.mute_mod, &mut self.mute_vk),
        ];
        for (modifiers, key) in fields {
            let clean = *modifiers & ALL_MODIFIERS;
            if clean != *modifiers {
                *modifiers = clean;
                changed = true;
            }
            if *key > 0xFE {
                *modifiers = 0;
                *key = 0;
                changed = true;
            } else if *key != 0 && !is_safe_combination(clean, *key) {
                *modifiers = 0;
                *key = 0;
                changed = true;
            }
        }
        changed
    }
}

pub fn load_app_config() -> AppConfig {
    secure_store::load("settings").unwrap_or_default()
}

pub fn save_app_config(config: &AppConfig) -> io::Result<()> {
    secure_store::save("settings", config)
}

pub fn load_hotkeys() -> HotkeyConfig {
    let mut config: HotkeyConfig = secure_store::load("hotkeys").unwrap_or_default();
    if config.sanitize() {
        let _ = save_hotkeys(&config);
    }
    config
}

pub fn save_hotkeys(config: &HotkeyConfig) -> io::Result<()> {
    secure_store::save("hotkeys", config)
}

pub fn load_playback() -> crate::state::PlaybackState {
    secure_store::load("playback").unwrap_or_default()
}

pub fn save_playback(playback: &crate::state::PlaybackState) -> io::Result<()> {
    secure_store::save("playback", playback)
}
