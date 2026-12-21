# YTMusic

<p align="center">
  <img src="logo.png" alt="YTMusic logo" width="128" />
</p>

A lightweight, single-window desktop app for YouTube Music, built with **Rust + CEF**. Current version: **2.0.0**.

## Features

- **One window, one tab:** pop-ups, `target="_blank"` links and Ctrl/middle-click links open in the current page instead of creating a second window.
- **YouTube Music only:** navigation is limited to `music.youtube.com` and the Google sign-in/consent pages; everything else is blocked.
- **Windows-language UI:** YouTube Music starts in the same language as Windows (`hl`, `Accept-Language` and the CEF locale all follow the system language).
- **Album art stays intact:** covers and thumbnails are never painted over by the dark theme.
- **Volume keeper:** the chosen volume and mute state are remembered and re-applied immediately on every track change, so a new stream never blasts at 100% first. YouTube Music's own `M` mute key, mute button and volume slider still take effect immediately.
- **Safe global shortcuts:** only modifier combinations (or lone F1–F24 keys) are registered globally, so a plain key such as `M` is never swallowed while the app is open. Shortcuts can be changed or turned off in Settings.
- **Follows YouTube Music's own theme:** no forced dark CSS; the app uses whatever light/dark theme YouTube Music applies.
- **Starts with Windows:** YTMusic launches when you sign in to Windows. This is on by default and can be turned off in Settings; the entry always points at the launcher. Setup never launches the app itself, and a direct `YTMusic.exe` start is handed to the launcher.
- **Direct startup:** the launcher starts the newest app folder without any splash screen or loading window; the window appears after the page has loaded.
- **Fast cold start:** unnecessary Chromium services (background networking, sync, component updates, extensions, etc.) are disabled, CEF logs are disabled and the process count/working set are kept low.
- **Tidy install folder:** `%LocalAppData%\YTMDesktop` keeps only `YTMusicLauncher.exe`, the `app-<version>\` folder and all profile/cache/settings files inside `data\`.
- **Consistent YTMusic branding:** executable, Task Manager, window title, taskbar icon and shortcuts all show YTMusic; CEF/Chromium suffixes are suppressed.
- **No external runtimes:** neither the .NET Desktop Runtime nor the WebView2 Runtime is required; all Chromium/CEF files ship with the app.

## Keyboard shortcuts

| Action | Default shortcut |
|---|---|
| Play / Pause | `Alt + Space` |
| Next track | `Alt + E` |
| Previous track | `Alt + Q` |
| Mute / unmute | `Alt + M` |

- In **Settings → Keyboard shortcuts**, click a shortcut and press the new combination; **Esc** (or Backspace/Delete) removes it, and **Reset to defaults** restores the defaults above.
- While a shortcut is being recorded, the global shortcuts are paused, so an already assigned combination (for example `Alt + M`) can be captured and assigned to another action.
- A shortcut always needs a modifier (Alt/Ctrl/Shift/Win); only F1–F24 work alone. Plain letters and Space are never registered globally, so typing `m` or pressing `m` inside the player is never blocked by the app.
- Shortcuts are stored in `data\hotkeys.dat`. If another program already owns a combination, that shortcut is skipped.

## Installation

Download [`YTMusic_Setup.exe`](https://github.com/KillShotNo1/YTMUSIC/releases/download/Release/YTMusic_Setup.exe) and run it. The setup is self-contained and works offline:

1. Extracts the app and its CEF runtime to `%LocalAppData%\YTMDesktop` (`YTMusicLauncher.exe` + `app-2.0.0\`).
2. Moves older profile/cache files into `data\` and removes stale files/logs, so the install root stays clean.
3. Creates `YTMusic.lnk` shortcuts on the Desktop and in the Start Menu.
4. Registers the `YTMusic` app identity (taskbar grouping / media card), the Windows uninstall entry and the Windows sign-in startup entry (on a fresh install; it never launches the app).

Command-line options:

| Command | Action |
|---|---|
| `YTMusic_Setup.exe /silent` | Install, update or repair without prompts; never starts the app |
| `YTMusic_Setup.exe /silent /norun` | Same; `/norun` is accepted for compatibility |
| `YTMusic_Setup.exe /uninstall` | Remove the app, shortcuts and registry data |

Uninstalling from Windows Settings uses the same cleanup path. It removes `%LocalAppData%\YTMDesktop` completely (including `data\`) and never touches shared system runtimes.

## Performance

Measured on Windows 11 with the 1200×800 window visible in version 2.0.0:

- **Processes:** 4 after startup (browser, renderer, GPU, storage utility) — helper services run inside the browser process.
- **Memory:** about 440 MB total working set while idle/playing (renderer ≈280 MB, browser ≈115 MB, GPU ≈35 MB); about 260 MB private bytes.
- **CPU:** about 0.6–1% of one core during normal playback (0.02–0.06 s CPU per 5 s with no interaction); the initial page load is a one-time burst.
- **Track changes:** JavaScript heap and DOM node counts stay flat across skips. The Chromium media pipeline still allocates a few MB per new stream; the renderer working set rises ~2–3 MB per track and levels off around 480–505 MB total working set after 10–30 skips (Chromium/CEF memory, not a leak in the injected scripts).

## Project layout

```
rust/                     Rust + CEF application, launcher and installer
  src/                    App, launcher, tray, settings UI, i18n
  installer/              Self-extracting setup / uninstaller
  dist/YouTubeMusic_Setup.exe  Release installer copy
pack/build_installer.ps1  Builds YTMusic_Setup.exe
legacy/                   Old C# implementation and legacy packaging files (not built)
logo.png                  YTMusic logo
ytmusic.ico               Application / shortcut icon
```

Runtime layout (`%LocalAppData%\YTMDesktop`):

```
YTMusicLauncher.exe        Only supported entry point (shortcuts point here)
app-2.0.0\                Versioned app folder (YTMusic.exe + CEF runtime)
data\                     Chromium profile, Cache, settings/hotkeys/playback *.dat
```

## Building

Requirements: Windows 10/11 x64, Visual Studio 2022 Build Tools with the **Desktop development with C++** workload (MSVC + Windows SDK, including `rc.exe`), Rust stable (`x86_64-pc-windows-msvc`), and CMake/Ninja on `PATH`. The first build downloads the pinned CEF 156 binary distribution.

```powershell
# App, launcher and setup (needs a matching CEF runtime folder)
powershell -NoProfile -ExecutionPolicy Bypass -File rust\build.ps1 -CefDir "C:\path\to\cef"

# Or package an existing release build (smallest setup when Python is available)
powershell -NoProfile -ExecutionPolicy Bypass -File pack\build_installer.ps1 -Configuration Release
```

`build.ps1` writes `dist\YouTubeMusic_Setup.exe`; `build_installer.ps1` writes the repository root `YTMusic_Setup.exe`. Both stage the app executable and its CEF runtime from `rust\target\release`.

## License

MIT — see [LICENSE](LICENSE). Copyright (c) 2026 Vexrion.
