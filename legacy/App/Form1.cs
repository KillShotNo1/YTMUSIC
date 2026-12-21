using Microsoft.Win32;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Globalization;

namespace App;

public partial class Form1 : Form
{
    // hl=en makes YouTube Music itself use English (page text and window title), whatever the Windows language is.
    private const string StartUrl = "https://music.youtube.com/?hl=en";

    // Background throttling is disabled on purpose so playback keeps running while hidden in the tray.
    // Background services (component updater, sync, crash reporter, prediction hints, form-autofill
    // sync, ...) are all off: this is a music player, none of them are needed and each one costs
    // RAM/CPU/network in the background. Playback/navigation are unaffected by these flags.
    private const string BrowserArgs =
        "--enable-gpu-rasterization --enable-zero-copy --ignore-gpu-blocklist " +
        "--disable-background-timer-throttling --disable-renderer-backgrounding " +
        "--disable-backgrounding-occluded-windows " +
        "--disable-background-networking --disable-component-update --disable-sync " +
        "--disable-domain-reliability --disable-breakpad --disable-extensions " +
        "--no-first-run --no-default-browser-check " +
        "--disable-features=TranslateUI,Translate,PDFViewer,CalculateNativeWinOcclusion," +
        "OptimizationHints,AutofillServerCommunication,InterestFeedContentSuggestions " +
        // Gives the Browser browser process the same Windows identity, so the media card shows "YouTube Music".
        "--app-user-model-id=" + Program.AppId;

    // Ctrl+P (print) and Ctrl+S (save page) do nothing. The page sees the key first and cancels it.
    private const string BlockPrintSaveScript = """
        (() => {
            if (window.__ytmNoPrint) return;
            window.__ytmNoPrint = true;
            window.addEventListener('keydown', e => {
                const k = (e.key || '').toLowerCase();
                if ((e.ctrlKey || e.metaKey) && !e.altKey && (k === 'p' || k === 's')) {
                    e.preventDefault();
                    e.stopImmediatePropagation();
                }
            }, true);
            window.print = () => {};
        })();
        """;

    // Seeks to the saved second and keeps the track paused on startup. Injected only when a
    // saved track is opened; a short guard window stops YouTube from auto-resuming the video.
    private const string RestorePositionScript = """
        (() => {
            if (location.hostname !== 'music.youtube.com') return;
            const r = window.__ytmRestore;
            if (!r || window.__ytmRestoreDone) return;

            let video = null, guard = null;
            const stopGuard = () => {
                if (guard !== null) { clearInterval(guard); guard = null; }
            };
            // Once the user interacts, they are in control - never fight their play click.
            document.addEventListener('pointerdown', stopGuard, true);
            document.addEventListener('keydown', stopGuard, true);

            const apply = () => {
                const v = document.querySelector('video');
                if (!v || v.readyState < 1) return false; // wait for metadata before seeking
                try {
                    const end = isFinite(v.duration) && v.duration > 0 ? v.duration - 0.1 : Infinity;
                    const target = Math.max(0, Math.min(r.position || 0, end));
                    if (Math.abs(v.currentTime - target) > 0.25) v.currentTime = target;
                    video = v;
                    v.pause();
                    window.__ytmRestoreDone = true;

                    // YouTube can call play() again after the document is ready. Hold the pause
                    // briefly, then release so normal playback works immediately on user input.
                    let elapsed = 0;
                    guard = setInterval(() => {
                        elapsed += 100;
                        if (elapsed >= 3000 || !video) { stopGuard(); return; }
                        if (!video.paused) video.pause();
                    }, 100);
                    setTimeout(stopGuard, 3100);
                    return true;
                } catch (e) { return false; }
            };

            const tick = () => { if (!apply()) setTimeout(tick, 100); };
            tick();
        })();
        """;

    // Clicks YTMusic's own home/logo link via the SPA router so the page does not reload
    // and the currently playing song keeps going. Pierces shadow DOM to find the logo link.
    private const string HomeScript = """
        (() => {
            if (location.hostname !== 'music.youtube.com') return false;

            const findLinks = (root) => {
                if (!root) return [];
                const links = root.querySelectorAll('a[href="/"], a[href="https://music.youtube.com/"], a[href=""]');
                return Array.from(links).filter(l => l && l.offsetParent !== null);
            };

            // Main document first.
            const main = findLinks(document);
            if (main.length > 0) { main[0].click(); return true; }

            // Pierce common shadow hosts (ytmusic-nav-bar, ytmusic-header, etc.).
            const hosts = document.querySelectorAll('ytmusic-nav-bar, ytmusic-header, ytmusic-app, ytmusic-logo');
            for (const host of hosts) {
                const shadow = host && host.shadowRoot;
                if (shadow) {
                    const shadowLinks = findLinks(shadow);
                    if (shadowLinks.length > 0) { shadowLinks[0].click(); return true; }
                }
            }

            return false;
        })();
        """;

    // Mutes/unmutes YTMusic's own <video> element (the page's audio only, not the system volume).
    // window.__ytmSetMuted(true|false) is called from ToggleMute(). The re-apply timer only runs
    // while muted (nothing to do otherwise), and catches a new <video> after a song change.
    private const string MuteScript = """
        (() => {
            if (location.hostname !== 'music.youtube.com') return;
            if (window.__ytmMuteHooked) return;
            window.__ytmMuteHooked = true;

            let savedVolume = 1;
            let tick = null;

            const apply = (v, on) => {
                if (!v) return;
                if (on) {
                    if (!v.muted) {
                        if (v.volume > 0) savedVolume = v.volume;
                        v.muted = true;
                        v.volume = 0;
                    }
                } else {
                    v.muted = false;
                    if (v.volume === 0) v.volume = savedVolume > 0 ? savedVolume : 1;
                }
            };

            window.__ytmSetMuted = (on) => {
                apply(document.querySelector('video'), on);
                if (on && tick === null) {
                    tick = setInterval(() => {
                        const v = document.querySelector('video');
                        if (v) apply(v, true); // no-op unless a new (unmuted) video appeared
                    }, 400);
                } else if (!on && tick !== null) {
                    clearInterval(tick);
                    tick = null;
                }
            };
        })();
        """;

    // Reports the current track URL and its exact second to the app. A message is posted when the
    // song changes or the second changes, so playback can be restored at the same minute/second.
    // Never posts during an ad, so an ad can never become the saved track.
    private const string PresenceScript = """
        (() => {
            if (location.hostname !== 'music.youtube.com') return;
            if (window.__ytmPresence || !window.chrome || !window.chrome.webview) return;
            window.__ytmPresence = true;

            let lastId = '', lastPos = -1;
            const post = o => { try { window.ytmHost.postMessage(JSON.stringify(o)); } catch (e) {} };

            setInterval(() => {
                try {
                    const p = document.getElementById('movie_player');
                    if (!p || p.classList.contains('ad-showing')) return;
                    const d = p.getVideoData();
                    const id = d && d.video_id;
                    if (!id || !/^[A-Za-z0-9_-]{11}$/.test(id)) return; // real YTMusic video id only

                    const v = p.querySelector('video') || document.querySelector('video');
                    if (!v || !isFinite(v.currentTime)) return; // no video yet: don't overwrite a saved second with 0
                    const pos = Math.floor(v.currentTime);
                    if (id === lastId && pos === lastPos) return;
                    lastId = id;
                    lastPos = pos;

                    const md = navigator.mediaSession && navigator.mediaSession.metadata;
                    post({
                        playing: true,
                        title: (md && md.title) || (d && d.title) || '',
                        url: 'https://music.youtube.com/watch?v=' + id,
                        id: id,
                        position: pos
                    });
                } catch (e) {}
            }, 1000);
        })();
        """;

    private static readonly string AppDataFolder = Program.AppDataFolder;

    private static readonly string UserDataFolder = Path.Combine(AppDataFolder, "UserData");
    // Encrypted, hidden state file. The old plain-text lasttrack.txt is migrated and removed.
    private static readonly string LastTrackFile = Path.Combine(AppDataFolder, "playback.dat");
    private static readonly string LegacyLastTrackFile = Path.Combine(AppDataFolder, "lasttrack.txt");

    private readonly Browser webView = new()
    {
        Dock = DockStyle.Fill,
        Visible = false,
        Margin = Padding.Empty,
        DefaultBackgroundColor = Color.FromArgb(3, 3, 3)
    };

    private NotifyIcon trayIcon = null!;
    private ContextMenuStrip trayMenu = null!;
    private Icon? trayIconImage;
    private SplashForm? splashScreen;
    private System.Windows.Forms.Timer? startupTimer;
    private bool startupFinished;
    private bool allowClose;
    private FormWindowState lastState = FormWindowState.Normal;
    private bool? appliedLightTheme;
    private bool signingIn;
    private bool muted; // YTMusic's own audio only (never the system volume)
    // Fast in-memory playback state. Seconds change here every tick; the disk is touched
    // only once, when the app really closes.
    private readonly PlaybackState _state = new();
    private bool? memoryLow; // last MemoryUsageTargetLevel pushed to Browser (null = not set yet)
    private SettingsForm? settingsWindow;

    internal sealed class PlaybackState
    {
        public string Url { get; set; } = "";
        public double PositionSeconds { get; set; }
        public string SavedAt { get; set; } = ""; // yyyy-MM-dd HH:mm:ss
    }

    [DllImport("user32.dll")]
    private static extern bool SetForegroundWindow(IntPtr hWnd);

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    public Form1()
    {
        ShowSplash();
        InitializeComponent();

        // Safety net: never leave the splash up forever if no track is ever reported.
        startupTimer = new System.Windows.Forms.Timer { Interval = 12000 };
        startupTimer.Tick += (_, _) => FinishStartup();
        startupTimer.Start();

        string icoPath = Path.Combine(AppContext.BaseDirectory, "ytmusic.ico");
        Icon = File.Exists(icoPath)
            ? new Icon(icoPath)
            : Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application;

        Opacity = 0;
        BuildChrome();
        SetInitialSize();
        InitializeTray();
        FormClosing += Form1_FormClosing;
        Resize += Form1_Resize;
        ResizeEnd += (s, e) => SaveWindowSettings(); // fires after a drag-resize or a window move
        _ = InitializeWebViewAsync();

        // Check GitHub once on every start; auto-install when enabled in Settings.
        _ = HandleStartupUpdateAsync();
    }

    private async Task HandleStartupUpdateAsync()
    {
        try
        {
            UpdateInfo info = await UpdateChecker.CheckAsync().ConfigureAwait(false);
            if (!info.Available) return;

            AppConfig config = AppConfig.Load();
            if (!config.AutoUpdate) return;
            if (string.Equals(config.LastUpdateAttempt, info.LatestVersion, StringComparison.OrdinalIgnoreCase)) return;

            if (await AutoUpdater.StartAsync(info.LatestVersion).ConfigureAwait(false))
            {
                config.LastUpdateAttempt = info.LatestVersion;
                config.Save();

                // The installer replaces the running files, so close the app first.
                if (IsHandleCreated && !IsDisposed)
                    BeginInvoke(new Action(ExitApp));
                else
                    ExitApp();
            }
        }
        catch { }
    }

    // ---------------------------------------------------------------- window

    private void SetInitialSize()
    {
        StartPosition = FormStartPosition.Manual;

        // Restore the size, position and maximized state from the last session.
        WindowSettings? saved = LoadWindowSettings();
        if (saved != null)
        {
            var r = new Rectangle(
                saved.X, saved.Y,
                Math.Max(saved.Width, MinimumSize.Width),
                Math.Max(saved.Height, MinimumSize.Height));

            if (IsVisibleOnAnyScreen(r)) // skip if that monitor is no longer connected
            {
                Size = r.Size;
                Location = r.Location;
                if (saved.Maximized)
                {
                    WindowState = FormWindowState.Maximized;
                    lastState = FormWindowState.Maximized;
                }
                return;
            }
        }

        // First run: a sensible size relative to the work area (taskbar excluded), centered.
        float scale = DeviceDpi / 96f;
        Rectangle wa = Screen.PrimaryScreen?.WorkingArea ?? new Rectangle(0, 0, 1920, 1080);
        int w = Math.Min((int)(1200 * scale), (int)(wa.Width * 0.80));
        int h = Math.Min((int)(800 * scale), (int)(wa.Height * 0.85));
        Size = new Size(w, h);
        Location = new Point(wa.Left + (wa.Width - w) / 2, wa.Top + (wa.Height - h) / 2);
    }

    private static WindowSettings? LoadWindowSettings() =>
        SecureStore.Load<WindowSettings>("window", () => null);

    private void SaveWindowSettings()
    {
        try
        {
            // When maximized or minimized, Bounds is not the "normal" size, so use RestoreBounds.
            Rectangle b = WindowState == FormWindowState.Normal ? Bounds : RestoreBounds;
            bool maximized = WindowState == FormWindowState.Maximized ||
                             (WindowState == FormWindowState.Minimized && lastState == FormWindowState.Maximized);

            SecureStore.Save("window", new WindowSettings
            {
                X = b.X, Y = b.Y, Width = b.Width, Height = b.Height, Maximized = maximized
            });
        }
        catch { }
    }

    private static bool IsVisibleOnAnyScreen(Rectangle r)
    {
        foreach (Screen s in Screen.AllScreens)
        {
            Rectangle i = Rectangle.Intersect(s.WorkingArea, r);
            if (i.Width >= 100 && i.Height >= 100) return true;
        }
        return false;
    }

    private void Form1_Resize(object? sender, EventArgs e)
    {
        // Minimize behaves normally (stays on the taskbar). Only remember the last visible state.
        if (WindowState != FormWindowState.Minimized)
        {
            ApplyEdgePadding();
            btnMax.Glyph = WindowState == FormWindowState.Maximized ? "\uE923" : "\uE922";
            btnMax.Invalidate();
            bool changed = WindowState != lastState;
            lastState = WindowState;
            if (changed) SaveWindowSettings(); // maximize / restore
        }
    }

    private void HideToTray()
    {
        // Going to the tray is a break point: save the current song/second immediately,
        // so it survives even if the process is later killed without a clean exit.
        FlushPlaybackState();

        Hide();
        trayIcon.Visible = true;
        SetMemoryMode(low: true);

        // First time only: tell the user where the app went and how to bring it back.
        try
        {
            AppConfig cfg = AppConfig.Load();
            if (!cfg.TrayHintShown)
            {
                cfg.TrayHintShown = true;
                cfg.Save();
                trayIcon.ShowBalloonTip(3500, "YouTube Music",
                    "Still playing here. Double-click the icon to open.", ToolTipIcon.Info);
            }
        }
        catch { }
    }

    private void Form1_FormClosing(object? sender, FormClosingEventArgs e)
    {
        SaveWindowSettings();

        // The close (X) button sends the app to the tray. Never block Windows shutdown / app exit.
        if (!allowClose && e.CloseReason == CloseReason.UserClosing)
        {
            e.Cancel = true;
            HideToTray();
            return;
        }

        // Final RAM -> disk transfer, exactly once. Atomic temp + move keeps the old
        // record intact if the write is interrupted.
        FlushPlaybackState();

        SystemEvents.UserPreferenceChanged -= OnUserPreferenceChanged;
        SystemEvents.SessionEnding -= OnSessionEnding;
        trayIcon.Visible = false;
        trayIcon.Dispose();
        trayIconImage?.Dispose();
        trayIconImage = null;
    }

    public void RestoreFromTray()
    {
        SetMemoryMode(low: false);
        Show();
        WindowState = lastState == FormWindowState.Maximized
            ? FormWindowState.Maximized
            : FormWindowState.Normal;
        Activate();
        BringToFront();
        SetForegroundWindow(Handle);
        trayIcon.Visible = false;
    }

    // Lower the WebView memory target while hidden; audio keeps playing.
    private void SetMemoryMode(bool low)
    {
        try
        {
            Ytm? c = webView.Ytm;
            if (c == null || memoryLow == low) return; // skip the COM round-trip when unchanged
            memoryLow = low;
            c.MemoryUsageTargetLevel = low
                ? YtmMemoryUsageTargetLevel.Low
                : YtmMemoryUsageTargetLevel.Normal;
        }
        catch { }
    }

    // ---------------------------------------------------------------- splash

    private void ShowSplash()
    {
        try
        {
            splashScreen = new SplashForm(LoadLogo());
            splashScreen.Show();
        }
        catch { splashScreen = null; }
    }

    private void CloseSplash()
    {
        splashScreen?.FadeOutAndClose();
        splashScreen = null;
    }

    /// <summary>
    /// Hide the loading animation and reveal the main window only once the app is ready
    /// (first real playback message), or after a timeout as a fallback.
    /// </summary>
    private void FinishStartup()
    {
        if (startupFinished || IsDisposed) return;
        startupFinished = true;

        startupTimer?.Stop();
        startupTimer?.Dispose();
        startupTimer = null;

        CloseSplash();

        // The user may have sent the app to the tray while it was still loading.
        if (!Visible) return;

        webView.Visible = true;
        Opacity = 1;
        Activate();
    }

    // ---------------------------------------------------------------- chrome assets

    private static Bitmap? LoadLogo()
    {
        try
        {
            string path = Path.Combine(AppContext.BaseDirectory, "logo.png");
            if (!File.Exists(path)) return null;
            using var tmp = Image.FromFile(path);
            return new Bitmap(tmp); // copy so the file is not locked
        }
        catch { return null; }
    }

    // ---------------------------------------------------------------- webview

    private async Task InitializeWebViewAsync()
    {
        try
        {
            content.Controls.Add(webView);
            Text = "YouTube Music";
            BackColor = Color.FromArgb(3, 3, 3);

            string cefData = Path.Combine(AppDataFolder, "CefUserData");
            Directory.CreateDirectory(cefData);

            var options = new YtmEnvironmentOptions(additionalBrowserArguments: BrowserArgs, language: "en-US");
            var env = await YtmEnvironment.CreateAsync(
                browserExecutableFolder: null,
                userDataFolder: cefData,
                options: options);
            await webView.EnsureYtmAsync(env);

            // Default zoom 80% (matches the original YTMusic desktop feel).
            try { webView.ZoomFactor = 0.8; } catch { }

            Ytm core = webView.Ytm;
            core.Settings.AreDevToolsEnabled = false;

            // Print and Save are disabled: Ctrl+P / Ctrl+S are swallowed by BlockPrintSaveScript and
            // the right-click menu has no such entries.
            core.ContextMenuRequested += OnContextMenuRequested;

            // Never show the browser's "Leave site?" / alert dialogs (e.g. when Home is clicked).
            // The page can still request them internally; we silently accept them instead.
            core.Settings.AreDefaultScriptDialogsEnabled = false;
            core.ScriptDialogOpening += OnScriptDialogOpening;

            core.Settings.IsStatusBarEnabled = false;
            core.Settings.IsSwipeNavigationEnabled = false;

            // The page only needs chrome.webview messaging. Host objects, form autofill and touch
            // pinch-zoom are extra per-page work and pinch would fight the fixed 80% zoom.
            core.Settings.AreHostObjectsAllowed = false;
            core.Settings.IsGeneralAutofillEnabled = false;
            core.Settings.IsPinchZoomEnabled = false;

            // Runs once per document, before the page's own scripts.
            await core.AddScriptToExecuteOnDocumentCreatedAsync(BlockPrintSaveScript);

            // Keeps YTMusic muted while the mute button is on (survives song changes).
            await core.AddScriptToExecuteOnDocumentCreatedAsync(MuteScript);

            // PresenceScript also reports the current track so the app can resume it after restart.
            await core.AddScriptToExecuteOnDocumentCreatedAsync(PresenceScript);
            core.WebMessageReceived += OnWebMessageReceived;
            core.NavigationCompleted += (s, e) => ApplyMuteState();

            core.NewWindowRequested += (s, e) =>
            {
                e.Handled = true;
                if (Uri.TryCreate(e.Uri, UriKind.Absolute, out Uri? uri) &&
                    (uri.Scheme == Uri.UriSchemeHttps || uri.Scheme == Uri.UriSchemeHttp))
                {
                    core.Navigate(uri.ToString());
                }
            };

            core.HistoryChanged += (s, e) => UpdateNavButtons();
            core.SourceChanged += (s, e) => UpdateNavButtons();

            core.DocumentTitleChanged += (s, e) =>
            {
                Text = string.IsNullOrEmpty(core.DocumentTitle) ? "YouTube Music" : core.DocumentTitle;
            };

            core.NavigationStarting += OnNavigationStarting;
            core.NavigationCompleted += OnFirstNavigationCompleted;

            PlaybackState? saved = LoadPlaybackState();
            string startUrl = saved?.Url ?? StartUrl;
            if (saved != null)
            {
                // The init script defines the target second inside the new document, then seeks
                // there and pauses as soon as the video is ready. No autoplay flag is used.
                string position = saved.PositionSeconds.ToString("R", CultureInfo.InvariantCulture);
                await core.AddScriptToExecuteOnDocumentCreatedAsync(
                    "window.__ytmRestore = { position: " + position + " };\n" + RestorePositionScript);

            }
            webView.Source = new Uri(startUrl);
        }
        catch (Exception ex)
        {
            FinishStartup();
            MessageBox.Show(
                $"Browser initialization error: {ex.Message}\n\n" +
                "Make sure the Microsoft Edge Browser Runtime is installed.",
                "Error", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    // After a successful sign-in Google can land on the account page (myaccount.google.com)
    // instead of going back to YouTube Music. Send the user back to the home page, but only
    // right after a sign-in. Everything on accounts.google.com (password, verification,
    // 2-step prompts, account chooser) is left completely alone.
    private void OnNavigationStarting(object? sender, YtmNavigationStartingEventArgs e)
    {
        if (!Uri.TryCreate(e.Uri, UriKind.Absolute, out Uri? uri)) return;

        switch (uri.Host)
        {
            case "accounts.google.com":
                signingIn = true;
                break;

            case "music.youtube.com":
                signingIn = false;
                break;

            case "myaccount.google.com":
                if (signingIn || uri.Query.Contains("sign_in_no_continue"))
                {
                    signingIn = false;
                    e.Cancel = true;
                    BeginInvoke(new Action(() => webView.Ytm.Navigate(StartUrl)));
                }
                break;
        }
    }

    // Browser's Name is the unlocalized lower-camel-case item name, so this works in every
    // Windows/Browser language. Visible Label values are deliberately NOT used.
    // Several names are listed because Browser changed a few between runtime versions.
    private static readonly HashSet<string> BlockedContextMenuItems = new(StringComparer.OrdinalIgnoreCase)
    {
        // Navigation (the app has its own back/home/forward buttons)
        "back", "forward", "reload", "refresh",
        // Image / link actions the user does not want
        "copyImage", "copyImageLink", "copyImageLocation", "saveImageAs", "saveLinkAs", "openLinkInNewWindow",
        // Developer / extra tools and printing / saving
        "moreTools", "inspect", "inspectElement", "webCapture", "getImageDescriptionsFromMicrosoft",
        "print", "saveAs", "savePageAs", "saveVideoAs", "saveAudioAs", "saveFrameAs"
    };

    private static bool IsBlockedContextMenuItem(YtmContextMenuItem item) =>
        BlockedContextMenuItems.Contains(item.Name);

    private void OnContextMenuRequested(object? sender, YtmContextMenuRequestedEventArgs e)
    {
        for (int i = e.MenuItems.Count - 1; i >= 0; i--)
        {
            if (IsBlockedContextMenuItem(e.MenuItems[i]))
                e.MenuItems.RemoveAt(i);
        }

        // Drop leading / trailing / duplicate separators left behind by the removals.
        for (int i = e.MenuItems.Count - 1; i >= 0; i--)
        {
            bool separator = e.MenuItems[i].Kind == YtmContextMenuItemKind.Separator;
            bool neighbourIsSeparator =
                (i > 0 && e.MenuItems[i - 1].Kind == YtmContextMenuItemKind.Separator) ||
                (i < e.MenuItems.Count - 1 && e.MenuItems[i + 1].Kind == YtmContextMenuItemKind.Separator);
            if (separator && (i == 0 || i == e.MenuItems.Count - 1 || neighbourIsSeparator))
                e.MenuItems.RemoveAt(i);
        }
    }

    // Auto-accept JavaScript dialogs so navigation (Home, Back, links) never asks to leave the site.
    private static void OnScriptDialogOpening(object? sender, YtmScriptDialogOpeningEventArgs e) =>
        e.Accept();

    // The saved state only ever holds a canonical music.youtube.com/watch link. Both the file
    // and the messages coming from the page go through this whitelist before they are used.
    private static bool TryBuildYtMusicUrl(string? id, out string url)
    {
        url = "";
        if (id == null || id.Length != 11) return false;
        foreach (char c in id)
        {
            bool letterOrDigit = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') ||
                                 (c >= '0' && c <= '9');
            if (!(letterOrDigit || c == '-' || c == '_')) return false;
        }
        url = "https://music.youtube.com/watch?v=" + id;
        return true;
    }

    private static bool TryGetYtMusicUrl(string? raw, out string url)
    {
        url = "";
        string? text = raw?.Trim();
        if (string.IsNullOrWhiteSpace(text)) return false;
        if (!Uri.TryCreate(text, UriKind.Absolute, out Uri? u) || u == null) return false;
        if (!string.Equals(u.Scheme, Uri.UriSchemeHttps, StringComparison.OrdinalIgnoreCase)) return false;
        if (!string.Equals(u.Host, "music.youtube.com", StringComparison.OrdinalIgnoreCase)) return false;
        if (u.AbsolutePath != "/watch") return false;

        string? id = null;
        foreach (string part in u.Query.TrimStart('?').Split('&'))
        {
            string[] kv = part.Split(new[] { '=' }, 2);
            if (kv.Length == 2 && kv[0] == "v") { id = Uri.UnescapeDataString(kv[1]); break; }
        }
        return TryBuildYtMusicUrl(id, out url);
    }

    // Disk is read once at startup into the in-memory _state. Playback ticks only touch RAM.
    private PlaybackState? LoadPlaybackState()
    {
        try
        {
            MigrateLegacyLastTrack();
            if (!File.Exists(LastTrackFile)) return null;

            byte[] encrypted = File.ReadAllBytes(LastTrackFile);
            byte[] plain = ProtectedData.Unprotect(encrypted, null, DataProtectionScope.CurrentUser);
            PlaybackState? state = Json.Deserialize<PlaybackState>(Encoding.UTF8.GetString(plain));
            if (state == null || !TryGetYtMusicUrl(state.Url, out string saved)) return null;

            state.Url = saved;
            double position = state.PositionSeconds;
            state.PositionSeconds = Compat.IsFinite(position) ? Compat.Clamp(position, 0, 86400) : 0;

            _state.Url = state.Url;
            _state.PositionSeconds = state.PositionSeconds;
            _state.SavedAt = state.SavedAt;
            return state;
        }
        catch { }
        return null;
    }

    private void MigrateLegacyLastTrack()
    {
        try
        {
            if (!File.Exists(LegacyLastTrackFile)) return;
            if (!File.Exists(LastTrackFile) &&
                TryGetYtMusicUrl(File.ReadAllText(LegacyLastTrackFile), out string legacy))
            {
                _state.Url = legacy;
                _state.PositionSeconds = 0;
            }
            File.Delete(LegacyLastTrackFile);
        }
        catch { }
    }

    // One disk write, on real exit: temp file first, then atomic replace.
    private void FlushPlaybackState()
    {
        try
        {
            if (string.IsNullOrEmpty(_state.Url)) return;

            _state.SavedAt = DateTime.Now.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture);
            byte[] encrypted = ProtectedData.Protect(
                Encoding.UTF8.GetBytes(Json.Serialize(_state)),
                null, DataProtectionScope.CurrentUser);

            string tmp = LastTrackFile + ".tmp";
            File.WriteAllBytes(tmp, encrypted);

            if (File.Exists(LastTrackFile))
                File.SetAttributes(LastTrackFile, FileAttributes.Normal);
            Compat.MoveOverwrite(tmp, LastTrackFile);
        }
        catch { }
    }

    private void OnWebMessageReceived(object? sender, YtmWebMessageReceivedEventArgs e)
    {
        try
        {
            Dictionary<string, object>? r = Json.Object(e.WebMessageAsJson);
            if (r == null || !Json.Bool(r, "playing")) return;

            string Str(string name) => Json.String(r, name) ?? "";

            double position = Compat.Clamp(Json.Number(r, "position"), 0, 86400);

            // Prefer the id reported by the page; fall back to validating its URL.
            bool valid = TryBuildYtMusicUrl(Str("id"), out string url);
            if (!valid) valid = TryGetYtMusicUrl(Str("url"), out url);
            if (!valid) return;

            // Real playback data arrived: the app is ready, end the loading animation.
            FinishStartup();

            // Seconds live only in RAM. A song change is a meaningful break point,
            // so persist the new track immediately (cheap: one write per song, not per second).
            bool trackChanged = url != _state.Url;
            bool secondChanged = Math.Abs(position - _state.PositionSeconds) >= 0.5;
            if (!trackChanged && !secondChanged) return;

            _state.Url = url;
            _state.PositionSeconds = position;
            if (trackChanged) FlushPlaybackState();
        }
        catch { }
    }

    private void OnFirstNavigationCompleted(object? sender, YtmNavigationCompletedEventArgs e)
    {
        webView.Ytm.NavigationCompleted -= OnFirstNavigationCompleted;
        // Page navigation alone is not "ready". The splash stays until real playback
        // data arrives (or the startup timeout fires).
    }

    // ---------------------------------------------------------------- tray

    private void InitializeTray()
    {
        // Text-only menu with no empty image/check column: compact and clean next to the clock.
        trayMenu = new ContextMenuStrip
        {
            ShowImageMargin = false,
            ShowCheckMargin = false,
            Font = new Font("Segoe UI", 10f)
        };

        // Windows 11: let DWM round the popup like native shell menus. Older Windows ignores this.
        trayMenu.HandleCreated += (_, _) =>
        {
            try
            {
                int round = 2; // DWMWCP_ROUND
                DwmSetWindowAttribute(trayMenu.Handle, 33, ref round, sizeof(int));
            }
            catch { }
        };

        ToolStripMenuItem AddItem(string text, Action action, bool separatorBefore = false)
        {
            if (separatorBefore) trayMenu.Items.Add(new ToolStripSeparator());
            var item = new ToolStripMenuItem(text, null, (_, _) => action())
            {
                Padding = new Padding(S(9), S(7), S(9), S(7))
            };
            trayMenu.Items.Add(item);
            return item;
        }

        AddItem("Play / Pause", () => RunPlayerScript(JsPlayPause));
        AddItem("Next track", () => RunSkipScript(JsNext));
        AddItem("Previous track", () => RunSkipScript(JsPrevious));
        AddItem("Settings", OpenSettings, separatorBefore: true);
        AddItem("Exit", ExitApp, separatorBefore: true);

        // Use the small icon frame that Windows actually displays in the notification area.
        // A full-size form icon gets downscaled by the shell and looks blurry there.
        trayIconImage = LoadTrayIcon();
        trayIcon = new NotifyIcon
        {
            Icon = trayIconImage,
            Text = "YouTube Music - double-click to open",
            ContextMenuStrip = trayMenu,
            Visible = false
        };
        // Double-click is the documented gesture. A single click must not hide the icon,
        // otherwise the second click never reaches it and the double-click never fires.
        trayIcon.MouseDoubleClick += (s, e) =>
        {
            if (e.Button == MouseButtons.Left) RestoreFromTray();
        };

        ApplyTheme();
        SystemEvents.UserPreferenceChanged += OnUserPreferenceChanged;
        SystemEvents.SessionEnding += OnSessionEnding;
    }

    private static Icon LoadTrayIcon()
    {
        try
        {
            string icoPath = Path.Combine(AppContext.BaseDirectory, "ytmusic.ico");
            if (File.Exists(icoPath))
                return new Icon(icoPath, SystemInformation.SmallIconSize);
        }
        catch { }

        try
        {
            using Icon? appIcon = Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            if (appIcon != null) return (Icon)appIcon.Clone();
        }
        catch { }

        return (Icon)SystemIcons.Application.Clone();
    }

    private void ExitApp()
    {
        allowClose = true;
        Application.Exit();
    }

    // ---------------------------------------------------------------- media keys

    // Works while the app is in the background or hidden in the tray.
    //   Media Play/Pause, Next, Previous, Stop keys: caught by a low-level keyboard hook (below)
    //   Ctrl+Alt+Space = play/pause, Ctrl+Alt+Right = next, Ctrl+Alt+Left = previous: global hotkeys
    [DllImport("user32.dll")]
    private static extern bool RegisterHotKey(IntPtr hWnd, int id, uint fsModifiers, uint vk);

    [DllImport("user32.dll")]
    private static extern bool UnregisterHotKey(IntPtr hWnd, int id);

    private const int WM_HOTKEY = 0x0312;
    private const uint MOD_ALT = 0x0001, MOD_CONTROL = 0x0002, MOD_NOREPEAT = 0x4000;

    // Hotkey configuration is loaded from encrypted %LocalAppData%\YTMDesktop\hotkeys.dat (see HotkeyConfig).
    // Defaults: Play/Pause = Alt+Space, Next = Alt+E, Previous = Alt+Q, Mute = Alt+M.

    private const string JsPlayPause =
        "(()=>{const b=document.querySelector('ytmusic-player-bar .play-pause-button');" +
        "if(b){b.click();return;}const v=document.querySelector('video');if(v){v.paused?v.play():v.pause();}})()";

    private const string JsNext =
        "(()=>{const b=document.querySelector('ytmusic-player-bar .next-button');if(b)b.click();})()";

    private const string JsPrevious =
        "(()=>{const b=document.querySelector('ytmusic-player-bar .previous-button');if(b)b.click();})()";

    // Stop = pause (nothing happens when already paused)
    private const string JsStop =
        "(()=>{const v=document.querySelector('video');if(v&&!v.paused){" +
        "const b=document.querySelector('ytmusic-player-bar .play-pause-button');if(b)b.click();else v.pause();}})()";

    private void RegisterHotKeys()
    {
        var cfg = HotkeyConfig.Load();
        var list = new (int Id, uint Mod, uint Vk)[]
        {
            (5, cfg.PlayPauseMod, cfg.PlayPauseVk),
            (6, cfg.NextMod, cfg.NextVk),
            (7, cfg.PrevMod, cfg.PrevVk),
            (8, cfg.MuteMod, cfg.MuteVk),
        };
        // If another app already owns a key, Windows refuses it and we simply skip that one.
        foreach (var (id, mod, vk) in list)
        {
            if (vk == 0) continue;
            try { RegisterHotKey(Handle, id, mod | MOD_NOREPEAT, vk); } catch { }
        }
    }

    private void UnregisterHotKeys()
    {
        foreach (int id in new[] { 5, 6, 7, 8 })
            try { UnregisterHotKey(Handle, id); } catch { }
    }

    // The media keys are caught with a low-level keyboard hook instead of RegisterHotKey. RegisterHotKey fails
    // when another app (a browser that is playing music, for example) already owns the keys; the hook still sees them.
    private delegate IntPtr LowLevelKeyboardProc(int nCode, IntPtr wParam, IntPtr lParam);

    [StructLayout(LayoutKind.Sequential)]
    private struct KBDLLHOOKSTRUCT
    {
        public uint vkCode, scanCode, flags, time;
        public IntPtr dwExtraInfo;
    }

    [DllImport("user32.dll", SetLastError = true)]
    private static extern IntPtr SetWindowsHookEx(int idHook, LowLevelKeyboardProc lpfn, IntPtr hMod, uint dwThreadId);

    [DllImport("user32.dll")]
    private static extern bool UnhookWindowsHookEx(IntPtr hhk);

    [DllImport("user32.dll")]
    private static extern IntPtr CallNextHookEx(IntPtr hhk, int nCode, IntPtr wParam, IntPtr lParam);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)]
    private static extern IntPtr GetModuleHandle(string? lpModuleName);

    private IntPtr keyboardHook = IntPtr.Zero;
    private LowLevelKeyboardProc? keyboardProc; // keep a reference so the delegate is not garbage collected
    private uint heldMediaKey;

    private void InstallMediaKeyHook()
    {
        try
        {
            keyboardProc = MediaKeyHookProc;
            keyboardHook = SetWindowsHookEx(13, keyboardProc, GetModuleHandle(null), 0); // 13 = WH_KEYBOARD_LL
        }
        catch { }
    }

    private void RemoveMediaKeyHook()
    {
        if (keyboardHook == IntPtr.Zero) return;
        UnhookWindowsHookEx(keyboardHook);
        keyboardHook = IntPtr.Zero;
    }

    private IntPtr MediaKeyHookProc(int nCode, IntPtr wParam, IntPtr lParam)
    {
        if (nCode >= 0 && webView.Ytm != null && IsHandleCreated)
        {
            var kb = Marshal.PtrToStructure<KBDLLHOOKSTRUCT>(lParam);
            string? js = kb.vkCode switch
            {
                0xB3 => JsPlayPause, // VK_MEDIA_PLAY_PAUSE
                0xB0 => "NEXT",      // VK_MEDIA_NEXT_TRACK
                0xB1 => "PREVIOUS",  // VK_MEDIA_PREV_TRACK
                0xB2 => JsStop,      // VK_MEDIA_STOP
                _ => null
            };

            if (js != null)
            {
                int msg = wParam.ToInt32();
                bool keyDown = msg == 0x0100 || msg == 0x0104; // WM_KEYDOWN / WM_SYSKEYDOWN
                if (keyDown)
                {
                    if (heldMediaKey != kb.vkCode) // ignore auto-repeat while the key is held
                    {
                        heldMediaKey = kb.vkCode;
                        string script = js;
                        BeginInvoke(new Action(() =>
                        {
                            if (script == "NEXT") RunSkipScript(JsNext);
                            else if (script == "PREVIOUS") RunSkipScript(JsPrevious);
                            else RunPlayerScript(script);
                        }));
                    }
                }
                else
                {
                    heldMediaKey = 0;
                }
                return (IntPtr)1; // swallow it so no other app reacts to the same key press
            }
        }
        return CallNextHookEx(keyboardHook, nCode, wParam, lParam);
    }

    private void RunPlayerScript(string js)
    {
        try
        {
            if (webView.Ytm != null)
                _ = webView.Ytm.ExecuteScriptAsync(js);
        }
        catch { }
    }

    // Without YouTube Premium, ads must be watched: ignore next/previous while one is playing.
    private async void RunSkipScript(string js)
    {
        if (await IsAdPlayingAsync()) return;
        RunPlayerScript(js);
    }

    private async Task<bool> IsAdPlayingAsync()
    {
        try
        {
            if (webView.Ytm == null) return false;
            string result = await webView.Ytm.ExecuteScriptAsync(
                "(()=>{const p=document.getElementById('movie_player');" +
                "return !!(p&&p.classList&&p.classList.contains('ad-showing'));})()");
            return result.Trim().Equals("true", StringComparison.OrdinalIgnoreCase);
        }
        catch { return false; }
    }

    // ---------------------------------------------------------------- mute (YTMusic's own audio only)

    private void ToggleMute()
    {
        muted = !muted;
        ApplyMuteState();
        UpdateMuteGlyph();
    }

    private void ApplyMuteState()
    {
        // CEF has no persistent injected helper here; set the page's <video> directly.
        RunPlayerScript("(()=>{const v=document.querySelector('video');if(v){" +
                        (muted ? "v.muted=true;v.volume=0;" : "v.muted=false;v.volume=1;") +
                        "}return 'ok';})()");
    }

    private void UpdateMuteGlyph()
    {
        if (btnMute == null) return;
        btnMute.Glyph = muted ? "\uE74F" : "\uE767"; // Mute / Volume
        tips.SetToolTip(btnMute, muted ? "Unmute YTMusic" : "Mute YTMusic");
        btnMute.Invalidate();
    }

    private const int WM_NCHITTEST = 0x0084, WM_GETMINMAXINFO = 0x0024, WM_APPCOMMAND = 0x0319;

    protected override void WndProc(ref Message m)
    {
        switch (m.Msg)
        {
            case WM_HOTKEY:
                switch (m.WParam.ToInt32())
                {
                    case 5: RunPlayerScript(JsPlayPause); break;
                    case 6: RunSkipScript(JsNext); break;
                    case 7: RunSkipScript(JsPrevious); break;
                    case 8: ToggleMute(); break;
                }
                return;

            case WM_NCHITTEST:
                base.WndProc(ref m);
                if ((int)m.Result == 1) // HTCLIENT: decide here (resize edges, drag area)
                    m.Result = (IntPtr)HitTest(m.LParam);
                return;

            case WM_GETMINMAXINFO:
                // Maximize to the work area (not over the taskbar) on whichever monitor the window is on.
                if (ApplyMinMaxInfo(m.HWnd, m.LParam))
                {
                    m.Result = IntPtr.Zero;
                    return;
                }
                break;

            case WM_APPCOMMAND: // mouse back/forward buttons, keyboard browser keys
                int cmd = (int)((m.LParam.ToInt64() >> 16) & 0xFFF);
                if (cmd == 1) { GoBack(); m.Result = (IntPtr)1; return; }
                if (cmd == 2) { GoForward(); m.Result = (IntPtr)1; return; }
                break;
        }
        base.WndProc(ref m);
    }

    protected override CreateParams CreateParams
    {
        get
        {
            // The window has no native frame; keep the minimize/maximize/system-menu abilities.
            CreateParams cp = base.CreateParams;
            cp.Style |= 0x00020000 | 0x00010000 | 0x00080000; // WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU
            return cp;
        }
    }

    private int HitTest(IntPtr lParam)
    {
        long lp = lParam.ToInt64();
        int x = (short)(lp & 0xFFFF), y = (short)((lp >> 16) & 0xFFFF);
        Point pt = PointToClient(new Point(x, y));

        if (WindowState == FormWindowState.Normal)
        {
            int edge = S(6);
            bool left = pt.X < edge, right = pt.X >= ClientSize.Width - edge;
            bool top = pt.Y < S(4), bottom = pt.Y >= ClientSize.Height - edge;
            if (top && left) return 13;      // HTTOPLEFT
            if (top && right) return 14;     // HTTOPRIGHT
            if (bottom && left) return 16;   // HTBOTTOMLEFT
            if (bottom && right) return 17;  // HTBOTTOMRIGHT
            if (left) return 10;             // HTLEFT
            if (right) return 11;            // HTRIGHT
            if (top) return 12;              // HTTOP
            if (bottom) return 15;           // HTBOTTOM
        }
        if (pt.Y < titleBar.Height) return 2; // HTCAPTION: drag, double-click to maximize, snap
        return 1;                             // HTCLIENT
    }

    private bool ApplyMinMaxInfo(IntPtr hwnd, IntPtr lParam)
    {
        try
        {
            IntPtr monitor = NativeMethods.MonitorFromWindow(hwnd, 2); // MONITOR_DEFAULTTONEAREST
            var mi = new NativeMethods.MONITORINFO { cbSize = Marshal.SizeOf<NativeMethods.MONITORINFO>() };
            if (monitor == IntPtr.Zero || !NativeMethods.GetMonitorInfo(monitor, ref mi)) return false;

            var mmi = Marshal.PtrToStructure<NativeMethods.MINMAXINFO>(lParam);
            mmi.ptMaxPosition.X = Math.Abs(mi.rcWork.Left - mi.rcMonitor.Left);
            mmi.ptMaxPosition.Y = Math.Abs(mi.rcWork.Top - mi.rcMonitor.Top);
            mmi.ptMaxSize.X = mi.rcWork.Right - mi.rcWork.Left;
            mmi.ptMaxSize.Y = mi.rcWork.Bottom - mi.rcWork.Top;
            mmi.ptMinTrackSize.X = MinimumSize.Width;
            mmi.ptMinTrackSize.Y = MinimumSize.Height;
            Marshal.StructureToPtr(mmi, lParam, true);
            return true;
        }
        catch { return false; }
    }

    // ---------------------------------------------------------------- custom title bar
    // Layout: [icon] [back] [forward] [title ........................] [min] [max] [close]

    private const int TitleBarHeight = 34; // logical px at 100% scaling
    private const int EdgePx = 5;          // invisible-looking gutter that provides the resize grip

    private HitTransparentPanel titleBar = null!;
    private HitTransparentPanel content = null!;
    private ChromeButton btnBack = null!, btnHome = null!, btnForward = null!, btnMin = null!, btnMax = null!, btnClose = null!, btnSettings = null!, btnMute = null!;
    private readonly Font titleFont = new("Segoe UI", 9f);
    private readonly ToolTip tips = new();
    private Bitmap? titleLogo;

    private int S(int v) => (int)Math.Round(v * DeviceDpi / 96f);

    private void BuildChrome()
    {
        titleLogo = LoadLogo();

        content = new HitTransparentPanel { Dock = DockStyle.Fill, BackColor = Color.FromArgb(3, 3, 3) };
        titleBar = new HitTransparentPanel { Dock = DockStyle.Top };
        titleBar.Paint += TitleBar_Paint;
        titleBar.SizeChanged += (s, e) => LayoutTitleBar();

        btnBack = new ChromeButton { Glyph = "\uE72B", Enabled = false };
        btnHome = new ChromeButton { Glyph = "\uE80F" };
        btnForward = new ChromeButton { Glyph = "\uE72A", Enabled = false };
        btnSettings = new ChromeButton { Glyph = "\uE713" };
        btnMute = new ChromeButton { Glyph = "\uE767" }; // Volume / Mute toggle (YTMusic's own audio only)
        btnMin = new ChromeButton { Glyph = "\uE921" };
        btnMax = new ChromeButton { Glyph = "\uE922" };
        btnClose = new ChromeButton { Glyph = "\uE8BB", IsClose = true };

        btnBack.Click += (s, e) => GoBack();
        btnHome.Click += (s, e) => GoHome();
        btnForward.Click += (s, e) => GoForward();
        btnSettings.Click += (s, e) => OpenSettings();
        btnMute.Click += (s, e) => ToggleMute();
        btnMin.Click += (s, e) => WindowState = FormWindowState.Minimized;
        btnMax.Click += (s, e) =>
            WindowState = WindowState == FormWindowState.Maximized ? FormWindowState.Normal : FormWindowState.Maximized;
        btnClose.Click += (s, e) => Close(); // goes to the tray, see Form1_FormClosing

        tips.SetToolTip(btnBack, "Back (Alt+Left)");
        tips.SetToolTip(btnHome, "Home");
        tips.SetToolTip(btnForward, "Forward (Alt+Right)");
        tips.SetToolTip(btnSettings, "Settings");
        tips.SetToolTip(btnMute, "Mute YTMusic");

        titleBar.Controls.AddRange(new Control[] { btnBack, btnHome, btnForward, btnSettings, btnMute, btnMin, btnMax, btnClose });

        // Fill control first, Top control second, so the title bar is docked before the content.
        Controls.Add(content);
        Controls.Add(titleBar);

        ApplyEdgePadding();
        LayoutTitleBar();
    }

    private void ApplyEdgePadding()
    {
        // The gutter around the page is what the mouse grabs for resizing; not needed when maximized.
        int e = WindowState == FormWindowState.Maximized ? 0 : S(EdgePx);
        content.Padding = new Padding(e, 0, e, e);
        int h = S(TitleBarHeight);
        if (titleBar.Height != h) titleBar.Height = h;
    }

    private void LayoutTitleBar()
    {
        int h = S(TitleBarHeight), cw = S(46), nw = S(40), w = titleBar.Width;
        btnClose.SetBounds(w - cw, 0, cw, h);
        btnMax.SetBounds(w - 2 * cw, 0, cw, h);
        btnMin.SetBounds(w - 3 * cw, 0, cw, h);
        btnSettings.SetBounds(w - 4 * cw, 0, cw, h);
        btnMute.SetBounds(w - 5 * cw, 0, cw, h);
        btnBack.SetBounds(S(36), 0, nw, h);
        btnHome.SetBounds(S(36) + nw, 0, nw, h);
        btnForward.SetBounds(S(36) + 2 * nw, 0, nw, h);
    }

    private void TitleBar_Paint(object? sender, PaintEventArgs e)
    {
        int h = titleBar.Height;
        int icon = S(16);

        if (titleLogo != null)
        {
            e.Graphics.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
            e.Graphics.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            e.Graphics.DrawImage(titleLogo, new Rectangle(S(12), (h - icon) / 2, icon, icon));
        }

        int textLeft = S(36) + 3 * S(40) + S(8);
        int textRight = titleBar.Width - 5 * S(46) - S(8);
        if (textRight > textLeft)
        {
            TextRenderer.DrawText(e.Graphics, Text, titleFont,
                new Rectangle(textLeft, 0, textRight - textLeft, h), titleBar.ForeColor,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis |
                TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine);
        }
    }

    protected override void OnTextChanged(EventArgs e)
    {
        base.OnTextChanged(e);
        titleBar?.Invalidate(); // the title is drawn by us, not by Windows
    }

    protected override void OnDpiChanged(DpiChangedEventArgs e)
    {
        base.OnDpiChanged(e);
        ApplyEdgePadding();
        LayoutTitleBar();
        titleBar.Invalidate();
    }

    private void GoBack()
    {
        try { if (webView.Ytm is { CanGoBack: true } c) c.GoBack(); } catch { }
    }

    private async void GoHome()
    {
        try
        {
            RestoreFromTray();
            Ytm? core = webView.Ytm;
            if (core == null) return;

            if (Uri.TryCreate(core.Source, UriKind.Absolute, out Uri? current) &&
                string.Equals(current.Host, "music.youtube.com", StringComparison.OrdinalIgnoreCase))
            {
                // Already on the home page: scroll back to the top so the click is visible.
                if (string.IsNullOrEmpty(current.AbsolutePath) || current.AbsolutePath == "/")
                {
                    await core.ExecuteScriptAsync("window.scrollTo(0, 0);");
                    return;
                }

                // On a watch page: trigger YTMusic's SPA router to go home without reloading.
                try
                {
                    string result = await core.ExecuteScriptAsync(HomeScript);
                    if (result == "true") return;
                }
                catch { }
            }

            // Not on YouTube Music at all, or SPA navigation failed: normal navigation.
            core.Navigate(StartUrl);
        }
        catch { }
    }

    private void OpenSettings()
    {
        if (settingsWindow is { IsDisposed: false })
        {
            settingsWindow.WindowState = FormWindowState.Normal;
            settingsWindow.Activate();
            settingsWindow.BringToFront();
            return;
        }

        settingsWindow = new SettingsForm();
        settingsWindow.SettingsSaved += (_, _) => ReloadHotKeys();
        settingsWindow.FormClosed += (_, _) => settingsWindow = null;
        settingsWindow.Show();
    }

    private void ReloadHotKeys()
    {
        UnregisterHotKeys();
        RegisterHotKeys();
    }

    private void GoForward()
    {
        try { if (webView.Ytm is { CanGoForward: true } c) c.GoForward(); } catch { }
    }

    private void UpdateNavButtons()
    {
        Ytm? c = webView.Ytm;
        btnBack.Enabled = c?.CanGoBack ?? false;
        btnForward.Enabled = c?.CanGoForward ?? false;
    }

    private void ApplyChromeTheme(Color bg, Color fg, Color hover)
    {
        titleBar.BackColor = bg;
        titleBar.ForeColor = fg;
        foreach (ChromeButton b in new[] { btnBack, btnHome, btnForward, btnSettings, btnMute, btnMin, btnMax, btnClose })
        {
            b.BackColor = bg;
            b.Fore = fg;
            b.HoverBack = hover;
            b.Invalidate();
        }
        titleBar.Invalidate();
    }

    // ---------------------------------------------------------------- theme

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        ApplyCornerPreference();
        RegisterHotKeys();
        InstallMediaKeyHook();
    }

    protected override void OnHandleDestroyed(EventArgs e)
    {
        UnregisterHotKeys();
        RemoveMediaKeyHook();
        base.OnHandleDestroyed(e);
    }

    // Windows app theme: true = light (white), false = dark (black)
    private static bool IsLightTheme()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            return (key?.GetValue("AppsUseLightTheme") as int?) != 0;
        }
        catch { return true; }
    }

    private void ApplyCornerPreference()
    {
        // Rounded window corners on Windows 11; ignored on older versions.
        try
        {
            int round = 2; // DWMWCP_ROUND
            DwmSetWindowAttribute(Handle, 33, ref round, sizeof(int));
        }
        catch { }
    }

    private void ApplyTheme()
    {
        bool light = IsLightTheme();
        if (appliedLightTheme == light) return;
        appliedLightTheme = light;
        Color bg = light ? Color.White : Color.FromArgb(18, 18, 18);
        Color fg = light ? Color.Black : Color.White;
        Color hover = light ? Color.FromArgb(229, 229, 229) : Color.FromArgb(58, 58, 58);
        Color border = light ? Color.FromArgb(200, 200, 200) : Color.FromArgb(70, 70, 70);
        // Tray menu hover uses the app accent instead of a plain grey highlight.
        Color menuHover = light ? Color.FromArgb(255, 227, 233) : Color.FromArgb(200, 40, 65);

        trayMenu.Renderer = new ToolStripProfessionalRenderer(new ThemeColors(bg, menuHover, border))
        {
            RoundedEdges = false
        };
        trayMenu.BackColor = bg;
        trayMenu.ForeColor = fg;
        foreach (ToolStripItem item in trayMenu.Items)
        {
            item.BackColor = bg;
            item.ForeColor = fg;
        }
        ApplyChromeTheme(bg, fg, hover);
    }

    private void OnSessionEnding(object sender, SessionEndingEventArgs e) => FlushPlaybackState();

    private void OnUserPreferenceChanged(object? sender, UserPreferenceChangedEventArgs e)
    {
        if (e.Category != UserPreferenceCategory.General) return;
        if (IsHandleCreated && !IsDisposed) BeginInvoke(new Action(ApplyTheme));
    }

    private sealed class ThemeColors : ProfessionalColorTable
    {
        private readonly Color bg, hover, border;

        public ThemeColors(Color bg, Color hover, Color border)
        {
            this.bg = bg;
            this.hover = hover;
            this.border = border;
            UseSystemColors = false;
        }

        public override Color ToolStripDropDownBackground => bg;
        public override Color ImageMarginGradientBegin => bg;
        public override Color ImageMarginGradientMiddle => bg;
        public override Color ImageMarginGradientEnd => bg;
        public override Color MenuBorder => border;
        public override Color MenuItemBorder => hover;
        public override Color MenuItemSelected => hover;
        public override Color MenuItemSelectedGradientBegin => hover;
        public override Color MenuItemSelectedGradientEnd => hover;
        public override Color SeparatorDark => border;
        public override Color SeparatorLight => border;
    }
}

internal sealed class WindowSettings
{
    public int X { get; set; }
    public int Y { get; set; }
    public int Width { get; set; }
    public int Height { get; set; }
    public bool Maximized { get; set; }
}
