//! Launcher: lives in the root folder next to the `app-<version>` folders. It starts the
//! newest app version and removes old versions once nothing is running. It shows no
//! window of its own: the main app window opens directly with the page.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS,
};
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IsIconic, IsWindowVisible,
    SetForegroundWindow, ShowWindow, SW_RESTORE, SW_SHOW,
};

const SHELL_CLASS: &str = "YTMusicShellWindow";
const MUTEX_NAME: &str = r"Local\YouTubeMusicDesktopMutex";
const SHOW_EVENT_NAME: &str = r"Local\YouTubeMusicDesktopShow";
const APP_EXE: &str = "YTMusic.exe";
const LAUNCHER_ENV: &str = "YTM_LAUNCHED_FROM_LAUNCHER";
const WAIT_FOR_EXIT: Duration = Duration::from_secs(20);

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `app-<version>` folders, newest first. Only folders that contain the exe count.
fn installed_versions(root: &Path) -> Vec<(Vec<u32>, PathBuf)> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut found: Vec<(Vec<u32>, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_string_lossy().to_string();
            let text = name.strip_prefix("app-")?;
            if text.ends_with(".partial") || !path.join(APP_EXE).exists() {
                return None;
            }
            let parts: Option<Vec<u32>> = text.split('.').map(|p| p.parse().ok()).collect();
            Some((parts?, path))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0));
    found
}

/// True while another copy of the app holds the single-instance mutex.
fn app_instance_running() -> bool {
    let name = wide(MUTEX_NAME);
    unsafe { SetLastError(0) };
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    let error = unsafe { GetLastError() };
    if !handle.is_null() {
        unsafe { CloseHandle(handle) };
    }
    error == ERROR_ALREADY_EXISTS || (handle.is_null() && error == ERROR_ACCESS_DENIED)
}

/// Ask the running app to restore and focus its window. The event is the same
/// one the app's second-instance listener waits on.
fn signal_running_app() {
    let class = wide(SHELL_CLASS);
    let window = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if !window.is_null() {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(window, &mut pid) };
        unsafe { AllowSetForegroundWindow(pid) };
        if unsafe { IsIconic(window) } != 0 {
            unsafe { ShowWindow(window, SW_RESTORE) };
        } else {
            unsafe { ShowWindow(window, SW_SHOW) };
        }
        unsafe { SetForegroundWindow(window) };
    }

    let name = wide(SHOW_EVENT_NAME);
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if !event.is_null() {
        unsafe {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}

fn wait_for_app_exit(timeout: Duration) {
    let start = Instant::now();
    while app_instance_running() && start.elapsed() < timeout {
        thread::sleep(Duration::from_millis(100));
    }
}

/// Remove older `app-*` folders and partial downloads. Only runs when no app is running.
fn remove_old_versions(root: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("app-") || path == keep {
            continue;
        }
        let _ = fs::remove_dir_all(&path);
    }
}

/// True once the app's main window exists and is visible.
fn app_is_visible() -> bool {
    let class = wide(SHELL_CLASS);
    let window = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    !window.is_null() && unsafe { IsWindowVisible(window) } != 0
}

fn main() {
    // A shortcut press while the app is already running must only bring the
    // existing window forward. Never spawn a second app instance.
    if app_is_visible() || app_instance_running() {
        signal_running_app();
        return;
    }

    let after_exit = std::env::args().any(|a| a == "--after-exit");
    let root = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));

    // After an "update now", the old process may still be shutting down.
    if after_exit {
        wait_for_app_exit(WAIT_FOR_EXIT);
    }

    let versions = installed_versions(&root);
    if let Some((_, newest)) = versions.first() {
        if !app_instance_running() {
            remove_old_versions(&root, newest);
        }
        let _ = Command::new(newest.join(APP_EXE))
            .current_dir(newest)
            .env(LAUNCHER_ENV, "1")
            .spawn();
    }
}
