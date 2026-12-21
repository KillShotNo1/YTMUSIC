//! YTMusic setup. One program for install, update, repair and uninstall.
//!
//! The payload (a zip appended to this exe) holds `YTMusicLauncher.exe` and an
//! `app-<version>\` folder. Depending on what is already installed:
//!   - nothing installed         -> install the payload
//!   - older version installed   -> update to the payload version, remove the old app folders
//!   - same version installed    -> repair: rewrite any missing or changed file
//!   - newer version installed   -> keep the installed app, refresh launcher and shortcuts
//! User data (settings, last track and position, cache) is never removed by an
//! install, update or repair.
//!
//! The graphical installer is the default. For automation:
//!   YTMusic_Setup.exe /silent          install, update or repair without prompts; never starts the app
//!   YTMusic_Setup.exe /silent /norun   same; /norun is accepted for compatibility
//!   YTMusic_Setup.exe /uninstall       show the uninstall screen
//!   YTMusic_Setup.exe /uninstall /silent  remove everything without prompts

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[path = "../../src/i18n.rs"]
mod i18n;
#[path = "../../src/locale.rs"]
mod locale;
mod ui;

use anyhow::{anyhow, Context, Result};
use std::env;
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::windows::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MAGIC: &[u8; 8] = b"YTMZIP01";
const FOOTER: u64 = 16;

const APP_ID: &str = "YTMusic";
const APP_DISPLAY: &str = "YTMusic";
const MEDIA_NAME: &str = "YTMusic";
const EXE_NAME: &str = "YTMusic.exe";
const LAUNCHER_NAME: &str = "YTMusicLauncher.exe";

/// Names used by older releases.
const LEGACY_EXE_NAMES: &[&str] = &[
    "YouTube Music.exe",
    "ytmusic.exe",
    "YTMusic.Browser.exe",
    "CefSharp.BrowserSubprocess.exe",
];

/// Registry Run values and uninstall/AppUserModelId keys from older releases.
const LEGACY_APP_IDS: &[&str] = &["YouTubeMusic", "YouTubeMusicDesktop"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    Install,
    Update,
    Repair,
    Keep,
}

/// Optional pieces of the installation.
#[derive(Debug, Clone, Copy)]
pub(crate) struct InstallOptions {
    pub desktop_shortcut: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            desktop_shortcut: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Phase {
    Preparing = 1,
    Extracting = 2,
    Registering = 3,
    Shortcuts = 4,
    Finishing = 5,
    Removing = 6,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Progress {
    pub percent: u8,
    pub phase: Phase,
}

pub(crate) struct InstallOutcome {
    #[allow(dead_code)]
    pub version: String,
    #[allow(dead_code)]
    pub mode: Mode,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a.eq_ignore_ascii_case(flag));
    let silent = has("/silent") || has("--silent") || has("/S");
    let uninstall = has("/uninstall") || has("--uninstall");

    if silent {
        let result = if uninstall {
            uninstall_with(|_| {}).map(|_| ())
        } else {
            // Never start the app during setup; Windows starts it at sign-in.
            run_install(InstallOptions::default(), |_| {}).map(|_| ())
        };
        if let Err(e) = result {
            log_error(&format!("{e:#}"));
            std::process::exit(1);
        }
        return;
    }

    if let Err(e) = ui::run(uninstall) {
        ui::fatal_error(&format!("{e:#}"));
        std::process::exit(1);
    }
}

fn log_error(message: &str) {
    let _ = fs::write(
        env::temp_dir().join("YTMusicSetup.log"),
        format!("{message}\n"),
    );
}

/// Install, update or repair. Setup never launches the app; Windows starts it at sign-in.
pub(crate) fn run_install<F: FnMut(Progress)>(
    options: InstallOptions,
    report: F,
) -> Result<InstallOutcome> {
    let mut report = report;
    report(Progress {
        percent: 2,
        phase: Phase::Preparing,
    });

    let dir = install_dir()?;
    let mut zip = open_payload()?;
    let payload_app = payload_app_folder(&mut zip)?;
    let installed = installed_app_folder(&dir);
    let mode = match &installed {
        None => Mode::Install,
        Some((installed_v, _)) if installed_v < &payload_app.0 => Mode::Update,
        Some((installed_v, _)) if installed_v == &payload_app.0 => Mode::Repair,
        Some(_) => Mode::Keep,
    };

    // Running files cannot be replaced. The app is closed for install, update and repair.
    kill_app();
    fs::create_dir_all(&dir).with_context(|| {
        let path = dir.display().to_string();
        locale::format_localized("oluşturulurken hata: {}", "creating {}", &[path.as_str()])
    })?;
    // Move Chromium/profile files from the old flat layout into `data\` so
    // updates keep the login and the install root stays clean.
    migrate_legacy_data(&dir);

    match mode {
        Mode::Install | Mode::Update => {
            clean_stale_entries(&dir, &mut zip);
            extract_payload(&mut zip, &dir, &mut report)?;
        }
        Mode::Repair => repair_files(&dir, &mut zip, &payload_app.1, &mut report)?,
        Mode::Keep => {}
    }

    report(Progress {
        percent: 93,
        phase: Phase::Registering,
    });

    let app_dir = newest_app_dir(&dir)?;
    let exe = app_dir.join(EXE_NAME);
    let launcher = dir.join(LAUNCHER_NAME);
    if !exe.exists() || !launcher.exists() {
        return Err(anyhow!(locale::localize(
            "Kurulum tamamlanmadı; kurulumu yeniden çalıştırın.",
            "installation is incomplete; run setup again",
        )));
    }

    let version_text = version_text(&app_dir);
    remove_legacy_registration();
    register_app(&exe, &version_text)?;

    report(Progress {
        percent: 97,
        phase: Phase::Shortcuts,
    });
    create_shortcuts(&launcher, &exe, &dir, options.desktop_shortcut)?;

    report(Progress {
        percent: 100,
        phase: Phase::Finishing,
    });

    Ok(InstallOutcome {
        version: version_text,
        mode,
    })
}

/// Remove the app and its data, reporting coarse progress for the UI.
pub(crate) fn uninstall_with<F: FnMut(Progress)>(report: F) -> Result<()> {
    let mut report = report;
    report(Progress {
        percent: 5,
        phase: Phase::Preparing,
    });
    let dir = install_dir()?;
    report(Progress {
        percent: 20,
        phase: Phase::Removing,
    });
    uninstall_app(&dir)?;
    report(Progress {
        percent: 100,
        phase: Phase::Finishing,
    });
    Ok(())
}

/// Version folders are `app-<a>.<b>.<c>`; returns the numbers and the folder name.
fn parse_app_folder(name: &str) -> Option<(Vec<u32>, String)> {
    let text = name.strip_prefix("app-")?;
    let parts: Option<Vec<u32>> = text.split('.').map(|p| p.parse().ok()).collect();
    Some((parts?, name.to_string()))
}

/// The newest `app-<version>` folder in the payload.
fn payload_app_folder<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> Result<(Vec<u32>, String)> {
    let mut best: Option<(Vec<u32>, String)> = None;
    for index in 0..zip.len() {
        let entry = zip.by_index(index)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let Some(Component::Normal(top)) = name.components().next() else {
            continue;
        };
        let Some(found) = parse_app_folder(&top.to_string_lossy()) else {
            continue;
        };
        if best.as_ref().map_or(true, |(v, _)| found.0 > *v) {
            best = Some(found);
        }
    }
    best.ok_or_else(|| {
        anyhow!(locale::localize(
            "Payload içinde app-<sürüm> klasörü bulunamadı.",
            "payload did not contain an app-<version> folder",
        ))
    })
}

/// The newest `app-<version>` folder already on disk, whether or not its files are complete.
fn installed_app_folder(dir: &Path) -> Option<(Vec<u32>, String)> {
    let mut best: Option<(Vec<u32>, String)> = None;
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(found) = parse_app_folder(&name) else {
            continue;
        };
        if best.as_ref().map_or(true, |(v, _)| found.0 > *v) {
            best = Some(found);
        }
    }
    best
}

/// The app folder with the highest version in the install directory.
fn newest_app_dir(dir: &Path) -> Result<PathBuf> {
    installed_app_folder(dir)
        .map(|(_, name)| dir.join(name))
        .ok_or_else(|| {
            anyhow!(locale::localize(
                "Kurulu app-<sürüm> klasörü bulunamadı.",
                "no app-<version> folder is installed",
            ))
        })
}

fn version_text(app_dir: &Path) -> String {
    app_dir
        .file_name()
        .map(|n| n.to_string_lossy().trim_start_matches("app-").to_string())
        .unwrap_or_default()
}

pub(crate) fn install_dir() -> Result<PathBuf> {
    let base = env::var("LOCALAPPDATA")
        .map_err(|_| anyhow!(locale::localize("LOCALAPPDATA ayarlanmamış", "LOCALAPPDATA is not set")))?;
    Ok(PathBuf::from(base).join("YTMDesktop"))
}

/// Version of the newest app folder on disk, if there is one.
pub(crate) fn installed_version() -> Option<String> {
    let dir = install_dir().ok()?;
    installed_app_folder(&dir).map(|(_, name)| name.trim_start_matches("app-").to_string())
}

pub(crate) fn is_installed() -> bool {
    install_dir().map(|dir| dir.exists()).unwrap_or(false)
}

/// Files that belong to the user and must survive install, update and repair.
fn is_user_data(lower: &str) -> bool {
    lower == "cache"
        || lower == "update"
        || lower == "data"
        || lower.ends_with(".dat")
        || lower.ends_with(".dat.tmp")
}

/// Move profile/cache/settings entries from the install root into `data\`.
fn migrate_legacy_data(dir: &Path) {
    let data = dir.join("data");
    if fs::create_dir_all(&data).is_err() {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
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
            let _ = fs::remove_file(&path);
            continue;
        }
        let dest = data.join(&name);
        if dest.exists() {
            if path.is_dir() {
                let _ = fs::remove_dir_all(&path);
            } else {
                let _ = fs::remove_file(&path);
            }
        } else {
            let _ = fs::rename(&path, &dest);
        }
    }
}

/// Remove everything that is neither user data nor part of the new payload.
fn clean_stale_entries<R: Read + Seek>(dir: &Path, zip: &mut zip::ZipArchive<R>) {
    use std::collections::HashSet;

    let mut keep: HashSet<String> = HashSet::new();
    for index in 0..zip.len() {
        let Ok(entry) = zip.by_index(index) else {
            continue;
        };
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        if let Some(Component::Normal(top)) = name.components().next() {
            keep.insert(top.to_string_lossy().to_lowercase());
        }
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_lowercase();
        if is_user_data(&lower) || keep.contains(&lower) {
            continue;
        }
        let path = entry.path();
        if path.is_dir() {
            let _ = fs::remove_dir_all(&path);
        } else {
            let _ = fs::remove_file(&path);
        }
    }
}

/// Total uncompressed size of the file entries in the payload.
fn payload_total<R: Read + Seek>(zip: &mut zip::ZipArchive<R>) -> u64 {
    let mut total = 0u64;
    for index in 0..zip.len() {
        if let Ok(entry) = zip.by_index(index) {
            if !entry.is_dir() {
                total = total.saturating_add(entry.size());
            }
        }
    }
    total.max(1)
}

fn extract_progress(done: u64, total: u64) -> u8 {
    (8 + (done.min(total).saturating_mul(82) / total)) as u8
}

/// Extract the payload while streaming progress to the UI.
fn extract_payload<R: Read + Seek, F: FnMut(Progress)>(
    zip: &mut zip::ZipArchive<R>,
    dir: &Path,
    report: &mut F,
) -> Result<()> {
    let total = payload_total(zip);
    let mut done = 0u64;
    let mut last_percent = 0u8;
    let mut buffer = vec![0u8; 256 * 1024];

    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let target = dir.join(&name);

        if entry.is_dir() {
            fs::create_dir_all(&target).with_context(|| {
                let path = target.display().to_string();
                locale::format_localized(
                    "oluşturulurken hata: {}",
                    "creating {}",
                    &[path.as_str()],
                )
            })?;
            continue;
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).with_context(|| {
                let path = parent.display().to_string();
                locale::format_localized(
                    "oluşturulurken hata: {}",
                    "creating {}",
                    &[path.as_str()],
                )
            })?;
        }
        let mut out = File::create(&target).with_context(|| {
            let path = target.display().to_string();
            locale::format_localized("yazılırken hata: {}", "writing {}", &[path.as_str()])
        })?;
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read])?;
            done = done.saturating_add(read as u64);
            let percent = extract_progress(done, total);
            if percent != last_percent {
                last_percent = percent;
                report(Progress {
                    percent,
                    phase: Phase::Extracting,
                });
            }
        }
    }

    report(Progress {
        percent: 90,
        phase: Phase::Extracting,
    });
    Ok(())
}

/// Rewrite only the launcher and the current app folder's files that are missing or differ.
fn repair_files<R: Read + Seek, F: FnMut(Progress)>(
    dir: &Path,
    zip: &mut zip::ZipArchive<R>,
    app_folder: &str,
    report: &mut F,
) -> Result<()> {
    let total = payload_total(zip);
    let mut done = 0u64;
    let mut last_percent = 0u8;

    for index in 0..zip.len() {
        let mut entry = zip.by_index(index)?;
        if entry.is_dir() {
            continue;
        }
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let Some(Component::Normal(top)) = name.components().next() else {
            continue;
        };
        let top = top.to_string_lossy().to_string();
        if top != LAUNCHER_NAME && top != app_folder {
            continue;
        }

        let target = dir.join(&name);
        let up_to_date = match fs::metadata(&target) {
            Ok(meta) => meta.len() == entry.size() && file_crc32(&target)? == entry.crc32(),
            Err(_) => false,
        };
        if up_to_date {
            done = done.saturating_add(entry.size());
            let percent = extract_progress(done, total);
            if percent != last_percent {
                last_percent = percent;
                report(Progress {
                    percent,
                    phase: Phase::Extracting,
                });
            }
            continue;
        }

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut out = File::create(&target).with_context(|| {
            let path = target.display().to_string();
            locale::format_localized("yazılırken hata: {}", "writing {}", &[path.as_str()])
        })?;
        let mut buffer = vec![0u8; 256 * 1024];
        loop {
            let read = entry.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read])?;
            done = done.saturating_add(read as u64);
            let percent = extract_progress(done, total);
            if percent != last_percent {
                last_percent = percent;
                report(Progress {
                    percent,
                    phase: Phase::Extracting,
                });
            }
        }
    }

    report(Progress {
        percent: 90,
        phase: Phase::Extracting,
    });
    Ok(())
}

fn file_crc32(path: &Path) -> Result<u32> {
    let mut file = File::open(path)?;
    let mut hasher = crc32fast::Hasher::new();
    let mut buffer = vec![0u8; 1 << 16];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize())
}

/// A read-only slice of a file. The setup exe, its zip payload and the footer
/// stay on disk; the archive is never loaded into memory as a whole.
struct SegmentReader {
    file: File,
    start: u64,
    len: u64,
    pos: u64,
}

impl Read for SegmentReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.len {
            return Ok(0);
        }
        let available = (self.len - self.pos).min(buffer.len() as u64) as usize;
        self.file.seek(SeekFrom::Start(self.start + self.pos))?;
        let read = self.file.read(&mut buffer[..available])?;
        self.pos += read as u64;
        Ok(read)
    }
}

impl Seek for SegmentReader {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let next = match pos {
            SeekFrom::Start(offset) => offset as i128,
            SeekFrom::Current(delta) => self.pos as i128 + delta as i128,
            SeekFrom::End(delta) => self.len as i128 + delta as i128,
        };
        if next < 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "cannot seek before the payload",
            ));
        }
        self.pos = next as u64;
        Ok(self.pos)
    }
}

fn open_payload() -> Result<zip::ZipArchive<SegmentReader>> {
    let exe = env::current_exe()?;
    let mut file = File::open(&exe)?;
    let len = file.metadata()?.len();

    if len >= FOOTER {
        file.seek(SeekFrom::End(-(FOOTER as i64)))?;
        let mut footer = [0u8; 16];
        file.read_exact(&mut footer)?;
        if &footer[0..8] == MAGIC {
            let zip_len = u64::from_le_bytes(footer[8..16].try_into().unwrap());
            if zip_len + FOOTER <= len {
                let start = len - FOOTER - zip_len;
                let reader = SegmentReader {
                    file,
                    start,
                    len: zip_len,
                    pos: 0,
                };
                return zip::ZipArchive::new(reader).map_err(|e| {
                    anyhow!(
                        "{}: {e}",
                        locale::localize(
                            "Payload geçerli bir zip değil",
                            "payload is not a valid zip",
                        )
                    )
                });
            }
        }
    }

    // Developer fallback: a payload.zip placed next to the setup exe.
    let beside = exe
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("payload.zip");
    if beside.exists() {
        let file = File::open(&beside)?;
        let len = file.metadata()?.len();
        let reader = SegmentReader {
            file,
            start: 0,
            len,
            pos: 0,
        };
        return zip::ZipArchive::new(reader).map_err(|e| {
            anyhow!(
                "{}: {e}",
                locale::localize(
                    "Payload geçerli bir zip değil",
                    "payload is not a valid zip",
                )
            )
        });
    }

    Err(anyhow!(locale::localize(
        "Kurulum dosyasında gömülü payload bulunamadı; kurulum dosyasını yeniden indirin.",
        "no embedded payload found in the setup executable; download the full setup again",
    )))
}

/// Remove registry entries created by older releases.
fn remove_legacy_registration() {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);

    if let Ok(run) = hkcu.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_SET_VALUE,
    ) {
        for name in LEGACY_APP_IDS {
            let _ = run.delete_value(name);
        }
    }

    for app_id in LEGACY_APP_IDS {
        let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\AppUserModelId\{app_id}"));
        let _ = hkcu.delete_subkey_all(format!(
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app_id}"
        ));
    }
}

fn register_app(icon_exe: &Path, version: &str) -> Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let icon_str = icon_exe.to_string_lossy().to_string();
    let dir_str = install_dir()?.to_string_lossy().to_string();

    // Media card / taskbar grouping identity.
    let (appid, _) = hkcu.create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}"))?;
    appid.set_value("DisplayName", &MEDIA_NAME)?;
    appid.set_value("IconUri", &icon_str)?;

    // Start with Windows: point the Run entry at the launcher, never at the
    // app executable (the launcher sets the flag that allows the app to run).
    // On a fresh install this restores the default (on). When user settings
    // already exist, leave the entry alone so a choice made in Settings
    // survives updates; the app re-syncs it on its next start.
    let launcher = install_dir()?.join(LAUNCHER_NAME);
    let has_settings = install_dir()?.join("data").join("settings.dat").exists();
    if launcher.exists() && !has_settings {
        let (run, _) = hkcu.create_subkey(r"Software\Microsoft\Windows\CurrentVersion\Run")?;
        run.set_value(
            APP_ID,
            &format!("\"{}\"", launcher.to_string_lossy()),
        )?;
    }

    // Add/Remove Programs entry.
    let (un, _) = hkcu.create_subkey(format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}"
    ))?;
    un.set_value("DisplayName", &APP_DISPLAY)?;
    un.set_value("DisplayVersion", &version)?;
    un.set_value("DisplayIcon", &format!("{},0", icon_str))?;
    un.set_value("InstallLocation", &dir_str)?;
    un.set_value("Publisher", &"Vexrion")?;
    un.set_value("NoModify", &1u32)?;
    un.set_value("NoRepair", &0u32)?;
    let setup = env::current_exe()?;
    un.set_value(
        "UninstallString",
        &format!("\"{}\" /uninstall", setup.to_string_lossy()),
    )?;

    Ok(())
}

fn create_shortcuts(
    launcher: &Path,
    icon_exe: &Path,
    dir: &Path,
    desktop_shortcut: bool,
) -> Result<()> {
    let target = launcher.to_string_lossy().to_string();
    let work = dir.to_string_lossy().to_string();
    let icon = format!("{},0", icon_exe.to_string_lossy());

    let desktop = desktop_dir();
    let start_menu = env::var("APPDATA").ok().map(|appdata| {
        PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs")
    });

    // Drop the old "YouTube Music" shortcuts so only YTMusic remains.
    if let Some(desktop) = &desktop {
        let _ = fs::remove_file(desktop.join("YouTube Music.lnk"));
        if !desktop_shortcut {
            let _ = fs::remove_file(desktop.join(format!("{APP_DISPLAY}.lnk")));
        }
    }
    if let Some(start_menu) = &start_menu {
        let _ = fs::remove_file(start_menu.join("YouTube Music.lnk"));
    }

    if desktop_shortcut {
        if let Some(desktop) = &desktop {
            let _ = fs::create_dir_all(desktop);
            make_link(
                &desktop.join(format!("{APP_DISPLAY}.lnk")),
                &target,
                &work,
                &icon,
            )?;
        }
    }

    if let Some(start_menu) = &start_menu {
        let _ = fs::create_dir_all(start_menu);
        make_link(
            &start_menu.join(format!("{APP_DISPLAY}.lnk")),
            &target,
            &work,
            &icon,
        )?;
    }

    // Pins made by older versions point at a removed app-<version>\YTMusic.exe:
    // their icon turns blank and clicking them does nothing. Repoint them at
    // the current app, so the running window shares the same taskbar button.
    repair_pinned_shortcuts(icon_exe, dir)?;

    Ok(())
}

/// Rewrite taskbar-pinned YTMusic shortcuts to the current app executable.
fn repair_pinned_shortcuts(app_exe: &Path, dir: &Path) -> Result<()> {
    let target = app_exe.to_string_lossy().to_string();
    let work = dir.to_string_lossy().to_string();
    let icon = format!("{},0", target);
    let script = r#"
$p = Join-Path $env:APPDATA 'Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar'
if (Test-Path $p) {
  $w = New-Object -ComObject WScript.Shell
  Get-ChildItem $p -Filter *.lnk -ErrorAction SilentlyContinue | ForEach-Object {
    $s = $w.CreateShortcut($_.FullName)
    if ($s.TargetPath -and $s.TargetPath.StartsWith('__DIR__', [StringComparison]::OrdinalIgnoreCase)) {
      $s.TargetPath = '__TARGET__'
      $s.WorkingDirectory = '__WORK__'
      $s.IconLocation = '__ICON__'
      $s.Save()
    }
  }
}
"#
    .replace("__DIR__", &ps(&dir.to_string_lossy()))
    .replace("__TARGET__", &ps(&target))
    .replace("__WORK__", &ps(&work))
    .replace("__ICON__", &ps(&icon));

    let _ = run_hidden_powershell(&script)?;
    Ok(())
}

fn run_hidden_powershell(script: &str) -> Result<bool> {
    let status = Command::new("powershell")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?;
    Ok(status.success())
}

fn make_link(link: &Path, target: &str, work: &str, icon: &str) -> Result<()> {
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{link}');\
         $s.TargetPath='{target}';$s.WorkingDirectory='{work}';\
         $s.IconLocation='{icon}';$s.Save()",
        link = ps(link.to_string_lossy().as_ref()),
        target = ps(target),
        work = ps(work),
        icon = ps(icon),
    );

    let success = run_hidden_powershell(&script)?;
    if !success {
        let path = link.display().to_string();
        let message = locale::format_localized(
            "Kısayol oluşturulamadı: {}",
            "failed to create shortcut {}",
            &[path.as_str()],
        );
        return Err(anyhow!(message));
    }
    Ok(())
}

fn desktop_dir() -> Option<PathBuf> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let key = hkcu
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders")
        .ok()?;
    let value: String = key.get_value("Desktop").ok()?;
    Some(PathBuf::from(expand_env(&value)))
}

fn expand_env(input: &str) -> String {
    let mut out = String::new();
    let mut rest = input;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        if let Some(end_rel) = rest[start + 1..].find('%') {
            let end = start + 1 + end_rel;
            let name = &rest[start + 1..end];
            out.push_str(&env::var(name).unwrap_or_default());
            rest = &rest[end + 1..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn uninstall_app(dir: &Path) -> Result<()> {
    kill_app();

    if let Some(desktop) = desktop_dir() {
        let _ = fs::remove_file(desktop.join(format!("{APP_DISPLAY}.lnk")));
        let _ = fs::remove_file(desktop.join("YouTube Music.lnk"));
    }
    if let Ok(appdata) = env::var("APPDATA") {
        let start_menu = PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs");
        let _ = fs::remove_file(start_menu.join(format!("{APP_DISPLAY}.lnk")));
        let _ = fs::remove_file(start_menu.join("YouTube Music.lnk"));
    }

    remove_legacy_registration();

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let _ = hkcu.delete_subkey_all(format!(r"Software\Classes\AppUserModelId\{APP_ID}"));
    let _ = hkcu.delete_subkey_all(format!(
        r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{APP_ID}"
    ));
    if let Ok(run) = hkcu.open_subkey_with_flags(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        KEY_SET_VALUE,
    ) {
        let _ = run.delete_value(APP_ID);
    }

    // Processes may still hold file handles; retry briefly.
    for _ in 0..15 {
        if !dir.exists() {
            break;
        }
        let _ = fs::remove_dir_all(dir);
        if !dir.exists() {
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }

    Ok(())
}

fn kill_app() {
    // Ask the running app to close normally first: it saves the session and
    // removes its tray icon. Force-killing leaves a ghost icon in the
    // notification area until it is hovered, so only kill as a fallback.
    graceful_close();
    for _ in 0..20 {
        if !is_app_running() {
            return;
        }
        thread::sleep(Duration::from_millis(150));
    }

    for name in [EXE_NAME, LAUNCHER_NAME]
        .into_iter()
        .chain(LEGACY_EXE_NAMES.iter().copied())
    {
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/IM", name])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
    thread::sleep(Duration::from_millis(600));
}

/// Post `WM_CLOSE` to the app's shell window (same path as Alt+F4 / tray Exit).
fn graceful_close() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, IsWindow, PostMessageW, WM_CLOSE,
    };

    let class: Vec<u16> = "YTMusicShellWindow\0".encode_utf16().collect();
    unsafe {
        let window = FindWindowW(class.as_ptr(), std::ptr::null());
        if !window.is_null() && IsWindow(window) != 0 {
            PostMessageW(window, WM_CLOSE, 0, 0);
        }
    }
}

fn is_app_running() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsWindow};

    let class: Vec<u16> = "YTMusicShellWindow\0".encode_utf16().collect();
    let class = class.as_ptr();
    unsafe {
        let window = FindWindowW(class, std::ptr::null());
        !window.is_null() && IsWindow(window) != 0
    }
}

fn ps(value: &str) -> String {
    value.replace('\'', "''")
}
