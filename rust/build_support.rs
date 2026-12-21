// Shared build-script helper: embed the YTMusic icon and version resource
// into a Windows executable. Included by both the app and installer build
// scripts.
//
// The resource is compiled with the Windows SDK RC tool. We avoid extra
// crates so the build only needs the Visual Studio / Windows SDK toolchain
// that is already used for linking.

use std::path::{Path, PathBuf};
use std::process::Command;

/// Embed `icon` (an .ico file) and YTMusic version info into every binary
/// produced by this package.
///
/// `original_filename` is what Explorer's Details tab shows, e.g.
/// `YTMusic.exe` or `YTMusic_Setup.exe`.
pub fn embed_resources(icon: &Path, original_filename: &str) {
    println!("cargo:rerun-if-changed={}", icon.display());

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    if !icon.is_file() {
        println!(
            "cargo:warning=icon not found at {}; executable will have no icon",
            icon.display()
        );
        return;
    }

    let Some(rc) = find_rc() else {
        println!(
            "cargo:warning=rc.exe was not found; executable will have no icon/version info"
        );
        return;
    };

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by cargo"));
    let rc_path = out_dir.join("ytmusic_resource.rc");
    let res_path = out_dir.join("ytmusic_resource.res");

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "1.0.0".to_string());
    let numbers: Vec<u16> = version
        .split('.')
        .map(|part| part.parse::<u16>().unwrap_or(0))
        .collect();
    let major = numbers.first().copied().unwrap_or(1);
    let minor = numbers.get(1).copied().unwrap_or(0);
    let patch = numbers.get(2).copied().unwrap_or(0);

    let icon = icon.to_string_lossy().replace('\\', "/");
    let rc_text = format!(
        r#"1 ICON "{icon}"

1 VERSIONINFO
 FILEVERSION {major},{minor},{patch},0
 PRODUCTVERSION {major},{minor},{patch},0
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "CompanyName", "YTMusic"
      VALUE "FileDescription", "YTMusic"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "YTMusic"
      VALUE "LegalCopyright", "Copyright (C) 2026 YTMusic"
      VALUE "OriginalFilename", "{original_filename}"
      VALUE "ProductName", "YTMusic"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );

    if let Err(err) = std::fs::write(&rc_path, rc_text) {
        println!("cargo:warning=failed to write resource script: {err}");
        return;
    }

    let status = Command::new(&rc)
        .arg("/nologo")
        .arg("/fo")
        .arg(&res_path)
        .arg(&rc_path)
        .status();

    match status {
        Ok(status) if status.success() => {
            println!("cargo:rustc-link-arg-bins={}", res_path.display());
        }
        Ok(status) => {
            println!("cargo:warning=rc.exe failed with status {status}; continuing without resources");
        }
        Err(err) => {
            println!("cargo:warning=failed to run rc.exe: {err}; continuing without resources");
        }
    }
}

/// Locate the Windows SDK resource compiler.
fn find_rc() -> Option<PathBuf> {
    if let Ok(value) = std::env::var("RC") {
        let path = PathBuf::from(value);
        if path.is_file() {
            return Some(path);
        }
    }

    // Normally available on PATH because the build runs under vcvars64.
    if let Ok(output) = Command::new("where").arg("rc.exe").output() {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(line) = text.lines().map(str::trim).find(|line| !line.is_empty()) {
            let path = PathBuf::from(line);
            if path.is_file() {
                return Some(path);
            }
        }
    }

    // Fall back to the standard Windows Kits layout.
    let arch = match std::env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("aarch64") => "arm64",
        Ok("x86") => "x86",
        _ => "x64",
    };

    let mut roots = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        if let Ok(base) = std::env::var(var) {
            roots.push(PathBuf::from(base).join("Windows Kits").join("10").join("bin"));
        }
    }

    for root in roots {
        let mut versions: Vec<PathBuf> = std::fs::read_dir(&root)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        // Highest SDK version first (version directory names sort correctly).
        versions.sort();
        versions.reverse();

        for version in versions {
            for candidate in [
                version.join(arch).join("rc.exe"),
                version.join("x64").join("rc.exe"),
            ] {
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
    }

    None
}
