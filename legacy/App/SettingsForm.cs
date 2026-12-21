using Microsoft.Win32;
using System.Diagnostics;
using System.Drawing.Drawing2D;
using System.Runtime.InteropServices;
using System.Text;

namespace App;

/// <summary>
/// Modeless settings window built with the same custom chrome as the main YTMusic window
/// (logo, Segoe MDL2 title-bar buttons, dark theme, draggable caption).
/// Cards, buttons and hotkey fields are drawn with anti-aliased rounded corners.
/// </summary>
public sealed class SettingsForm : Form
{
    private const int TitleBarHeight = 34;
    private const int WM_NCHITTEST = 0x0084;
    private const int CardRadius = 14;
    private const int ControlRadius = 10;
    private const int FieldHeight = 32;

    private static readonly string AppDataFolder = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "YTMDesktop");
    private static readonly string AppVersion =
        (System.Reflection.Assembly.GetExecutingAssembly().GetName().Version ?? new Version(1, 0, 1)).ToString(3);

    private static readonly bool Light = IsLightTheme();
    private static readonly Color Page = Light ? Color.White : Color.FromArgb(18, 18, 18);
    private static readonly Color Surface = Light ? Color.FromArgb(247, 247, 247) : Color.Black;
    private static readonly Color Field = Light ? Color.White : Color.Black;
    private static readonly Color Border = Light ? Color.FromArgb(222, 222, 222) : Color.FromArgb(56, 56, 56);
    private static readonly Color Accent = Color.FromArgb(240, 50, 80);          // softer YouTube red
    private static readonly Color AccentHover = Color.FromArgb(252, 78, 104);
    private static readonly Color AccentPressed = Color.FromArgb(206, 36, 66);
    private static readonly Color Muted = Light ? Color.FromArgb(96, 96, 96) : Color.FromArgb(160, 160, 160);
    private static readonly Color Fore = Light ? Color.FromArgb(20, 20, 20) : Color.FromArgb(240, 240, 240);
    private static readonly Color Hover = Light ? Color.FromArgb(238, 238, 238) : Color.FromArgb(52, 52, 52);
    private static readonly Color Success = Color.FromArgb(72, 190, 110);
    private static readonly Color Warning = Color.FromArgb(255, 176, 72);
    private static readonly Color Failure = Color.FromArgb(255, 96, 96);

    private readonly ThemedCheckBox chkAutorun = new() { Text = "Start YouTube Music with Windows", AutoSize = true };
    private readonly ThemedCheckBox chkAutoUpdate = new() { Text = "Auto-update when a new version is available", AutoSize = true };
    private readonly RoundedButton btnSave = new() { Text = "Save changes" };
    private readonly RoundedButton btnCancel = new() { Text = "Cancel" };
    private readonly RoundedButton btnUpdate = new() { Text = "Check for updates" };
    private readonly RoundedButton btnReset = new() { Text = "Defaults" };
    private readonly Label updateStatus = new()
    {
        AutoSize = true, Text = "Checking for updates...", ForeColor = Muted
    };
    private readonly LinkLabel linkUpdate = new()
    {
        AutoSize = true, Text = "Open download link", Visible = false
    };
    private readonly TextBox txtPlayPause = NewHotkeyBox();
    private readonly TextBox txtNext = NewHotkeyBox();
    private readonly TextBox txtPrev = NewHotkeyBox();
    private readonly TextBox txtMute = NewHotkeyBox();
    private readonly HotkeyConfig cfg = HotkeyConfig.Load();
    private readonly Label status = new() { AutoSize = true, Text = "" };

    private readonly HitTransparentPanel titleBar = new();
    private readonly Panel buttonPanel = new();

    // Scrolling column: LayoutBody positions the header and cards top-down.
    private readonly Panel body = new()
    {
        Dock = DockStyle.Fill,
        AutoScroll = true
    };
    private bool layingOutBody;

    private readonly ChromeButton btnBack = new() { Glyph = "\uE72B" }; // Back
    private readonly ChromeButton btnMin = new() { Glyph = "\uE921" };  // Minimize
    private readonly ChromeButton btnMax = new() { Glyph = "\uE922" };  // Maximize
    private readonly ChromeButton btnClose = new() { Glyph = "\uE8BB", IsClose = true };
    private readonly Font titleFont = new("Segoe UI Semibold", 9.5f);
    private Bitmap? titleLogo;

    public event EventHandler? SettingsSaved;

    public SettingsForm()
    {
        Text = "YouTube Music  /  Settings";
        AutoScaleMode = AutoScaleMode.Dpi;
        ClientSize = new Size(S(720), S(900));
        MinimumSize = new Size(S(640), S(780));
        StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = FormBorderStyle.None;
        ShowInTaskbar = true;
        BackColor = Page;
        ForeColor = Fore;
        Font = new Font("Segoe UI", 9f * DeviceDpi / 96f);
        try
        {
            string icoPath = Path.Combine(AppContext.BaseDirectory, "ytmusic.ico");
            Icon = File.Exists(icoPath)
                ? new Icon(icoPath)
                : Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application;
        }
        catch { Icon = SystemIcons.Application; }

        BuildTitleBar();
        BuildBody();

        UpdateChecker.ResultChanged += OnUpdateResultChanged;
        FormClosed += (_, _) => UpdateChecker.ResultChanged -= OnUpdateResultChanged;
        ShowUpdateStatus(UpdateChecker.LastResult);

        // Docking is applied from the front of the z-order: Fill first, then the docked edges.
        Controls.Add(body);
        Controls.Add(titleBar);
        Controls.Add(buttonPanel);

        // Always open at the top of the settings list.
        Shown += (_, _) => body.AutoScrollPosition = Point.Empty;

        Resize += (_, _) =>
        {
            btnMax.Glyph = WindowState == FormWindowState.Maximized ? "\uE923" : "\uE922";
            btnMax.Invalidate();
        };
    }

    private int S(int value) => (int)Math.Round(value * DeviceDpi / 96f);

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            titleFont.Dispose();
            titleLogo?.Dispose();
        }
        base.Dispose(disposing);
    }

    // ---------------------------------------------------------------- drawing helpers

    /// <summary>Rounded rectangle path shared by cards, buttons and hotkey fields.</summary>
    private static GraphicsPath RoundedPath(RectangleF r, float radius)
    {
        float d = Math.Max(0f, radius * 2f);
        var path = new GraphicsPath();
        path.AddArc(r.X, r.Y, d, d, 180, 90);
        path.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        path.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        path.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        path.CloseFigure();
        return path;
    }

    // ---------------------------------------------------------------- title bar (same as the app)

    private void BuildTitleBar()
    {
        titleLogo = LoadLogo();
        titleBar.Dock = DockStyle.Top;
        titleBar.Height = S(TitleBarHeight);
        titleBar.BackColor = Page;
        titleBar.ForeColor = Fore;
        titleBar.Paint += TitleBar_Paint;
        titleBar.SizeChanged += (_, _) => LayoutTitleBar();

        foreach (ChromeButton b in new[] { btnBack, btnMin, btnMax, btnClose })
        {
            b.BackColor = Page;
            b.Fore = Fore;
            b.HoverBack = Hover;
        }

        btnBack.Click += (_, _) => Close();
        btnMin.Click += (_, _) => WindowState = FormWindowState.Minimized;
        btnMax.Click += (_, _) => WindowState = WindowState == FormWindowState.Maximized
            ? FormWindowState.Normal : FormWindowState.Maximized;
        btnClose.Click += (_, _) => Close();

        titleBar.Controls.AddRange(new Control[] { btnBack, btnMin, btnMax, btnClose });
        LayoutTitleBar();
    }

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

    private void TitleBar_Paint(object? sender, PaintEventArgs e)
    {
        int h = titleBar.Height;
        int icon = S(18);

        if (titleLogo != null)
        {
            e.Graphics.InterpolationMode = InterpolationMode.HighQualityBicubic;
            e.Graphics.SmoothingMode = SmoothingMode.AntiAlias;
            e.Graphics.DrawImage(titleLogo, new Rectangle(S(13), (h - icon) / 2, icon, icon));
        }

        int textLeft = S(36) + S(40) + S(10);
        int textRight = titleBar.Width - 3 * S(46) - S(10);
        if (textRight > textLeft)
        {
            TextRenderer.DrawText(e.Graphics, Text, titleFont,
                new Rectangle(textLeft, 0, textRight - textLeft, h), Fore,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter | TextFormatFlags.EndEllipsis |
                TextFormatFlags.NoPrefix | TextFormatFlags.SingleLine);
        }
    }

    private void LayoutTitleBar()
    {
        int h = S(TitleBarHeight), cw = S(46), nw = S(40), w = titleBar.Width;
        btnClose.SetBounds(w - cw, 0, cw, h);
        btnMax.SetBounds(w - 2 * cw, 0, cw, h);
        btnMin.SetBounds(w - 3 * cw, 0, cw, h);
        btnBack.SetBounds(S(36), 0, nw, h);
    }

    protected override void OnTextChanged(EventArgs e)
    {
        base.OnTextChanged(e);
        titleBar?.Invalidate();
    }

    protected override void OnDpiChanged(DpiChangedEventArgs e)
    {
        base.OnDpiChanged(e);
        LayoutTitleBar();
        titleBar.Invalidate();
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        // Rounded corners on Windows 11 (ignored on older versions), like the main window.
        try
        {
            int round = 2; // DWMWCP_ROUND
            DwmSetWindowAttribute(Handle, 33, ref round, sizeof(int));
        }
        catch { }
    }

    protected override CreateParams CreateParams
    {
        get
        {
            // No native frame, but keep the system menu / minimize / maximize abilities.
            CreateParams cp = base.CreateParams;
            cp.Style |= 0x00020000 | 0x00010000 | 0x00080000;
            return cp;
        }
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == WM_NCHITTEST)
        {
            base.WndProc(ref m);
            if ((int)m.Result == 1) // HTCLIENT: title bar and resize edges decided here
                m.Result = (IntPtr)HitTest(m.LParam);
            return;
        }
        base.WndProc(ref m);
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

        if (pt.Y < titleBar.Height)
        {
            // Chrome buttons must receive clicks, so report them as client area.
            Point inBar = titleBar.PointToClient(new Point(x, y));
            if (titleBar.GetChildAtPoint(inBar) is ChromeButton) return 1; // HTCLIENT
            return 2;                                                       // HTCAPTION: drag / snap / double-click
        }
        return 1; // HTCLIENT
    }

    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);

    // ---------------------------------------------------------------- body

    private void BuildBody()
    {
        body.BackColor = Page;
        body.Padding = new Padding(S(28), S(20), S(28), S(18));

        Point At(int x, int y) => new(S(x), S(y));
        float fontScale = DeviceDpi / 96f;

        var heading = new Label
        {
            Text = "Settings", AutoSize = true, ForeColor = Fore,
            Font = new Font("Segoe UI Semibold", 20f * fontScale),
            Margin = new Padding(0, 0, 0, S(8))
        };
        var intro = new Label
        {
            Text = "Manage hotkeys, startup behavior and updates here.",
            AutoSize = true, ForeColor = Muted,
            Margin = new Padding(0, 0, 0, S(12))
        };

        // Startup
        var startup = CreateCard("Startup", "Behavior when Windows signs in");
        chkAutorun.Location = At(24, 70);
        chkAutorun.ForeColor = Fore;
        chkAutorun.Checked = IsAutorunEnabled();
        var startupNote = new Label
        {
            Text = "The Close (X) button sends the app to the notification area.",
            AutoSize = true, Location = At(24, 94), ForeColor = Muted
        };
        startup.Controls.AddRange(new Control[] { chkAutorun, startupNote });
        FitCardHeight(startup);

        // Global hotkeys
        var hotkeys = CreateCard("Global hotkeys",
            "Click a box, then press Ctrl / Alt / Shift + key. Esc = disabled.");
        AddHotkeyRow(hotkeys, "Play / Pause", txtPlayPause, 74,
            (mod, vk) => { cfg.PlayPauseMod = mod; cfg.PlayPauseVk = vk; });
        AddHotkeyRow(hotkeys, "Next track", txtNext, 114,
            (mod, vk) => { cfg.NextMod = mod; cfg.NextVk = vk; });
        AddHotkeyRow(hotkeys, "Previous track", txtPrev, 154,
            (mod, vk) => { cfg.PrevMod = mod; cfg.PrevVk = vk; });
        AddHotkeyRow(hotkeys, "Mute / Unmute", txtMute, 194,
            (mod, vk) => { cfg.MuteMod = mod; cfg.MuteVk = vk; });
        StyleButton(btnReset, 120, secondary: true);
        btnReset.Location = At(24, 236);
        btnReset.Click += (_, _) => ResetHotkeys();
        hotkeys.Controls.Add(btnReset);
        FitCardHeight(hotkeys);
        ApplyHotkeyText();

        // Updates / about
        var about = CreateCard("Application", $"Installed version: {AppVersion}");
        updateStatus.Location = At(24, 62);
        linkUpdate.Location = At(24, 86);
        linkUpdate.Font = new Font("Segoe UI Semibold", Font.SizeInPoints + 0.5f);
        linkUpdate.LinkColor = Accent;
        linkUpdate.ActiveLinkColor = Accent;
        linkUpdate.VisitedLinkColor = Accent;
        linkUpdate.LinkBehavior = LinkBehavior.HoverUnderline;
        linkUpdate.LinkClicked += (_, _) => OpenUpdatePage();
        StyleButton(btnUpdate, 160, secondary: true);
        btnUpdate.Location = At(24, 110);
        btnUpdate.Click += (_, _) => RefreshUpdate();
        chkAutoUpdate.Location = new Point(S(24), btnUpdate.Bottom + S(12));
        chkAutoUpdate.ForeColor = Fore;
        chkAutoUpdate.Checked = AppConfig.Load().AutoUpdate;
        var updateNote = new Label
        {
            Text = "GitHub is checked on every start. Updates install automatically when enabled.",
            AutoSize = true, ForeColor = Muted
        };
        updateNote.Location = new Point(S(24), BottomOf(chkAutoUpdate) + S(8));
        about.Controls.AddRange(new Control[] { btnUpdate, updateStatus, linkUpdate, chkAutoUpdate, updateNote });
        FitCardHeight(about);

        // Spacing between sections
        foreach (Control card in new Control[] { startup, hotkeys, about })
            card.Margin = new Padding(0, 0, 0, S(18));

        // Button panel docked to bottom, always visible
        StyleButton(btnSave, 130, height: 36);
        StyleButton(btnCancel, 110, height: 36, secondary: true);
        btnSave.Click += (_, _) => Save();
        btnCancel.Click += (_, _) => Close();
        status.ForeColor = Muted;

        buttonPanel.Dock = DockStyle.Bottom;
        buttonPanel.Height = S(80);
        buttonPanel.BackColor = Page;
        buttonPanel.Controls.AddRange(new Control[] { btnSave, btnCancel, status });
        buttonPanel.Resize += (_, _) => LayoutButtons();
        LayoutButtons();

        body.Controls.AddRange(new Control[] { heading, intro, startup, hotkeys, about });

        body.Resize += (_, _) => LayoutBody(heading, intro, startup, hotkeys, about);
        LayoutBody(heading, intro, startup, hotkeys, about);
    }

    private void LayoutBody(Control heading, Control intro, Control startup,
        Control hotkeys, Control about)
    {
        if (layingOutBody) return;
        layingOutBody = true;
        try
        {
            int left = body.Padding.Left;
            int width = Math.Max(S(420), body.ClientSize.Width - body.Padding.Horizontal);
            int y = body.Padding.Top;

            heading.Location = new Point(left, y);
            y = heading.Bottom + S(8);

            intro.Location = new Point(left, y);
            y = intro.Bottom + S(22);

            startup.SetBounds(left, y, width, startup.Height);
            y = startup.Bottom + S(18);

            hotkeys.SetBounds(left, y, width, hotkeys.Height);
            y = hotkeys.Bottom + S(18);

            about.SetBounds(left, y, width, about.Height);
        }
        finally
        {
            layingOutBody = false;
        }
    }

    private void LayoutButtons()
    {
        int panelWidth = buttonPanel.ClientSize.Width;
        int top = S(14);
        btnCancel.Location = new Point(panelWidth - S(28) - btnCancel.Width, top);
        btnSave.Location = new Point(btnCancel.Left - S(16) - btnSave.Width, top);
        status.Location = new Point(S(28), btnSave.Bottom + S(6));
    }

    /// <summary>Bottom edge of a control using its real size, even if AutoSize has not run yet.</summary>
    private static int BottomOf(Control c)
    {
        if (!c.Visible) return 0;
        int height = c.AutoSize && c is not TextBox ? c.PreferredSize.Height : c.Height;
        return c.Top + height;
    }

    /// <summary>Sizes a card so its bottom padding always matches its content.</summary>
    private void FitCardHeight(Control card)
    {
        int bottom = 0;
        foreach (Control c in card.Controls)
            bottom = Math.Max(bottom, BottomOf(c));
        card.Height = bottom + S(18);
    }

    private static TextBox NewHotkeyBox() => new()
    {
        ReadOnly = true, BorderStyle = BorderStyle.None, BackColor = Field,
        ForeColor = Fore, TabStop = true
    };

    private RoundedCard CreateCard(string title, string subtitle)
    {
        var card = new RoundedCard
        {
            BackColor = Surface,
            FillColor = Surface,
            BorderColor = Border,
            Radius = S(CardRadius),
            Height = S(100)
        };
        card.Controls.Add(new Label
        {
            Text = title, AutoSize = true, Location = new Point(S(20), S(14)),
            Font = new Font("Segoe UI Semibold", 10f * DeviceDpi / 96f), ForeColor = Fore
        });
        card.Controls.Add(new Label
        {
            Text = subtitle, AutoSize = true, Location = new Point(S(20), S(35)), ForeColor = Muted
        });
        return card;
    }

    private void AddHotkeyRow(RoundedCard card, string text, TextBox box, int y, Action<uint, uint> setter)
    {
        var label = new Label { Text = text, AutoSize = true, ForeColor = Fore };
        label.Location = new Point(S(20), S(y) + (S(FieldHeight) - label.PreferredSize.Height) / 2);

        var field = new HotkeyField(box, S(12))
        {
            Size = new Size(S(240), S(FieldHeight)),
            Radius = S(ControlRadius),
            BorderColor = Border,
            FocusColor = Accent,
            Top = S(y)
        };

        card.Controls.Add(label);
        card.Controls.Add(field);

        // Keep the field right-aligned whenever the card changes width.
        card.Resize += (_, _) => field.Left = card.ClientSize.Width - field.Width - S(20);
        field.Left = card.ClientSize.Width - field.Width - S(20);

        SetCapture(box, setter);
    }

    private void StyleButton(RoundedButton button, int width, int height = 34, bool secondary = false)
    {
        button.Size = new Size(S(width), S(height));
        button.Radius = S(ControlRadius);
        button.Secondary = secondary;
        button.FillColor = secondary ? Field : Accent;
        button.HoverColor = secondary ? Hover : AccentHover;
        button.PressColor = secondary ? Border : AccentPressed;
        button.BorderColor = secondary ? Border : Color.Empty;
        button.ForeColor = secondary ? Fore : Color.White;
        button.Font = Font;
    }

    // ---------------------------------------------------------------- hotkeys

    private void SetCapture(TextBox box, Action<uint, uint> setter)
    {
        box.KeyDown += (_, e) =>
        {
            if (e.KeyCode == Keys.Escape)
            {
                setter(0, 0);
                box.Text = Format(0, 0);
                e.SuppressKeyPress = true;
                return;
            }
            if (e.KeyCode == Keys.Tab) return;

            uint mod = 0;
            if (e.Control) mod |= 0x0002;
            if (e.Alt) mod |= 0x0001;
            if (e.Shift) mod |= 0x0004;
            if (mod == 0 || e.KeyCode is Keys.ControlKey or Keys.Menu or Keys.ShiftKey or Keys.LWin or Keys.RWin)
                return;

            setter(mod, (uint)e.KeyCode);
            box.Text = Format(mod, (uint)e.KeyCode);
            status.Text = "";
            e.SuppressKeyPress = true;
        };
    }

    private void ApplyHotkeyText()
    {
        txtPlayPause.Text = Format(cfg.PlayPauseMod, cfg.PlayPauseVk);
        txtNext.Text = Format(cfg.NextMod, cfg.NextVk);
        txtPrev.Text = Format(cfg.PrevMod, cfg.PrevVk);
        txtMute.Text = Format(cfg.MuteMod, cfg.MuteVk);
    }

    private void ResetHotkeys()
    {
        var defaults = new HotkeyConfig();
        cfg.PlayPauseMod = defaults.PlayPauseMod; cfg.PlayPauseVk = defaults.PlayPauseVk;
        cfg.NextMod = defaults.NextMod; cfg.NextVk = defaults.NextVk;
        cfg.PrevMod = defaults.PrevMod; cfg.PrevVk = defaults.PrevVk;
        cfg.MuteMod = defaults.MuteMod; cfg.MuteVk = defaults.MuteVk;
        ApplyHotkeyText();
        status.Text = "Hotkeys reset. Don't forget to save.";
    }

    private static string Format(uint mod, uint vk)
    {
        if (mod == 0 && vk == 0) return "Disabled";
        var sb = new StringBuilder();
        if ((mod & 0x0002) != 0) sb.Append("Ctrl + ");
        if ((mod & 0x0001) != 0) sb.Append("Alt + ");
        if ((mod & 0x0004) != 0) sb.Append("Shift + ");
        return sb.Append(((Keys)vk).ToString()).ToString();
    }

    // ---------------------------------------------------------------- actions

    private void Save()
    {
        try
        {
            Directory.CreateDirectory(AppDataFolder);
            cfg.Save();
            AppConfig appConfig = AppConfig.Load();
            appConfig.AutoUpdate = chkAutoUpdate.Checked;
            appConfig.Save();
            ShowUpdateStatus(UpdateChecker.LastResult);
            SetAutorun(chkAutorun.Checked);
            status.ForeColor = Success;
            status.Text = "Settings saved.";
            SettingsSaved?.Invoke(this, EventArgs.Empty);
        }
        catch
        {
            status.ForeColor = Failure;
            status.Text = "Could not save settings.";
        }
    }

    private static void SetAutorun(bool enabled)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Run", writable: true);
            if (key == null) return;
            if (enabled)
                key.SetValue("YouTubeMusicDesktop", $"\"{Path.Combine(AppContext.BaseDirectory, "YouTube Music.exe")}\"");
            else
                key.DeleteValue("YouTubeMusicDesktop", false);
        }
        catch { }
    }

    private static bool IsAutorunEnabled()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run");
            return key?.GetValue("YouTubeMusicDesktop") != null;
        }
        catch { return false; }
    }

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

    // ---------------------------------------------------------------- updates

    private void OnUpdateResultChanged(object? sender, EventArgs e) =>
        Ui(() => ShowUpdateStatus(UpdateChecker.LastResult, manual: false));

    private void RefreshUpdate()
    {
        btnUpdate.Enabled = false;
        updateStatus.Text = "Checking for updates...";
        updateStatus.ForeColor = Muted;
        linkUpdate.Visible = false;
        _ = RefreshUpdateAsync(manual: true);
    }

    private async Task RefreshUpdateAsync(bool manual = false)
    {
        try
        {
            UpdateInfo info = await UpdateChecker.CheckAsync(force: true);
            Ui(() => ShowUpdateStatus(info, manual));
        }
        catch
        {
            Ui(() => ShowUpdateStatus(new UpdateInfo(false, "", "Could not reach GitHub."), manual));
        }
        finally
        {
            Ui(() => btnUpdate.Enabled = true);
        }
    }

    private void Ui(Action action)
    {
        if (IsDisposed) return;
        if (InvokeRequired) { BeginInvoke(action); return; }
        action();
    }

    private void ShowUpdateStatus(UpdateInfo? info, bool manual = false)
    {
        if (info == null)
        {
            updateStatus.Text = "Checking for updates...";
            updateStatus.ForeColor = Muted;
            linkUpdate.Visible = false;
            return;
        }

        if (info.Available)
        {
            bool auto = AppConfig.Load().AutoUpdate;
            updateStatus.Text = auto
                ? $"Update available: {info.LatestVersion} - installing on next start"
                : manual
                    ? $"Update available: {info.LatestVersion} - download link below"
                    : $"Update available: {info.LatestVersion} (auto-update is off)";
            updateStatus.ForeColor = Warning;
            linkUpdate.Text = "Open download link";
            // No permanent manual link: show it only after an explicit update check.
            linkUpdate.Visible = !auto && manual;
        }
        else if (!string.IsNullOrEmpty(info.Error))
        {
            updateStatus.Text = info.Error;
            updateStatus.ForeColor = Muted;
            linkUpdate.Visible = false;
        }
        else
        {
            updateStatus.Text = $"You are up to date (v{UpdateChecker.CurrentVersion.ToString(3)}).";
            updateStatus.ForeColor = Success;
            linkUpdate.Visible = false;
        }
    }

    private void OpenUpdatePage()
    {
        string url = UpdateChecker.DirectDownloadUrl;

        bool opened = false;
        try
        {
            Process.Start(new ProcessStartInfo(url) { UseShellExecute = true });
            opened = true;
        }
        catch { }

        if (!opened)
        {
            try
            {
                Process.Start(new ProcessStartInfo
                {
                    FileName = "cmd.exe",
                    Arguments = $"/c start \"\" \"{url}\"",
                    CreateNoWindow = true,
                    UseShellExecute = false
                });
                opened = true;
            }
            catch { }
        }

        if (!opened)
        {
            MessageBox.Show(this, url, "Open download link",
                MessageBoxButtons.OK, MessageBoxIcon.Information);
            return;
        }

        linkUpdate.Text = "Opening browser...";
        var timer = new System.Windows.Forms.Timer { Interval = 2500 };
        timer.Tick += (_, _) =>
        {
            timer.Stop();
            timer.Dispose();
            if (!IsDisposed) linkUpdate.Text = "Open download link";
        };
        timer.Start();
    }

    // ---------------------------------------------------------------- custom controls

    /// <summary>
    /// Check box with a black (dark theme) or white (light theme) rounded square.
    /// The native control always paints a white square, which looks wrong on the dark cards.
    /// </summary>
    private sealed class ThemedCheckBox : CheckBox
    {
        private bool hover;

        public ThemedCheckBox()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            AutoSize = true;
            Cursor = Cursors.Hand;
            BackColor = Surface;
            ForeColor = Fore;
            Padding = Padding.Empty;
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            float scale = DeviceDpi / 96f;
            Size text = TextRenderer.MeasureText(Text, Font, Size.Empty,
                TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
            int box = (int)Math.Round(16 * scale);
            int gap = (int)Math.Round(9 * scale);
            return new Size(box + gap + text.Width + 2, Math.Max(box, text.Height) + 2);
        }

        protected override void OnMouseEnter(EventArgs e)
        {
            hover = true;
            Invalidate();
            base.OnMouseEnter(e);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hover = false;
            Invalidate();
            base.OnMouseLeave(e);
        }

        protected override void OnGotFocus(EventArgs e)
        {
            Invalidate();
            base.OnGotFocus(e);
        }

        protected override void OnLostFocus(EventArgs e)
        {
            Invalidate();
            base.OnLostFocus(e);
        }

        protected override void OnCheckedChanged(EventArgs e)
        {
            Invalidate();
            base.OnCheckedChanged(e);
        }

        protected override void OnPaintBackground(PaintEventArgs e) { }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(BackColor);
            g.SmoothingMode = SmoothingMode.AntiAlias;

            float scale = DeviceDpi / 96f;
            int box = (int)Math.Round(16 * scale);
            int gap = (int)Math.Round(9 * scale);
            int top = (Height - box) / 2;

            var rect = new RectangleF(0.5f, top + 0.5f, box - 1f, box - 1f);
            using var path = RoundedPath(rect, 4f * scale);
            using (var fill = new SolidBrush(Light ? Color.White : Color.Black))
                g.FillPath(fill, path);

            Color border = Checked || hover || Focused ? Accent : Border;
            using (var pen = new Pen(border, Math.Max(1f, scale)))
                g.DrawPath(pen, path);

            if (Checked)
            {
                using var check = new Pen(Accent, Math.Max(1.6f, 1.8f * scale))
                {
                    StartCap = LineCap.Round,
                    EndCap = LineCap.Round,
                    LineJoin = LineJoin.Round
                };
                g.DrawLines(check, new[]
                {
                    new PointF(rect.X + box * 0.24f, rect.Y + box * 0.52f),
                    new PointF(rect.X + box * 0.44f, rect.Y + box * 0.72f),
                    new PointF(rect.X + box * 0.78f, rect.Y + box * 0.28f)
                });
            }

            var textRect = new Rectangle(box + gap, 0, Math.Max(0, Width - box - gap), Height);
            TextRenderer.DrawText(g, Text, Font, textRect, ForeColor,
                TextFormatFlags.Left | TextFormatFlags.VerticalCenter |
                TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
        }
    }

    /// <summary>Card with a rounded fill and a thin rounded border.</summary>
    private sealed class RoundedCard : Panel
    {
        public Color FillColor { get; set; }
        public Color BorderColor { get; set; }
        public float Radius { get; set; } = 14;

        public RoundedCard()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
        }

        protected override void OnPaintBackground(PaintEventArgs e) { }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(Parent?.BackColor ?? BackColor);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            var rect = new RectangleF(0.5f, 0.5f, Width - 1f, Height - 1f);
            using var path = RoundedPath(rect, Radius);
            using var fill = new SolidBrush(FillColor);
            using var pen = new Pen(BorderColor);
            g.FillPath(fill, path);
            g.DrawPath(pen, path);
        }
    }

    /// <summary>
    /// Owner-drawn button with anti-aliased rounded corners. It is a plain Control,
    /// not a native Button, so there are no square native corners or focus rectangles.
    /// </summary>
    private sealed class RoundedButton : Control
    {
        private bool hover;
        private bool pressed;

        public bool Secondary { get; set; }
        public Color FillColor { get; set; } = Color.FromArgb(240, 50, 80);
        public Color HoverColor { get; set; } = Color.FromArgb(252, 78, 104);
        public Color PressColor { get; set; } = Color.FromArgb(206, 36, 66);
        public Color BorderColor { get; set; } = Color.Empty;
        public float Radius { get; set; } = 10;

        public RoundedButton()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw |
                     ControlStyles.SupportsTransparentBackColor, true);
            SetStyle(ControlStyles.Selectable, false); // mouse-only, so no focus rectangle
            Cursor = Cursors.Hand;
        }

        protected override void OnPaintBackground(PaintEventArgs e) { }

        protected override void OnMouseEnter(EventArgs e)
        {
            hover = true;
            Invalidate();
            base.OnMouseEnter(e);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hover = false;
            pressed = false;
            Invalidate();
            base.OnMouseLeave(e);
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (e.Button == MouseButtons.Left)
            {
                pressed = true;
                Invalidate();
            }
            base.OnMouseDown(e);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            pressed = false;
            Invalidate();
            base.OnMouseUp(e); // raises Click when released over the button
        }

        protected override void OnEnabledChanged(EventArgs e)
        {
            Invalidate();
            base.OnEnabledChanged(e);
        }

        protected override void OnTextChanged(EventArgs e)
        {
            base.OnTextChanged(e);
            Invalidate();
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(Parent?.BackColor ?? BackColor);
            g.SmoothingMode = SmoothingMode.AntiAlias;

            Color fill = !Enabled ? FillColor
                : pressed ? PressColor
                : hover ? HoverColor
                : FillColor;

            var rect = new RectangleF(0.5f, 0.5f, Width - 1f, Height - 1f);
            using var path = RoundedPath(rect, Radius);
            using (var brush = new SolidBrush(fill))
                g.FillPath(brush, path);

            if (BorderColor != Color.Empty)
            {
                using var pen = new Pen(BorderColor);
                g.DrawPath(pen, path);
            }

            Color text = Enabled ? ForeColor : Color.FromArgb(120, ForeColor);
            TextRenderer.DrawText(g, Text, Font, ClientRectangle, text,
                TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter | TextFormatFlags.SingleLine);
        }
    }

    /// <summary>Rounded container for a hotkey TextBox. The inner box has no border of its own.</summary>
    private sealed class HotkeyField : Panel
    {
        private readonly TextBox inner;
        private readonly int inset;
        private bool focused;

        public Color BorderColor { get; set; }
        public Color FocusColor { get; set; }
        public float Radius { get; set; } = 10;

        public HotkeyField(TextBox box, int inset)
        {
            inner = box;
            this.inset = inset;

            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);

            BackColor = box.BackColor;
            inner.BorderStyle = BorderStyle.None;
            inner.GotFocus += (_, _) => { focused = true; Invalidate(); };
            inner.LostFocus += (_, _) => { focused = false; Invalidate(); };
            Controls.Add(inner);

            // Clicking the padding around the text should also start capturing keys.
            Click += (_, _) => inner.Focus();
        }

        protected override void OnResize(EventArgs e)
        {
            base.OnResize(e);
            int h = inner.PreferredHeight;
            inner.SetBounds(inset, (Height - h) / 2, Math.Max(0, Width - 2 * inset), h);
        }

        protected override void OnPaintBackground(PaintEventArgs e) { }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            g.Clear(Parent?.BackColor ?? BackColor);
            g.SmoothingMode = SmoothingMode.AntiAlias;
            var rect = new RectangleF(0.5f, 0.5f, Width - 1f, Height - 1f);
            using var path = RoundedPath(rect, Radius);
            using var fill = new SolidBrush(inner.BackColor);
            using var pen = new Pen(focused ? FocusColor : BorderColor);
            g.FillPath(fill, path);
            g.DrawPath(pen, path);
        }
    }
}