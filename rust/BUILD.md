# YTMusic build and release

## Requirements
- Windows 10/11 x64
- Rust (stable, MSVC toolchain)
- PowerShell 5+
- A CEF distribution matching the `cef` crate version in Cargo.toml (folder with libcef.dll, *.pak, icudtl.dat, locales\, ...)

## Build
    powershell -ExecutionPolicy Bypass -File build.ps1 -CefDir "C:\path\to\cef"

Output in `dist\`:
- `YouTubeMusic_Setup.exe` — the setup. Upload this to the release. Installs, repairs and updates.
- `YTMusic_App.zip` — app files only (optional).

## Release checklist
1. Bump the version in `Cargo.toml`, `installer/Cargo.toml` and `version.txt` (same value).
2. Run `build.ps1 -CefDir <cef-dir>`.
3. Optional: repackage with `pack\build_installer.ps1 -Configuration Release` for the smallest setup
   (bzip2 payload when Python is available).
4. Create a GitHub release marked **Latest** (not pre-release) and attach `dist\YouTubeMusic_Setup.exe`
   (and `dist\YTMusic_App.zip` if wanted). The asset name must stay `YouTubeMusic_Setup.exe`.
5. Commit `version.txt` to `main` with the new version. Installed apps read it to find updates.

## How the pieces fit
- `%LOCALAPPDATA%\YTMDesktop\YTMusicLauncher.exe` — started by shortcuts and autorun.
- `%LOCALAPPDATA%\YTMDesktop\app-<version>\YTMusic.exe` — the app.
- `%LOCALAPPDATA%\YTMDesktop\*.dat`, `Cache\` — user data, kept by install, update and repair.
- Running the setup again: not installed -> install; older installed -> update; same version -> repair; newer installed -> refresh launcher and shortcuts.
