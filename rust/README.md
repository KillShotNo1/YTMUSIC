# YTMusic

A lightweight desktop wrapper that runs YouTube Music as a standalone Windows app.
Written in Rust + CEF (Chromium).

## Features

- Frameless custom title bar: back, home, forward, help, settings, mute, minimize, maximize, close
- Help menu: **Terms**, **Privacy**, **Help**, **Send feedback** (in the `?` menu and the page context menu)
- Global shortcuts that work while the app is open or in the background (modifier combinations only, or lone F1–F24; plain keys such as `M` are never registered globally)
- YouTube Music's own `M` mute key, mute button and volume slider take effect immediately; the volume keeper only prevents resets on track changes
- System tray: left click shows the window; right-click menu (Show, Play/Pause, Next, Previous, Settings, Send feedback, Exit; Update now appears on top when an update is ready)
- When a list ends, another playlist from the home page continues automatically (can be turned off in Settings). The window is never brought forward while it is in the background.
- The close button hides the app to the tray; **Alt+F4** quits it completely
- The last track and position are saved and resumed (paused) on the next start
- Sign out removes only the session cookies; the last track and position are kept
- Automatic updates: a new version downloads in the background and installs silently when the app closes
- No splash screen: the launcher starts the app directly without opening a window; the app window appears once the page has loaded
- Starts with Windows by default; can be turned off in Settings > **Start with Windows**. The startup entry always runs the launcher (`YTMusicLauncher.exe`). Starting `YTMusic.exe` directly is handed to the launcher.
- Single instance: a second launch brings the existing window forward
- Dark theme and dark Windows menus
- Low memory/CPU: unnecessary Chromium services are disabled and no CEF log file is written

## Default shortcuts

| Action          | Shortcut |
| --------------- | -------- |
| Play / Pause    | Alt + Space |
| Next track      | Alt + E  |
| Previous track  | Alt + Q  |
| Mute / unmute   | Alt + M  |

Shortcuts are stored in `data\hotkeys.dat`. If another program already owns a combination, that shortcut is skipped.

In Settings > **Keyboard shortcuts**, click a shortcut and press a new combination:

- Press **Esc** (or Backspace/Delete) to remove a shortcut; **Reset to defaults** restores all four.
- While recording, the global shortcuts are paused, so an already assigned combination (e.g. `Alt + M`) can be captured and assigned to another action.
- A shortcut always needs a modifier (Alt/Ctrl/Shift/Win); only F1–F24 work alone. Plain letters and Space are never registered globally, so typing `m` or muting the player with `m` is never blocked.

## Performance

Measured on Windows 11 with the 1200×800 window visible, version 2.0.0:

- **Processes:** 4 after startup (browser, renderer, GPU, storage utility); helper services run inside the browser process.
- **Memory:** about 440 MB total working set idle/playing (renderer ≈280 MB, browser ≈115 MB, GPU ≈35 MB); about 260 MB private bytes.
- **CPU:** about 0.6–1% of one core during normal playback (0.02–0.06 s CPU per 5 s with no interaction); the first page load is a one-time burst.
- **Track changes:** the JavaScript heap and DOM node count stay flat. The Chromium media pipeline allocates a few MB per new stream; the renderer working set grows ~2–3 MB per track and levels off around 480–505 MB total working set after 10–30 skips (Chromium/CEF memory, not a leak in the injected scripts).

## Requirements

- Windows 10 or 11 (x64)
- No extra runtime is required; CEF ships with the app

## Installation

Download and run [`YouTubeMusic_Setup.exe`](https://github.com/KillShotNo1/YTMUSIC/releases/latest/download/YouTubeMusic_Setup.exe).

What setup does depends on the current state:

- **Not installed:** installs to `%LOCALAPPDATA%\YTMDesktop`, creates the desktop and Start menu shortcuts, adds the Windows sign-in startup entry, and does not launch the app.
- **Older version installed:** updates to the new version and removes the old version folders.
- **Same version installed:** repairs missing or broken files.
- **Newer version installed:** keeps the installed version and refreshes the launcher and shortcuts.

A running YTMusic is closed during setup. User data (settings, shortcuts, last track, cache under `data\`) is never deleted. The app does not start by itself after setup.

After installation the app appears in Control Panel > Programs and Features and can be removed from there.

## Updates

On startup the app checks `version.txt`. If a newer version exists, it downloads the setup file in the background. When you close the app, the new version installs silently. To switch immediately, use **Update now (restart)** in the tray menu. Automatic updates can be turned off with the `AutoUpdate` value in `settings.dat`.

## Data and privacy

Everything is kept in `%LOCALAPPDATA%\YTMDesktop`. The install root contains only the launcher and the version folder; the browser profile, cache and settings live in `data\`:

| File / folder              | Contents                                                        |
| -------------------------- | --------------------------------------------------------------- |
| `YTMusicLauncher.exe`      | Launcher (the only shortcut target)                             |
| `app-<version>\`           | App and CEF files                                               |
| `data\settings.dat`        | Automatic updates, start with Windows, tray hint state          |
| `data\hotkeys.dat`         | Shortcuts                                                       |
| `data\playback.dat`        | Last track and position                                         |
| `data\Cache\`              | Browser cache (session data in `data\Default`)                   |
| `Update\`                  | Downloaded setup file (only when an update was downloaded)      |

The `*.dat` files are encrypted with Windows DPAPI and can only be read by your Windows account.

The app connects only to `music.youtube.com`, Google account pages and related Google domains. Other addresses are not opened in the app; they open in your default browser.

## Uninstall

Remove **YTMusic** from Control Panel > Programs and Features, or run the setup file with `/uninstall`. This deletes the shortcuts, registry entries and the whole `%LOCALAPPDATA%\YTMDesktop` folder.

## Building (developers)

Requirements: Rust (MSVC), PowerShell 5+, and the CEF distribution matching the `cef` crate version.

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1 -CefDir "C:\path\to\cef"
```

The output is written to `dist\`. See `BUILD.md` for the release steps.

### Project layout

```
main.rs            app entry, CEF init, single instance, update check
launcher.rs        launcher (YTMusicLauncher.exe)
shell.rs           custom title bar and window procedure
client.rs          CEF handlers (menu, dialog, load, console)
tray.rs            notification-area icon and menu
hotkeys.rs         global shortcuts
help.rs            help menu URLs
session.rs         sign out and playback position
update.rs          version check, download and run the setup file
settings.rs        settings structs
secure_store.rs    DPAPI-encrypted settings files
single_instance.rs single instance check
scripts.rs         JavaScript injected into the page
render.rs          script injection helpers
installer/         install, update and repair program
build.ps1          build and packaging script
```

## Notes

- CEF writes no log file (no `data\chrome_debug.log`); debug logging exists only in development builds.
- The old C# version was moved to `legacy\`; building and packaging use the Rust sources.

## License

MIT. See the `LICENSE` file for details.
