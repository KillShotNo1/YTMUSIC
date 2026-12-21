//! Single-instance guard. A second launch wakes the running window and exits.

use std::iter::once;
use std::thread;

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, SetLastError, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, HANDLE,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, IsIconic, SetForegroundWindow,
    ShowWindow, SW_RESTORE, SW_SHOW,
};

const MUTEX_NAME: &str = r"Local\YouTubeMusicDesktopMutex";
const SHOW_EVENT_NAME: &str = r"Local\YouTubeMusicDesktopShow";
const SHELL_CLASS: &str = "YTMusicShellWindow";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(once(0)).collect()
}

/// Owns the mutex and show-event handles for the lifetime of the process.
pub struct Instance {
    mutex: HANDLE,
    event: HANDLE,
}

impl Drop for Instance {
    fn drop(&mut self) {
        unsafe {
            if !self.mutex.is_null() {
                CloseHandle(self.mutex);
            }
            if !self.event.is_null() {
                CloseHandle(self.event);
            }
        }
    }
}

pub enum Role {
    First(Instance),
    Second,
}

/// Returns `Role::First` for the primary instance. A secondary instance signals
/// the primary one to show itself and returns `Role::Second`.
pub fn acquire() -> Role {
    let mutex_name = wide(MUTEX_NAME);
    // Clear the last error so a stale ERROR_ALREADY_EXISTS from an unrelated
    // call cannot make a normal first launch look like a second one.
    unsafe { SetLastError(0) };
    let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr()) };
    let error = unsafe { GetLastError() };

    if !mutex.is_null() && error == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(mutex) };
        signal_running_instance();
        return Role::Second;
    }

    // A running copy at a different integrity level (for example, one started
    // as administrator) makes CreateMutexW fail with ERROR_ACCESS_DENIED. That
    // still means another copy owns the single-instance guard.
    if mutex.is_null() && error == ERROR_ACCESS_DENIED {
        signal_running_instance();
        return Role::Second;
    }

    // Older builds did not create the mutex. Fall back to the shell window so
    // they cannot be joined by a second window from this build.
    let class = wide(SHELL_CLASS);
    let existing = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if !existing.is_null() {
        if !mutex.is_null() {
            unsafe { CloseHandle(mutex) };
        }
        signal_running_instance();
        return Role::Second;
    }

    let event_name = wide(SHOW_EVENT_NAME);
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, event_name.as_ptr()) };
    Role::First(Instance { mutex, event })
}

fn signal_running_instance() {
    let class = wide(SHELL_CLASS);
    let window = unsafe { FindWindowW(class.as_ptr(), std::ptr::null()) };
    if !window.is_null() {
        // This process was just launched by the user, so it may hand foreground rights over.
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

    // The event also covers the tiny window between the mutex being acquired
    // and the shell window being created.
    let name = wide(SHOW_EVENT_NAME);
    let event = unsafe { CreateEventW(std::ptr::null(), 0, 0, name.as_ptr()) };
    if !event.is_null() {
        unsafe {
            SetEvent(event);
            CloseHandle(event);
        }
    }
}

/// Runs `on_show` on a background thread every time a second launch asks for the window.
pub fn spawn_show_listener(instance: &Instance, on_show: fn()) {
    let event = instance.event as isize;
    thread::spawn(move || loop {
        let result = unsafe { WaitForSingleObject(event as HANDLE, INFINITE) };
        if result != WAIT_OBJECT_0 {
            break;
        }
        on_show();
    });
}
