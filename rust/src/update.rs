//! Discord-style updates.
//!
//! Layout under `%LOCALAPPDATA%\YTMDesktop`:
//!   YTMusicLauncher.exe      the only shortcut target; starts the newest `app-*` folder
//!   app-<version>\           one folder per installed version (YTMusic.exe, CEF runtime)
//!
//! The running app downloads a new version into `app-<new>` in the background. The
//! launcher starts that folder on the next launch, or immediately when the user picks
//! "update now" in the tray menu. Older folders are removed once nothing is running from them.

use std::fmt;
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};

use crate::settings::{self, AppConfig};

const VERSION_URL: &str = "https://raw.githubusercontent.com/KillShotNo1/YTMUSIC/main/version.txt";
const SETUP_URL: &str = "https://github.com/KillShotNo1/YTMUSIC/releases/latest/download/YouTubeMusic_Setup.exe";
const SETUP_NAME: &str = "YouTubeMusic_Setup.exe";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Release asset holding the app files (YTMusic.exe, CEF runtime) at its top level.
pub const APP_EXE: &str = "YTMusic.exe";
pub const LAUNCHER_EXE: &str = "YTMusicLauncher.exe";
const MIN_SETUP_BYTES: u64 = 1_000_000;
const USER_AGENT: &str = concat!("YTMusic/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self {
            major: 0,
            minor: 0,
            patch: 0,
        })
    }

    /// Accepts "1.0.2", "v1.0.2", quoted text and trailing words.
    pub fn parse(text: &str) -> Option<Self> {
        let trimmed = text
            .trim()
            .trim_matches(|c: char| c == '"' || c == '\'' || c == '`');
        let trimmed = trimmed
            .strip_prefix(|c: char| c == 'v' || c == 'V')
            .unwrap_or(trimmed);
        let first = trimmed.split_whitespace().next()?;

        let mut parts = first.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next().unwrap_or("0").parse().ok()?;
        let patch = parts.next().unwrap_or("0").parse().ok()?;
        Some(Self { major, minor, patch })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `%LOCALAPPDATA%\YTMDesktop`, the folder that holds the launcher and all `app-*` folders.
pub fn root_dir() -> PathBuf {
    crate::app_data_dir().unwrap_or_else(|| PathBuf::from("."))
}

/// Reads the latest version from version.txt in the repository.
pub fn fetch_latest() -> Result<Version, String> {
    let body = ureq::get(VERSION_URL)
        .set("User-Agent", USER_AGENT)
        .timeout(Duration::from_secs(8))
        .call()
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;

    let line = body.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    Version::parse(line).ok_or_else(|| "update information is unavailable".to_string())
}

/// Manual check for a settings screen: `Ok(Some(v))` when a newer version exists.
pub fn check_now() -> Result<Option<Version>, String> {
    let latest = fetch_latest()?;
    Ok(if latest > Version::current() { Some(latest) } else { None })
}

/// Product version (major.minor.build) of a file's version resource.
fn product_version(path: &Path) -> Option<Version> {
    let file = wide(&path.to_string_lossy());
    let mut handle = 0u32;
    let size = unsafe { GetFileVersionInfoSizeW(file.as_ptr(), &mut handle) };
    if size == 0 {
        return None;
    }

    let mut data = vec![0u8; size as usize];
    let ok = unsafe {
        GetFileVersionInfoW(file.as_ptr(), 0, size, data.as_mut_ptr() as *mut std::ffi::c_void)
    };
    if ok == 0 {
        return None;
    }

    let root = wide("\\");
    let mut buffer: *mut std::ffi::c_void = std::ptr::null_mut();
    let mut length = 0u32;
    let ok = unsafe {
        VerQueryValueW(
            data.as_ptr() as *const std::ffi::c_void,
            root.as_ptr(),
            &mut buffer,
            &mut length,
        )
    };
    if ok == 0 || buffer.is_null() || length < 24 {
        return None;
    }

    // VS_FIXEDFILEINFO: the product version is the 5th and 6th DWORDs.
    let info = buffer as *const u32;
    let ms = unsafe { *info.add(4) };
    let ls = unsafe { *info.add(5) };
    Some(Version {
        major: ms >> 16,
        minor: ms & 0xffff,
        patch: ls >> 16,
    })
}

/// Set when the user asked to restart into the new version (the setup then starts the app again).
static RELAUNCH: AtomicBool = AtomicBool::new(false);

/// Download the setup program into `Update\` next to the app. It is only run after the app
/// closes, so the running session is not interrupted.
fn download_setup(latest: Version) -> Result<PathBuf, String> {
    let root = root_dir();
    let update_dir = root.join("Update");
    fs::create_dir_all(&update_dir).map_err(|e| e.to_string())?;

    let setup = update_dir.join(SETUP_NAME);
    let temp = update_dir.join(format!("{SETUP_NAME}.downloading"));
    let _ = fs::remove_file(&temp);

    let mut reader = ureq::get(SETUP_URL)
        .set("User-Agent", USER_AGENT)
        .timeout(Duration::from_secs(900))
        .call()
        .map_err(|e| e.to_string())?
        .into_reader();
    {
        let mut file = File::create(&temp).map_err(|e| e.to_string())?;
        io::copy(&mut reader, &mut file).map_err(|e| e.to_string())?;
    }

    let size = fs::metadata(&temp).map(|m| m.len()).unwrap_or(0);
    if size < MIN_SETUP_BYTES {
        let _ = fs::remove_file(&temp);
        return Err("downloaded setup is too small".to_string());
    }
    // Never run an older setup just because version.txt was bumped before the release.
    if let Some(found) = product_version(&temp) {
        if found < latest {
            let _ = fs::remove_file(&temp);
            return Err("downloaded setup is older than the announced version".to_string());
        }
    }

    let _ = fs::remove_file(&setup);
    fs::rename(&temp, &setup).map_err(|e| e.to_string())?;
    Ok(setup)
}

/// The downloaded setup, if it is newer than the running app.
fn staged_setup() -> Option<PathBuf> {
    let setup = root_dir().join("Update").join(SETUP_NAME);
    if !setup.exists() {
        return None;
    }
    match product_version(&setup) {
        Some(found) if found <= Version::current() => {
            // Already installed (or older): drop it so it is not run again.
            let _ = fs::remove_file(&setup);
            None
        }
        _ => Some(setup),
    }
}

/// Runs on a background thread at startup. Returns the version that is downloaded and waiting
/// to be installed, or `None` when there is nothing new. The running app is not touched.
pub fn auto_update_on_start(config: &mut AppConfig) -> Option<Version> {
    if !config.auto_update {
        return None;
    }

    let latest = fetch_latest().ok()?;
    if latest <= Version::current() {
        return None;
    }

    if staged_setup().is_some() {
        return Some(latest);
    }

    config.last_update_attempt = Some(latest.to_string());
    let _ = settings::save_app_config(config);

    match download_setup(latest) {
        Ok(_) => Some(latest),
        Err(_) => None,
    }
}

/// "Update now" from the tray: the app closes, the setup installs, and the app starts again.
pub fn restart_to_update() -> bool {
    if staged_setup().is_none() {
        return false;
    }
    RELAUNCH.store(true, Ordering::SeqCst);
    true
}

/// Called after the app has fully closed. Starts the downloaded setup silently in the background.
pub fn install_staged_after_exit() {
    let Some(setup) = staged_setup() else {
        return;
    };
    let mut command = Command::new(setup);
    command.arg("/silent");
    if !RELAUNCH.load(Ordering::SeqCst) {
        command.arg("/norun");
    }
    let _ = command
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}
