//! Main entry point for the YTMusic Rust application.
//!
//! Follows the cef-rs `cefsimple` pattern: dispatches CEF child processes
//! first, then initializes the browser process and runs the CEF message loop.

#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![allow(dead_code)]

mod app;
mod client;
mod help;
mod hotkeys;
mod config;
mod i18n;
mod locale;
mod render;
mod scripts;
mod secure_store;
mod session;
mod settings;
mod settings_ui;
mod shell;
mod single_instance;
mod state;
mod tray;
mod update;
mod util;

use cef::*;
use std::path::PathBuf;
use std::thread;
use windows_sys::Win32::Foundation::{FARPROC, HMODULE};
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

fn main() {
    // CEF spawns helper processes (renderer, GPU, ...) by re-launching this
    // executable with a `--type=...` switch. Dispatch those before doing any
    // browser-process work.
    let _ = api_hash(sys::CEF_API_VERSION_LAST, 0);

    let args = cef::args::Args::new();
    let Some(cmd_line) = args.as_cmd_line() else {
        return;
    };

    let type_switch = CefString::from("type");
    let is_browser_process = cmd_line.has_switch(Some(&type_switch)) != 1;

    let child_exit = execute_process(Some(args.as_main_args()), None, std::ptr::null_mut());
    if !is_browser_process {
        std::process::exit(child_exit.max(0));
    }

    // The launcher normally starts the app. A direct start (for example a
    // pinned taskbar shortcut) is handed to the installed launcher instead of
    // being ignored, so the newest version and single instance still win.
    if std::env::var("YTM_LAUNCHED_FROM_LAUNCHER").as_deref() != Ok("1") {
        delegate_to_launcher();
        return;
    }

    // Configure the process before CEF creates any windows.
    util::set_dpi_awareness();
    enable_dark_menus();

    // Only one copy may run. A second launch wakes the running window and exits.
    let instance = match single_instance::acquire() {
        single_instance::Role::First(instance) => instance,
        single_instance::Role::Second => return,
    };

    // If this process is killed hard ("End task"), take every CEF helper with it.
    keep_children_in_job();

    // Keep every runtime/cache/profile file under `data\` and move leftovers
    // from older versions into it, so the install folder stays tidy.
    let profile_dir = prepare_profile_dir();

    state::load_settings();
    // Keep the Windows sign-in entry in sync with the saved preference. The
    // installer also registers it, so a fresh install starts with Windows.
    util::set_autorun(state::with_state_ref(|s| s.config.start_with_windows));
    session::init();

    let mut settings = Settings {
        no_sandbox: 1,
        persist_session_cookies: 1,
        ..Default::default()
    };
    settings.log_severity = if cfg!(debug_assertions) {
        LogSeverity::INFO
    } else {
        LogSeverity::DISABLE
    };
    // Never create log files next to the app; send any CEF log output to NUL.
    settings.log_file = CefString::from("NUL");

    // Match the Windows display language so YouTube Music opens in the same
    // language instead of always defaulting to English.
    let locale = config::cef_locale();
    let accept_language = config::accept_language();
    settings.locale = CefString::from(locale.as_str());
    settings.accept_language_list = CefString::from(accept_language.as_str());

    if let Some(data_dir) = profile_dir {
        let cache_dir = data_dir.join("Cache");
        let _ = std::fs::create_dir_all(&cache_dir);
        let cache = cache_dir.to_string_lossy().to_string();
        settings.cache_path = CefString::from(cache.as_str());
        let root = data_dir.to_string_lossy().to_string();
        settings.root_cache_path = CefString::from(root.as_str());
    }

    let mut app = app::YtmApp::new();

    let initialized = initialize(
        Some(args.as_main_args()),
        Some(&settings),
        Some(&mut app),
        std::ptr::null_mut(),
    );

    if initialized != 1 {
        // CEF failed to initialize; there is nothing to run.
        shutdown();
        std::process::exit(1);
    }

    // Taskbar / media-card identity for the installed app.
    util::set_app_user_model_id();

    // CEF appends " - Chromium" to the native caption after every page title
    // change; keep the window branded as YTMusic instead.
    util::start_window_branding();

    // A second launch asks the running window to come forward.
    single_instance::spawn_show_listener(&instance, shell::restore);

    start_auto_update();

    // Blocks until the last browser window is closed (see the life-span
    // handler, which calls `quit_message_loop`).
    run_message_loop();

    shutdown();
    update::install_staged_after_exit();
    std::process::exit(0);
}

/// Start the installed launcher for a direct app start and exit. Only applies
/// inside an installed `app-<version>\` folder; development builds keep the
/// old silent return.
fn delegate_to_launcher() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let Some(app_dir) = exe.parent() else {
        return;
    };
    let versioned = app_dir
        .file_name()
        .map(|name| name.to_string_lossy().starts_with("app-"))
        .unwrap_or(false);
    if !versioned {
        return;
    }
    let Some(root) = app_dir.parent() else {
        return;
    };
    let launcher = root.join("YTMusicLauncher.exe");
    if launcher.exists() {
        let _ = std::process::Command::new(launcher).spawn();
    }
}

/// Put the browser process into a job object with "kill on job close". CEF's
/// renderer and GPU helpers inherit the job, so even a forced termination from
/// Task Manager cannot leave background processes behind.
fn keep_children_in_job() {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    static JOB: OnceLock<isize> = OnceLock::new();
    let _ = JOB.get_or_init(|| unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return 0;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let configured = SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const c_void,
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        if configured == 0 || AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
            CloseHandle(job);
            return 0;
        }
        job as isize
    });
}

/// Checks for a newer release in the background. If the installer starts,
/// the app closes so the installer can replace its files.
fn start_auto_update() {
    thread::spawn(|| {
        // Let CEF and the first page load finish before competing for CPU and
        // network with the background update check.
        thread::sleep(std::time::Duration::from_secs(10));
        let mut config = state::with_state_ref(|s| s.config.clone());
        let staged = update::auto_update_on_start(&mut config);
        state::with_state(|s| {
            s.config = config;
            s.pending_update = staged;
        });
        // The app keeps running; the new version starts on the next launch or via the tray menu.
        if let Some(version) = staged {
            let title = config::localize("YTMusic güncellemesi hazır", "YTMusic update ready");
            let version = version.to_string();
            let text = config::format_localized(
                "Sürüm {}, YTMusic yeniden başlatıldığında kurulacak.",
                "Version {} will be installed when you restart YTMusic.",
                &[version.as_str()],
            );
            tray::balloon(shell::hwnd(), title, &text);
        }
    });
}

/// `%LOCALAPPDATA%\YTMDesktop`, matching the installer's install directory.
pub fn app_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|base| base.join("YTMDesktop"))
}

/// Folder that holds the CEF profile, caches and `*.dat` settings.
pub fn profile_dir() -> PathBuf {
    let root = app_data_dir().unwrap_or_else(|| PathBuf::from("."));
    let data = root.join("data");
    let _ = std::fs::create_dir_all(&data);
    data
}

/// Create `data\` and move profile/cache/settings files from the install root
/// into it. Older versions mixed Chromium profile folders with the launcher.
fn prepare_profile_dir() -> Option<PathBuf> {
    let root = app_data_dir()?;
    let data = root.join("data");
    std::fs::create_dir_all(&data).ok()?;

    let entries = match std::fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(_) => return Some(data),
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        let path = entry.path();
        if lower == "data"
            || lower == "update"
            || lower == "ytmusiclauncher.exe"
            || lower.starts_with("app-")
        {
            continue;
        }
        if path.is_file() && lower.ends_with(".log") {
            let _ = std::fs::remove_file(&path);
            continue;
        }
        let dest = data.join(&name);
        if dest.exists() {
            if path.is_dir() {
                let _ = std::fs::remove_dir_all(&path);
            } else {
                let _ = std::fs::remove_file(&path);
            }
        } else {
            let _ = std::fs::rename(&path, &dest);
        }
    }
    Some(data)
}

/// Ask uxtheme for dark Windows menus (undocumented ordinals 135 and 136).
/// Does nothing on Windows versions that do not export them.
fn enable_dark_menus() {
    let name: Vec<u16> = "uxtheme.dll".encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let module: HMODULE = LoadLibraryW(name.as_ptr());
        if module.is_null() {
            return;
        }
        let set: FARPROC = GetProcAddress(module, 135usize as *const u8);
        let flush: FARPROC = GetProcAddress(module, 136usize as *const u8);
        if let Some(set) = set {
            let set_mode: extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            set_mode(1); // AllowDark: follow the Windows light/dark setting
        }
        if let Some(flush) = flush {
            let flush_menus: extern "system" fn() = std::mem::transmute(flush);
            flush_menus();
        }
    }
}
