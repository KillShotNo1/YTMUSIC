//! Global media hotkeys via `RegisterHotKey`. They work while the app is in the background.
//!
//! Only combinations that include a modifier (or a plain function key) are ever
//! registered globally, so a stale or hand-edited config can never swallow normal
//! typing such as a plain `M` key while the app is open.

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};

use crate::settings::HotkeyConfig;

pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CONTROL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;
pub const ALL_MODIFIERS: u32 = MOD_ALT | MOD_CONTROL | MOD_SHIFT | MOD_WIN;

const ID_PLAY_PAUSE: i32 = 1;
const ID_NEXT: i32 = 2;
const ID_PREVIOUS: i32 = 3;
const ID_MUTE: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    PlayPause,
    Next,
    Previous,
    Mute,
}

/// A plain key (no modifier) is only allowed for function keys F1-F24.
pub fn is_function_key(key: u32) -> bool {
    (0x70..=0x87).contains(&key)
}

/// True when this combination can be registered as a global hotkey without
/// stealing ordinary key presses from other programs.
pub fn is_safe_combination(modifiers: u32, key: u32) -> bool {
    if key == 0 {
        return false;
    }
    (modifiers & ALL_MODIFIERS) != 0 || is_function_key(key)
}

/// Register all configured hotkeys for `window`. Entries with a zero key or an
/// unsafe (modifier-less) combination are skipped. A key already taken by
/// another program simply fails to register.
pub fn register(window: HWND, config: &HotkeyConfig) {
    unregister(window);

    let entries = [
        (ID_PLAY_PAUSE, config.play_pause_mod, config.play_pause_vk),
        (ID_NEXT, config.next_mod, config.next_vk),
        (ID_PREVIOUS, config.prev_mod, config.prev_vk),
        (ID_MUTE, config.mute_mod, config.mute_vk),
    ];

    for (id, modifiers, key) in entries {
        let modifiers = modifiers & ALL_MODIFIERS;
        if !is_safe_combination(modifiers, key) {
            continue;
        }
        unsafe { RegisterHotKey(window, id, modifiers | MOD_NOREPEAT, key) };
    }
}

pub fn unregister(window: HWND) {
    if window.is_null() {
        return;
    }
    for id in [ID_PLAY_PAUSE, ID_NEXT, ID_PREVIOUS, ID_MUTE] {
        unsafe { UnregisterHotKey(window, id) };
    }
}

/// Map the `WM_HOTKEY` wparam (the hotkey id) to an action.
pub fn action_for(id: usize) -> Option<Action> {
    match id as i32 {
        ID_PLAY_PAUSE => Some(Action::PlayPause),
        ID_NEXT => Some(Action::Next),
        ID_PREVIOUS => Some(Action::Previous),
        ID_MUTE => Some(Action::Mute),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_letters_and_space_are_never_global_hotkeys() {
        for key in [b'M' as u32, b'E' as u32, b'Q' as u32, 0x20, 0x41, 0x30] {
            assert!(!is_safe_combination(0, key));
        }
        assert!(!is_safe_combination(0, 0)); // no key is never registered
        assert!(!is_safe_combination(0, 0x5A)); // plain Z
        assert!(is_safe_combination(0, 0x7A)); // F11
        assert!(is_safe_combination(0, 0x70)); // F1
        assert!(is_safe_combination(0, 0x7B)); // F12
        assert!(is_safe_combination(0, 0x87)); // F24
        assert!(!is_safe_combination(0, 0x88)); // beyond F24
        assert!(is_safe_combination(MOD_ALT, b'M' as u32));
        assert!(is_safe_combination(MOD_CONTROL | MOD_SHIFT, b'M' as u32));
    }

    #[test]
    fn sanitize_disables_unsafe_plain_bindings_and_keeps_valid_ones() {
        let mut config = HotkeyConfig::default();
        assert!(!config.sanitize());
        assert_eq!(config.mute_mod, MOD_ALT);
        assert_eq!(config.mute_vk, b'M' as u32);

        // A stale plain-M binding is turned off instead of blocking typing.
        config.mute_mod = 0;
        config.mute_vk = b'M' as u32;
        // Unknown modifier bits are stripped; plain function keys stay valid.
        config.next_mod = 0x40;
        config.next_vk = 0x77; // F8
        config.prev_mod = 0;
        config.prev_vk = 0x200; // invalid key code
        assert!(config.sanitize());
        assert_eq!((config.mute_mod, config.mute_vk), (0, 0));
        assert_eq!((config.next_mod, config.next_vk), (0, 0x77));
        assert_eq!((config.prev_mod, config.prev_vk), (0, 0));
        assert_eq!((config.play_pause_mod, config.play_pause_vk), (MOD_ALT, 0x20));
        assert!(!config.sanitize());
    }
}
