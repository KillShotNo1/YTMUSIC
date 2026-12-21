using System.Diagnostics;
using System.IO.Compression;
using System.Reflection;
using Microsoft.Win32;
using System.Security.Principal;

namespace Installer;

internal static class Program
{
    [STAThread]
    static void Main(string[] args)
    {
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        if (args.Any(a => string.Equals(a, "/uninstall", StringComparison.OrdinalIgnoreCase)))
        {
            // Control Panel / Settings uses QuietUninstallString: no dialog, just remove everything.
            if (args.Any(a => string.Equals(a, "/silent", StringComparison.OrdinalIgnoreCase)))
            {
                try { Uninstaller.Run(_ => { }); } catch { }
                return;
            }
            Application.Run(new UninstallForm());
            return;
        }
        if (args.Any(a => string.Equals(a, "/silent", StringComparison.OrdinalIgnoreCase)))
        {
            // Used by the app's automatic updater: no UI, then launch the installed version.
            try { InstallerForm.RunSilent(); } catch { }
            return;
        }
        Application.Run(new InstallerForm());
    }
}

/// <summary>Standard Windows dialog for installing / updating YTMusic.</summary>
public class InstallerForm : Form
{
    private readonly bool silent;

    private readonly PictureBox picLogo = new() { Size = new Size(48, 48), Location = new Point(16, 14), SizeMode = PictureBoxSizeMode.Zoom };
    private readonly Label lblTitle = new()
    {
        AutoSize = true, Location = new Point(76, 16), Font = new Font("Segoe UI", 15f, FontStyle.Bold),
        ForeColor = SystemColors.ControlText, Text = "YouTube Music Setup"
    };
    private readonly Label lblSub = new()
    {
        AutoSize = true, Location = new Point(77, 43), Font = new Font("Segoe UI", 9f),
        ForeColor = SystemColors.GrayText, Text = "Installs to %LocalAppData%\\YTMDesktop"
    };
    private readonly Label lblStatus = new()
    {
        Location = new Point(16, 95), Size = new Size(380, 20), Font = new Font("Segoe UI", 9f),
        ForeColor = SystemColors.ControlText, Text = "Preparing installation..."
    };
    private readonly Label lblPercent = new()
    {
        Location = new Point(404, 95), Size = new Size(108, 20), Font = new Font("Segoe UI", 9f),
        ForeColor = SystemColors.ControlText, TextAlign = ContentAlignment.MiddleRight, Text = "0%"
    };
    private readonly ProgressBar progress = new()
    {
        Location = new Point(16, 122), Size = new Size(496, 22), Minimum = 0, Maximum = 100, Value = 0,
        Style = ProgressBarStyle.Continuous
    };
    private readonly GroupBox details = new() { Text = "Details", Location = new Point(16, 158), Size = new Size(496, 148) };
    private readonly TextBox log = new()
    {
        Location = new Point(10, 24), Size = new Size(476, 112), Multiline = true, ReadOnly = true,
        ScrollBars = ScrollBars.Vertical, WordWrap = false, BackColor = SystemColors.Window,
        ForeColor = SystemColors.ControlText, BorderStyle = BorderStyle.Fixed3D,
        Font = new Font("Consolas", 9f)
    };
    private readonly Button btnLaunch = new()
    {
        Location = new Point(262, 324), Size = new Size(130, 30), Text = "Launch YTMusic",
        UseVisualStyleBackColor = true, Visible = false
    };
    private readonly Button btnClose = new()
    {
        Location = new Point(402, 324), Size = new Size(110, 30), Text = "Close",
        UseVisualStyleBackColor = true, Visible = false
    };

    public InstallerForm(bool silent = false)
    {
        this.silent = silent;
        Text = "YouTube Music Setup";
        ClientSize = new Size(528, 366);
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        MinimizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = SystemColors.Control;
        Font = new Font("Segoe UI", 9f);
        ShowIcon = true;
        ShowInTaskbar = true;
        try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application; }
        catch { Icon = SystemIcons.Application; }

        details.Controls.Add(log);
        Controls.AddRange(new Control[] { picLogo, lblTitle, lblSub, lblStatus, lblPercent, progress, details, btnLaunch, btnClose });

        var separator = new Panel
        {
            Location = new Point(0, 80), Size = new Size(528, 1),
            BackColor = SystemColors.ControlDark, Height = 1
        };
        Controls.Add(separator);
        Controls.SetChildIndex(separator, 0);

        CancelButton = btnClose;
        LoadLogo();

        btnLaunch.Click += (_, _) =>
        {
            try
            {
                string exe = Path.Combine(TargetDir, "YouTube Music.exe");
                if (File.Exists(exe))
                    Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true });
            }
            catch { }
            Close();
        };
        btnClose.Click += (_, _) => Close();

        if (!silent) Shown += async (_, _) => await RunInstallAsync();
    }

    /// <summary>Headless install used by the app's automatic updater.</summary>
    internal static void RunSilent()
    {
        var form = new InstallerForm(silent: true);
        try
        {
            Task.Run(() => form.Install()).GetAwaiter().GetResult();
            string exe = Path.Combine(TargetDir, "YouTube Music.exe");
            if (File.Exists(exe))
                Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true });
        }
        catch
        {
            // The update failed: leave the user with the existing installation running.
            try
            {
                string exe = Path.Combine(TargetDir, "YouTube Music.exe");
                if (File.Exists(exe))
                    Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true });
            }
            catch { }
        }
    }

    // The YTMusic circle logo, embedded in the installer (see Installer.csproj).
    private void LoadLogo()
    {
        try
        {
            var asm = Assembly.GetExecutingAssembly();
            string? res = asm.GetManifestResourceNames().FirstOrDefault(n => n.EndsWith("logo.png", StringComparison.OrdinalIgnoreCase));
            if (res == null) return;
            using var s = asm.GetManifestResourceStream(res)!;
            using var tmp = Image.FromStream(s);
            picLogo.Image = new Bitmap(tmp); // clone so the stream can be closed
        }
        catch { }
    }

    private async Task RunInstallAsync()
    {
        try
        {
            await Task.Run(Install);
            SetStatus("Installation complete.", Color.FromArgb(0, 120, 0));
            SetProgress(1);
            AppendLog("Done.");
            btnLaunch.Visible = true;
            btnClose.Visible = true;
            AcceptButton = btnLaunch;
            btnLaunch.Focus();
        }
        catch (Exception ex)
        {
            SetStatus("Installation failed.", Color.FromArgb(190, 0, 0));
            AppendLog("ERROR: " + ex.Message);
            btnClose.Visible = true;
            btnClose.Focus();
            MessageBox.Show(this, ex.Message, "YouTube Music Setup", MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
    }

    private static string TargetDir => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "YTMDesktop");

    private void SetStatus(string text, Color color)
    {
        if (silent) return;
        Invoke(() => { lblStatus.Text = text; lblStatus.ForeColor = color; lblPercent.ForeColor = color; });
    }

    private void SetProgress(double ratio)
    {
        if (silent) return;
        Invoke(() =>
        {
            progress.Style = ProgressBarStyle.Continuous;
            progress.Value = (int)Math.Round(Math.Min(1, Math.Max(0, ratio)) * 100);
            lblPercent.Text = progress.Value + "%";
        });
    }

    private void SetBusyProgress()
    {
        if (silent) return;
        Invoke(() =>
        {
            progress.Style = ProgressBarStyle.Marquee;
            progress.MarqueeAnimationSpeed = 30;
            lblPercent.Text = "";
        });
    }

    private void AppendLog(string line)
    {
        if (silent) return;
        Invoke(() =>
        {
            if (log.TextLength > 0) log.AppendText(Environment.NewLine);
            log.AppendText(line);
            log.SelectionStart = log.TextLength;
            log.ScrollToCaret();
        });
    }

    private static Version? ParseVersion(string? text)
    {
        string? trimmed = text?.Trim();
        if (trimmed == null || trimmed.Length == 0) return null;
        string value = trimmed.Trim('"', '\'', 'v', 'V');
        return Version.TryParse(value, out Version? parsed) ? parsed : null;
    }

    private static Version Normalize(Version version) =>
        new(version.Major, version.Minor, Math.Max(version.Build, 0), Math.Max(version.Revision, 0));

    private void Install()
    {
        var asm = Assembly.GetExecutingAssembly();
        string? resName = asm.GetManifestResourceNames()
            .FirstOrDefault(n => n.EndsWith("Setup.zip", StringComparison.OrdinalIgnoreCase));
        if (resName == null) throw new FileNotFoundException("Embedded Setup.zip not found.");

        Directory.CreateDirectory(TargetDir);

        // Detect existing install + version to decide: fresh install / update / repair.
        string installedExe = Path.Combine(TargetDir, "YouTube Music.exe");
        string setupVersion = asm.GetName().Version?.ToString(3) ?? "1.0.0";
        string? installedVersion = null;
        bool alreadyInstalled = File.Exists(installedExe);
        if (alreadyInstalled)
        {
            try { installedVersion = FileVersionInfo.GetVersionInfo(installedExe).ProductVersion; } catch { }
        }

        Version? setupVer = ParseVersion(setupVersion);
        Version? installedVer = ParseVersion(installedVersion);
        string mode;
        if (!alreadyInstalled)
        {
            mode = "Installing";
        }
        else if (setupVer != null && installedVer != null)
        {
            // Never let an older setup overwrite a newer installation.
            Version a = Normalize(installedVer), b = Normalize(setupVer);
            if (a > b)
                throw new InvalidOperationException(
                    $"A newer version ({a.ToString(3)}) is already installed. " +
                    $"This setup ({b.ToString(3)}) will not downgrade it.");
            mode = a < b ? "Updating" : "Repairing";
        }
        else
        {
            mode = "Repairing";
        }
        AppendLog($"{mode} (setup {setupVersion}" + (alreadyInstalled ? $", installed {installedVersion ?? "?"}" : "") + ").");
        SetStatus(mode + "...", SystemColors.ControlText);

        // If the app is already running, stop it so its files can be overwritten.
        foreach (var p in Process.GetProcessesByName("YouTube Music"))
        {
            try { p.Kill(); p.WaitForExit(5000); } catch { }
            finally { p.Dispose(); }
        }

        AppendLog("Extracting files...");

        using var stream = asm.GetManifestResourceStream(resName)!;
        using var archive = new ZipArchive(stream, ZipArchiveMode.Read);

        int total = archive.Entries.Count;
        int done = 0;
        foreach (var entry in archive.Entries)
        {
            // Prevent a malformed archive from writing outside the install folder.
            string dest = Path.GetFullPath(Path.Combine(TargetDir, entry.FullName));
            if (!dest.StartsWith(TargetDir + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("Invalid path in Setup.zip: " + entry.FullName);

            if (entry.FullName.EndsWith("/", StringComparison.Ordinal) ||
                entry.FullName.EndsWith("\\", StringComparison.Ordinal))
            {
                Directory.CreateDirectory(dest);
            }
            else
            {
                string? dir = Path.GetDirectoryName(dest);
                if (!string.IsNullOrEmpty(dir)) Directory.CreateDirectory(dir);
                using var es = entry.Open();
                using var fs = File.Create(dest);
                es.CopyTo(fs);
            }
            done++;
            SetStatus($"Extracting... {done}/{total}", SystemColors.ControlText);
            SetProgress((double)done / total);
        }

        AppendLog($"Extracted {done} files.");

        // Older builds shipped a separate Chromium/WebView2 runtime. The private CEF
        // browser is now embedded in the app, so remove those leftovers on update.
        foreach (string file in new[]
        {
            "D3DCompiler_47_cor3.dll", "wpfgfx_cor3.dll", "PresentationNative_cor3.dll",
            "PenImc_cor3.dll", "Microsoft.Web.WebView2.Wpf.dll", "tray.ico"
        })
        {
            try
            {
                string path = Path.Combine(TargetDir, file);
                if (File.Exists(path)) File.Delete(path);
            }
            catch { }
        }
        foreach (string dir in new[] { "win-x86", "win-arm64" })
        {
            try
            {
                string path = Path.Combine(TargetDir, "runtimes", dir);
                if (Directory.Exists(path)) Directory.Delete(path, recursive: true);
            }
            catch { }
        }
        foreach (string oldRuntime in new[] { "WebView2Runtime", "ChromiumRuntime" })
        {
            try
            {
                string path = Path.Combine(TargetDir, oldRuntime);
                if (Directory.Exists(path)) Directory.Delete(path, recursive: true);
            }
            catch { }
        }

        AppendLog("Creating shortcuts...");
        CreateShortcut(Path.Combine(TargetDir, "YouTube Music.exe"), "YouTube Music",
            Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory));
        string startMenu = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.StartMenu), "Programs");
        Directory.CreateDirectory(startMenu);
        CreateShortcut(Path.Combine(TargetDir, "YouTube Music.exe"), "YouTube Music", startMenu);

        AppIdentity.Register(); // media card name/icon (shared with the app)
        SetAutorun(true);       // open at Windows startup
        RegisterUninstaller();
        AppendLog("Registered app identity + startup entry.");
    }

    private static void RegisterUninstaller()
    {
        string uninstaller = Path.Combine(TargetDir, "Uninstall YouTube Music.exe");
        try
        {
            // Keep a self-contained copy, so the original downloaded setup file may be deleted.
            File.Copy(Application.ExecutablePath, uninstaller, overwrite: true);
            using var key = Registry.CurrentUser.CreateSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Uninstall\YouTubeMusicDesktop");
            if (key == null) return;
            key.SetValue("DisplayName", "YouTube Music");
            key.SetValue("DisplayVersion", Assembly.GetExecutingAssembly().GetName().Version?.ToString(3) ?? "1.0.0");
            key.SetValue("Publisher", "YTMusic");
            key.SetValue("DisplayIcon", uninstaller);
            key.SetValue("InstallLocation", TargetDir);
            key.SetValue("UninstallString", $"\"{uninstaller}\" /uninstall");
            key.SetValue("QuietUninstallString", $"\"{uninstaller}\" /uninstall /silent");
            key.SetValue("NoModify", 1, RegistryValueKind.DWord);
            key.SetValue("NoRepair", 1, RegistryValueKind.DWord);
            key.SetValue("URLInfoAbout", "https://github.com/KillShotNo1/YTMUSIC");
            key.SetValue("Comments", "Uninstalling removes YouTube Music and its private browser.");
        }
        catch { }
    }

    private static void SetAutorun(bool enabled)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Run", writable: true);
            if (key == null) return;

            string exe = Path.Combine(TargetDir, "YouTube Music.exe");
            if (enabled)
                key.SetValue("YouTubeMusicDesktop", $"\"{exe}\"");
            else
                key.DeleteValue("YouTubeMusicDesktop", throwOnMissingValue: false);
        }
        catch { }
    }

    internal static int RunSilentInstaller(string path, string arguments)
    {
        bool elevated;
        try
        {
            using var identity = WindowsIdentity.GetCurrent();
            elevated = new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
        }
        catch { elevated = false; }

        var psi = new ProcessStartInfo(path, arguments)
        {
            // If we are not already elevated, let Windows ask once (normal UAC for a system runtime).
            UseShellExecute = !elevated,
            Verb = elevated ? "" : "runas",
            CreateNoWindow = elevated,
            WindowStyle = elevated ? ProcessWindowStyle.Hidden : ProcessWindowStyle.Normal,
        };

        using var proc = Process.Start(psi)!;
        proc.WaitForExit();
        try { return proc.ExitCode; }
        catch { return 0; } // ExitCode may be unavailable for ShellExecute (UAC) launches
    }

    private static void CreateShortcut(string targetExe, string name, string folder)
    {
        try
        {
            Directory.CreateDirectory(folder);
            string lnk = Path.Combine(folder, name + ".lnk");
            Type? t = Type.GetTypeFromProgID("WScript.Shell");
            if (t == null) return;
            dynamic shell = Activator.CreateInstance(t)!;
            dynamic sc = shell.CreateShortcut(lnk);
            sc.TargetPath = targetExe;
            sc.WorkingDirectory = Path.GetDirectoryName(targetExe);
            sc.IconLocation = targetExe + ",0";
            sc.Save();
        }
        catch { }
    }
}

/// <summary>Does the actual removal. Used by both the uninstall dialog and /silent from Control Panel.</summary>
internal static class Uninstaller
{
    private const string AppUninstallKey = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\YouTubeMusicDesktop";
    private static readonly string TargetDir = Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "YTMDesktop");

    public static void Run(Action<string> log)
    {
        log("Closing YouTube Music...");
        KillProcesses("YouTube Music", log);

        log("Removing shortcuts and registry entries...");
        DeleteAutorun();
        DeleteShortcut(Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory));
        DeleteShortcut(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.StartMenu), "Programs"));
        try { AppIdentity.Unregister(); } catch { }

        // Remove the Control Panel entry only after the removal steps have run.
        try { Registry.CurrentUser.DeleteSubKeyTree(AppUninstallKey, false); } catch { }

        log("Deleting application files...");
        ScheduleFolderDelete(TargetDir);
    }

    private static void KillProcesses(string name, Action<string> log)
    {
        bool killed = false;
        foreach (var process in Process.GetProcessesByName(name))
        {
            try { process.Kill(); process.WaitForExit(5000); killed = true; }
            catch { }
            finally { process.Dispose(); }
        }
        if (killed) log($"{name} closed.");
    }

    private static void DeleteAutorun()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Run", true);
            key?.DeleteValue("YouTubeMusicDesktop", false);
        }
        catch { }
    }

    private static void DeleteShortcut(string folder)
    {
        try
        {
            string path = Path.Combine(folder, "YouTube Music.lnk");
            if (File.Exists(path)) File.Delete(path);
        }
        catch { }
    }

    private static void ScheduleFolderDelete(string folder)
    {
        try
        {
            // The uninstaller itself lives in this folder: wait until this process exits.
            string cmd = $"/c timeout /t 3 /nobreak > nul & rmdir /s /q \"{folder}\"";
            Process.Start(new ProcessStartInfo("cmd.exe", cmd)
            {
                CreateNoWindow = true,
                UseShellExecute = false,
                WindowStyle = ProcessWindowStyle.Hidden
            });
        }
        catch { }
    }
}

/// <summary>Registered by setup and launched from Windows' Installed apps / Control Panel.</summary>
internal sealed class UninstallForm : Form
{
    private readonly Label status = new()
    {
        Location = new Point(20, 78), Size = new Size(410, 54),
        Text = "YouTube Music will be removed.",
        Font = new Font("Segoe UI", 9f), ForeColor = SystemColors.ControlText
    };
    private readonly ProgressBar progress = new()
    {
        Location = new Point(20, 148), Size = new Size(410, 18),
        Style = ProgressBarStyle.Marquee, MarqueeAnimationSpeed = 30, Visible = false
    };
    private readonly Button remove = new() { Text = "Uninstall", Location = new Point(206, 184), Size = new Size(108, 30), UseVisualStyleBackColor = true };
    private readonly Button cancel = new() { Text = "Cancel", Location = new Point(324, 184), Size = new Size(108, 30), UseVisualStyleBackColor = true };

    public UninstallForm()
    {
        Text = "Uninstall YouTube Music";
        ClientSize = new Size(450, 232);
        FormBorderStyle = FormBorderStyle.FixedDialog;
        MaximizeBox = false;
        MinimizeBox = false;
        StartPosition = FormStartPosition.CenterScreen;
        BackColor = SystemColors.Control;
        Font = new Font("Segoe UI", 9f);
        try { Icon = Icon.ExtractAssociatedIcon(Application.ExecutablePath) ?? SystemIcons.Application; }
        catch { Icon = SystemIcons.Application; }

        var title = new Label
        {
            Text = "Uninstall YouTube Music", AutoSize = true, Location = new Point(20, 24),
            Font = new Font("Segoe UI", 14f, FontStyle.Bold), ForeColor = SystemColors.ControlText
        };
        var note = new Label
        {
            Text = "Application files, shortcuts and all browser data will be removed.",
            Location = new Point(20, 134), Size = new Size(410, 14), ForeColor = SystemColors.GrayText
        };
        var line = new Panel { Location = new Point(0, 62), Size = new Size(450, 1), BackColor = SystemColors.ControlDark, Height = 1 };

        remove.Click += async (_, _) => await UninstallAsync();
        cancel.Click += (_, _) => Close();
        AcceptButton = remove;
        CancelButton = cancel;
        Controls.AddRange(new Control[] { line, title, status, note, progress, remove, cancel });
    }

    private async Task UninstallAsync()
    {
        remove.Enabled = cancel.Enabled = false;
        progress.Visible = true;
        AppendStatus("Uninstalling...");
        try
        {
            await Task.Run(() => Uninstaller.Run(AppendStatus));
            progress.Visible = false;
            AppendStatus("YouTube Music was removed.");
            var closeTimer = new System.Windows.Forms.Timer { Interval = 1400 };
            closeTimer.Tick += (_, _) => { closeTimer.Stop(); Close(); };
            closeTimer.Start();
        }
        catch (Exception ex)
        {
            progress.Visible = false;
            AppendStatus("Uninstall could not be completed: " + ex.Message);
            cancel.Enabled = true;
        }
    }

    private void AppendStatus(string message)
    {
        try
        {
            if (IsHandleCreated && !IsDisposed)
                BeginInvoke(new Action(() => status.Text = message));
            else
                status.Text = message;
        }
        catch { }
    }
}
