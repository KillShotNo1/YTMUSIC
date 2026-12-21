# YTMusic 2.0.0

Windows 10/11 x64 · No extra runtime required

## Highlights

- **Starts with Windows again:** YTMusic launches when you sign in to Windows. This is on by default and can be turned off in Settings → **Start with Windows**; the startup entry always runs the launcher.
- **Much smaller setup:** the installer payload is now bzip2-compressed, cutting `YouTubeMusic_Setup.exe` from ~188.8 MB to **172.6 MB**.
- **No empty window at startup:** the window only appears once the page has loaded, and the app never shows a splash screen.

## App

- Global shortcuts now require a modifier (Alt/Ctrl/Shift/Win) or a lone F1–F24 key. Plain keys such as `M` are never registered globally, so normal typing and YouTube Music's own shortcuts always work.
- Unsafe or stale shortcut entries in `hotkeys.dat` are repaired automatically on load.
- While recording a shortcut in Settings, global shortcuts are paused so an already assigned combination (e.g. `Alt + M`) can be captured.
- **Esc** removes a shortcut while capturing (Backspace/Delete still work too); **Reset to defaults** restores all four.
- YouTube Music's own `M` mute key, mute button and volume slider take effect immediately. The volume keeper now only prevents volume/mute resets on track changes.
- Auto-continue: when a list ends and playback continues with a playlist from the home page, **Previous** on the first track returns to the last track of the previous list.
- Closing the app fully (tray Exit, Alt+F4, update) mutes and pauses playback immediately, so audio stops at once.
- The taskbar pin is repaired on install/update. Direct `YTMusic.exe` starts are handed to the launcher, so a normal click opens the app and the running window shares one taskbar button.
- The tray icon is re-added automatically if Explorer restarts.
- Tray menu: removed the auto-continue toggle and sign-out (both remain in Settings), added **Send feedback** (opens GitHub), and removed the separator lines.
- Page context menu: removed **Print** and **View page source**, and the separator lines.
- Installer closes a running YTMusic gracefully before updating, avoiding leftover tray icons.

## Installer

- `YouTubeMusic_Setup.exe` is now 172,604,127 bytes.
- SHA-256: `8F5C4B9A78DB0ABD5621753467C9BE54CEEDA27AA959E4B59FD3CF083A96E109`
- `/silent`, `/silent /norun` and `/uninstall` are unchanged. Setup never launches the app.
